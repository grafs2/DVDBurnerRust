//! Audio CDs with IMAPI2.
//!
//! Preferred: disc-at-once via `IRawCDImageCreator` + `IDiscFormat2RawCD`.
//! That supports the Media Catalog Number (UPC/EAN), ISRC, copy and
//! pre-emphasis flags per track, and gapless joins. CD-Text is not offered by
//! IMAPI2 itself: with raw P-W subchannel writing (`SUBCODE_IS_RAW`) we put
//! the CD-Text packs into the R-W bits of the lead-in sectors of the image
//! IMAPI2 created (see [`CdTextStream`]).
//!
//! Fallback for drives without raw DAO: track-at-once
//! (`IDiscFormat2TrackAtOnce`) – 2 s pauses, no MCN/ISRC/CD-Text.

use std::sync::Mutex;

use windows::core::{implement, Interface, Ref, BSTR, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{E_NOTIMPL, VARIANT_FALSE};
use windows::Win32::Storage::Imapi::*;
use windows::Win32::System::Com::{
    IConnectionPoint, IConnectionPointContainer, IDispatch, IDispatch_Impl, ISequentialStream_Impl,
    IStream, IStream_Impl, ITypeInfo, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, LOCKTYPE, SAFEARRAY,
    STATFLAG, STATFLAG_NONAME, STATSTG, STGC, STREAM_SEEK, STREAM_SEEK_SET,
};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound,
    SafeArrayUnaccessData,
};
use windows::Win32::System::Variant::{VARIANT, VT_DISPATCH, VT_I4};

use super::{b, create, open_read_stream, open_recorder, vb, Com, Writer, CLIENT_NAME};
use crate::audio_cd::{GapMode, PreparedDisc, SECTOR_BYTES};
use crate::burn::{BurnOptions, BurnPhase, BurnProgress, DriveInfo, ProgressFn};
use crate::cdtext::{self, Pack};
use crate::{Error, Result};

/// Bytes per sector of a raw image with interleaved P-W subchannel.
const RAW_SECTOR: u64 = 2352 + 96;

pub(crate) fn burn_audio(
    drive: &DriveInfo,
    disc: &PreparedDisc,
    opts: &BurnOptions,
    on_progress: ProgressFn,
) -> Result<Vec<String>> {
    let _com = Com::init()?;
    let rec = open_recorder(&drive.id)?;

    // Medium check with the data writer (it knows blank/appendable).
    let w = Writer::open(&rec)?
        .ok_or_else(|| Error::MediaNotWritable("drive cannot write discs".into()))?;
    let media = w.media.clone().ok_or(Error::NoMedia)?;
    if !media.kind.starts_with("CD-R") {
        return Err(Error::MediaNotWritable(format!(
            "audio CDs need a CD-R or CD-RW, not a {}",
            media.kind
        )));
    }
    if !media.blank {
        return Err(Error::MediaNotBlank(media.kind));
    }
    drop(w);

    let raw: IDiscFormat2RawCD = create(&MsftDiscFormat2RawCD)?;
    let dao = unsafe { b(raw.IsRecorderSupported(&rec)?) && b(raw.IsCurrentMediaSupported(&rec)?) };
    if dao {
        burn_dao(&raw, &rec, disc, opts, on_progress)
    } else {
        let mut notes = burn_tao(&rec, disc, opts, on_progress)?;
        notes.insert(
            0,
            "The drive does not support disc-at-once: written track-at-once with 2 s pauses, \
             without CD-Text, ISRC and UPC/EAN."
                .into(),
        );
        Ok(notes)
    }
}

/// Reads a SAFEARRAY of VT_I4 VARIANTs and destroys it.
unsafe fn take_int_array(psa: *mut SAFEARRAY) -> Vec<i32> {
    let mut out = Vec::new();
    if psa.is_null() {
        return out;
    }
    unsafe {
        if let (Ok(lo), Ok(hi)) = (SafeArrayGetLBound(psa, 1), SafeArrayGetUBound(psa, 1)) {
            let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
            if SafeArrayAccessData(psa, &mut data).is_ok() {
                let items = data as *const VARIANT;
                for i in 0..=(hi - lo).max(-1) {
                    let inner = &(*items.add(i as usize)).Anonymous.Anonymous;
                    if inner.vt == VT_I4 {
                        out.push(inner.Anonymous.lVal);
                    }
                }
                let _ = SafeArrayUnaccessData(psa);
            }
        }
        let _ = SafeArrayDestroy(psa);
    }
    out
}

fn burn_dao(
    raw: &IDiscFormat2RawCD,
    rec: &IDiscRecorder2,
    disc: &PreparedDisc,
    opts: &BurnOptions,
    on_progress: ProgressFn,
) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    unsafe {
        raw.SetRecorder(rec)?;
        raw.SetClientName(&BSTR::from(CLIENT_NAME))?;
        let types = take_int_array(raw.SupportedSectorTypes()?);
        let supports = |t: IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE| types.contains(&t.0);
        let want_text = !disc.cd_text.is_empty();
        let sector_type = if want_text && supports(IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_RAW) {
            IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_RAW
        } else if supports(IMAPI_FORMAT2_RAW_CD_SUBCODE_PQ_ONLY) {
            IMAPI_FORMAT2_RAW_CD_SUBCODE_PQ_ONLY
        } else if supports(IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_RAW) {
            IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_RAW
        } else {
            IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_COOKED
        };
        let with_text = want_text && sector_type == IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_RAW;
        if want_text && !with_text {
            notes.push("The drive cannot write CD-Text: the disc was burned without it.".into());
        }

        let img: IRawCDImageCreator = create(&MsftRawCDImageCreator)?;
        img.SetResultingImageType(sector_type)?;
        // FALSE (default) = standard 2 s pauses, TRUE = gapless.
        img.SetDisableGaplessAudio(vb(disc.gap_mode == GapMode::Gapless))?;
        if let Some(mcn) = &disc.mcn {
            img.SetMediaCatalogNumber(&BSTR::from(mcn.as_str()))?;
        }
        for t in &disc.tracks {
            let stream = open_read_stream(&t.pcm)?;
            let index = img.AddTrack(IMAPI_CD_SECTOR_AUDIO, &stream)?;
            let info = img.get_TrackInfo(index)?;
            if let Some(isrc) = &t.isrc {
                info.SetISRC(&BSTR::from(isrc.as_str()))?;
            }
            info.SetDigitalAudioCopySetting(if t.copy_permitted {
                IMAPI_CD_TRACK_DIGITAL_COPY_PERMITTED
            } else {
                IMAPI_CD_TRACK_DIGITAL_COPY_PROHIBITED
            })?;
            info.SetAudioHasPreemphasis(vb(t.pre_emphasis))?;
        }

        raw.PrepareMedia()?;
        let result = (|| -> Result<()> {
            if let Ok(limit) = raw.LastPossibleStartOfLeadout() {
                if limit > 0 {
                    let _ = img.SetStartOfLeadoutLimit(limit);
                    if disc.total_sectors > limit as u64 + 150 {
                        return Err(Error::DoesNotFitTime {
                            needed_s: disc.total_sectors / 75,
                            capacity_s: (limit as u64 + 150) / 75,
                        });
                    }
                }
            }
            let image = img.CreateResultImage()?;
            raw.SetRequestedSectorType(sector_type)?;
            if let Some(kbps) = opts.speed {
                raw.SetWriteSpeed(
                    (kbps as u64 * 1000 / SECTOR_BYTES).max(1) as i32,
                    VARIANT_FALSE,
                )?;
            }
            let stream: IStream = if with_text {
                CdTextStream::wrap(image, disc.cd_text.clone())?
            } else {
                image
            };
            let events = advise(raw, AudioSink::new(on_progress.clone(), None));
            let r = raw.WriteMedia(&stream);
            if let Some((cp, cookie)) = events {
                let _ = cp.Unadvise(cookie);
            }
            r?;
            Ok(())
        })();
        let _ = raw.ReleaseMedia();
        result?;
    }
    if opts.verify {
        notes.push(
            "Audio CDs cannot be verified bit by bit (no error correction for audio).".into(),
        );
    }
    done(&on_progress);
    Ok(notes)
}

fn burn_tao(
    rec: &IDiscRecorder2,
    disc: &PreparedDisc,
    opts: &BurnOptions,
    on_progress: ProgressFn,
) -> Result<Vec<String>> {
    let tao: IDiscFormat2TrackAtOnce = create(&MsftDiscFormat2TrackAtOnce)?;
    unsafe {
        if !b(tao.IsRecorderSupported(rec)?) || !b(tao.IsCurrentMediaSupported(rec)?) {
            return Err(Error::MediaNotWritable(
                "the drive cannot write audio CDs with this disc".into(),
            ));
        }
        tao.SetRecorder(rec)?;
        tao.SetClientName(&BSTR::from(CLIENT_NAME))?;
        tao.PrepareMedia()?;
        let result = (|| -> Result<()> {
            let free = tao.FreeSectorsOnMedia().unwrap_or(0).max(0) as u64;
            if free > 0 && disc.total_sectors > free {
                return Err(Error::DoesNotFitTime {
                    needed_s: disc.total_sectors / 75,
                    capacity_s: free / 75,
                });
            }
            if let Some(kbps) = opts.speed {
                tao.SetWriteSpeed(
                    (kbps as u64 * 1000 / SECTOR_BYTES).max(1) as i32,
                    VARIANT_FALSE,
                )?;
            }
            let total: u64 = disc.tracks.iter().map(|t| t.sectors).sum();
            let mut before = 0u64;
            for t in &disc.tracks {
                let stream = open_read_stream(&t.pcm)?;
                let sink = AudioSink::new(on_progress.clone(), Some((before, t.sectors, total)));
                let events = advise(&tao, sink);
                let r = tao.AddAudioTrack(&stream);
                if let Some((cp, cookie)) = events {
                    let _ = cp.Unadvise(cookie);
                }
                r?;
                before += t.sectors;
            }
            Ok(())
        })();
        // Closes the disc (lead-in/lead-out) – needed for CD players.
        let release = tao.ReleaseMedia();
        result?;
        release?;
    }
    done(&on_progress);
    Ok(Vec::new())
}

fn done(on_progress: &ProgressFn) {
    on_progress(BurnProgress {
        phase: BurnPhase::Completed,
        fraction: Some(1.0),
        elapsed_s: 0,
        remaining_s: Some(0),
    });
}

// ------------------------------------------------------------- CD-Text

/// Wraps IMAPI2's raw image stream (2448-byte sectors, interleaved P-W
/// subchannel) and writes the CD-Text packs into the R-W bits of every
/// lead-in sector while it is read. Everything else is passed through.
#[implement(IStream)]
struct CdTextStream {
    inner: IStream,
    packs: Vec<Pack>,
    lead_in_sectors: u64,
    pos: Mutex<u64>,
}

/// Q subchannel (12 bytes) of a sector from its 96 interleaved subcode bytes.
fn q_of(sub: &[u8]) -> [u8; 12] {
    let mut q = [0u8; 12];
    for (k, &byte) in sub.iter().enumerate().take(96) {
        if byte & 0x40 != 0 {
            q[k / 8] |= 0x80 >> (k % 8);
        }
    }
    q
}

impl CdTextStream {
    /// Scans the image for its lead-in (Q mode 1 with track number 0).
    unsafe fn wrap(inner: IStream, packs: Vec<Pack>) -> Result<IStream> {
        let mut sector = vec![0u8; RAW_SECTOR as usize];
        let mut lead_in = 0u64;
        unsafe {
            inner.Seek(0, STREAM_SEEK_SET, None)?;
            loop {
                let mut got = 0u32;
                inner
                    .Read(
                        sector.as_mut_ptr().cast(),
                        RAW_SECTOR as u32,
                        Some(&mut got),
                    )
                    .ok()?;
                if (got as u64) < RAW_SECTOR {
                    break;
                }
                let q = q_of(&sector[2352..]);
                let (adr, tno) = (q[0] & 0x0F, q[1]);
                if adr != 1 || tno != 0 {
                    break;
                }
                lead_in += 1;
            }
            inner.Seek(0, STREAM_SEEK_SET, None)?;
        }
        if lead_in == 0 {
            return Err(Error::Platform(
                "CD-Text: no lead-in found in the raw image".into(),
            ));
        }
        Ok(CdTextStream {
            inner,
            packs,
            lead_in_sectors: lead_in,
            pos: Mutex::new(0),
        }
        .into())
    }

    /// Put R-W symbols into `buf`, which holds stream bytes from `start`.
    fn patch(&self, start: u64, buf: &mut [u8]) {
        let end = start + buf.len() as u64;
        let first = start / RAW_SECTOR;
        let last = (end.saturating_sub(1) / RAW_SECTOR).min(self.lead_in_sectors.saturating_sub(1));
        if first >= self.lead_in_sectors {
            return;
        }
        for s in first..=last {
            let symbols = cdtext::rw_symbols(&self.packs, (s as usize * 4) % self.packs.len());
            let sub_start = s * RAW_SECTOR + 2352;
            for (j, sym) in symbols.iter().enumerate() {
                let at = sub_start + j as u64;
                if at >= start && at < end {
                    let b = &mut buf[(at - start) as usize];
                    *b = (*b & 0xC0) | sym;
                }
            }
        }
    }
}

impl ISequentialStream_Impl for CdTextStream_Impl {
    fn Read(&self, pv: *mut core::ffi::c_void, cb: u32, pcbread: *mut u32) -> HRESULT {
        let mut pos = self.pos.lock().unwrap_or_else(|e| e.into_inner());
        let mut got = 0u32;
        let hr = unsafe { self.inner.Read(pv, cb, Some(&mut got)) };
        if hr.is_ok() && got > 0 {
            let buf = unsafe { std::slice::from_raw_parts_mut(pv as *mut u8, got as usize) };
            self.patch(*pos, buf);
            *pos += got as u64;
        }
        if !pcbread.is_null() {
            unsafe { *pcbread = got };
        }
        hr
    }

    fn Write(&self, _pv: *const core::ffi::c_void, _cb: u32, _pcbwritten: *mut u32) -> HRESULT {
        E_NOTIMPL
    }
}

impl IStream_Impl for CdTextStream_Impl {
    fn Seek(
        &self,
        dlibmove: i64,
        dworigin: STREAM_SEEK,
        plibnewposition: *mut u64,
    ) -> windows::core::Result<()> {
        let mut pos = self.pos.lock().unwrap_or_else(|e| e.into_inner());
        let mut new = 0u64;
        unsafe { self.inner.Seek(dlibmove, dworigin, Some(&mut new))? };
        *pos = new;
        if !plibnewposition.is_null() {
            unsafe { *plibnewposition = new };
        }
        Ok(())
    }

    fn SetSize(&self, _libnewsize: u64) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn CopyTo(
        &self,
        _pstm: Ref<IStream>,
        _cb: u64,
        _pcbread: *mut u64,
        _pcbwritten: *mut u64,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _grfcommitflags: &STGC) -> windows::core::Result<()> {
        Ok(())
    }

    fn Revert(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn LockRegion(
        &self,
        _liboffset: u64,
        _cb: u64,
        _dwlocktype: &LOCKTYPE,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn UnlockRegion(
        &self,
        _liboffset: u64,
        _cb: u64,
        _dwlocktype: u32,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Stat(&self, pstatstg: *mut STATSTG, _grfstatflag: &STATFLAG) -> windows::core::Result<()> {
        unsafe { self.inner.Stat(pstatstg, STATFLAG_NONAME) }
    }

    fn Clone(&self) -> windows::core::Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}

// --------------------------------------------------------------- events

/// Progress sink for both raw-CD and track-at-once writing.
#[implement(DDiscFormat2RawCDEvents, DDiscFormat2TrackAtOnceEvents)]
struct AudioSink {
    callback: ProgressFn,
    /// TAO: (sectors written in earlier tracks, sectors of this track, total).
    track: Option<(u64, u64, u64)>,
}

impl AudioSink {
    fn new(callback: ProgressFn, track: Option<(u64, u64, u64)>) -> Self {
        Self { callback, track }
    }

    fn report(&self, progress: &IDispatch) {
        unsafe {
            let (action, elapsed, remaining) = if let Ok(a) =
                progress.cast::<IDiscFormat2RawCDEventArgs>()
            {
                let phase = match a.CurrentAction() {
                    Ok(IMAPI_FORMAT2_RAW_CD_WRITE_ACTION_PREPARING) => {
                        BurnPhase::InitializingHardware
                    }
                    Ok(IMAPI_FORMAT2_RAW_CD_WRITE_ACTION_WRITING) => BurnPhase::Writing,
                    Ok(IMAPI_FORMAT2_RAW_CD_WRITE_ACTION_FINISHING) => BurnPhase::Finalizing,
                    _ => BurnPhase::ValidatingMedia,
                };
                (
                    phase,
                    a.ElapsedTime().unwrap_or(0),
                    a.RemainingTime().unwrap_or(0),
                )
            } else if let Ok(a) = progress.cast::<IDiscFormat2TrackAtOnceEventArgs>() {
                let phase = match a.CurrentAction() {
                    Ok(IMAPI_FORMAT2_TAO_WRITE_ACTION_PREPARING) => BurnPhase::InitializingHardware,
                    Ok(IMAPI_FORMAT2_TAO_WRITE_ACTION_WRITING) => BurnPhase::Writing,
                    Ok(IMAPI_FORMAT2_TAO_WRITE_ACTION_FINISHING) => BurnPhase::Finalizing,
                    Ok(IMAPI_FORMAT2_TAO_WRITE_ACTION_VERIFYING) => BurnPhase::Verifying,
                    _ => BurnPhase::ValidatingMedia,
                };
                (
                    phase,
                    a.ElapsedTime().unwrap_or(0),
                    a.RemainingTime().unwrap_or(0),
                )
            } else {
                return;
            };
            let mut fraction = None;
            if action == BurnPhase::Writing {
                if let Ok(e) = progress.cast::<IWriteEngine2EventArgs>() {
                    let start = e.StartLba().unwrap_or(0);
                    let count = e.SectorCount().unwrap_or(0);
                    let last = e.LastWrittenLba().unwrap_or(start);
                    if count > 0 {
                        let f = ((last - start) as f64 / count as f64).clamp(0.0, 1.0);
                        fraction = Some(match self.track {
                            Some((before, this, total)) if total > 0 => {
                                (before as f64 + f * this as f64) / total as f64
                            }
                            _ => f,
                        });
                    }
                }
            }
            (self.callback)(BurnProgress {
                phase: action,
                fraction,
                elapsed_s: elapsed.max(0) as u32,
                // TAO reports the remaining time of the current track only.
                remaining_s: (self.track.is_none() && remaining > 0).then_some(remaining as u32),
            });
        }
    }
}

const DISPID_UPDATE: i32 = 0x200;

impl IDispatch_Impl for AudioSink_Impl {
    fn GetTypeInfoCount(&self) -> windows::core::Result<u32> {
        Ok(0)
    }

    fn GetTypeInfo(&self, _itinfo: u32, _lcid: u32) -> windows::core::Result<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }

    fn GetIDsOfNames(
        &self,
        _riid: *const GUID,
        _names: *const PCWSTR,
        _count: u32,
        _lcid: u32,
        _ids: *mut i32,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Invoke(
        &self,
        dispid: i32,
        _riid: *const GUID,
        _lcid: u32,
        _flags: DISPATCH_FLAGS,
        params: *const DISPPARAMS,
        _result: *mut VARIANT,
        _excepinfo: *mut EXCEPINFO,
        _argerr: *mut u32,
    ) -> windows::core::Result<()> {
        if dispid != DISPID_UPDATE || params.is_null() {
            return Ok(());
        }
        unsafe {
            let p = &*params;
            if p.cArgs >= 1 && !p.rgvarg.is_null() {
                let inner = &(*p.rgvarg).Anonymous.Anonymous;
                if inner.vt == VT_DISPATCH {
                    if let Some(d) = &*inner.Anonymous.pdispVal {
                        self.report(d);
                    }
                }
            }
        }
        Ok(())
    }
}

impl DDiscFormat2RawCDEvents_Impl for AudioSink_Impl {
    fn Update(
        &self,
        _object: Ref<IDispatch>,
        progress: Ref<IDispatch>,
    ) -> windows::core::Result<()> {
        if let Ok(p) = progress.ok() {
            self.report(p);
        }
        Ok(())
    }
}

impl DDiscFormat2TrackAtOnceEvents_Impl for AudioSink_Impl {
    fn Update(
        &self,
        _object: Ref<IDispatch>,
        progress: Ref<IDispatch>,
    ) -> windows::core::Result<()> {
        if let Ok(p) = progress.ok() {
            self.report(p);
        }
        Ok(())
    }
}

/// Connect the sink to whichever event interface `format` offers.
fn advise<T: Interface>(format: &T, sink: AudioSink) -> Option<(IConnectionPoint, u32)> {
    unsafe {
        let container: IConnectionPointContainer = format.cast().ok()?;
        if let Ok(cp) = container.FindConnectionPoint(&DDiscFormat2RawCDEvents::IID) {
            let s: DDiscFormat2RawCDEvents = sink.into();
            let cookie = cp.Advise(&s).ok()?;
            return Some((cp, cookie));
        }
        let cp = container
            .FindConnectionPoint(&DDiscFormat2TrackAtOnceEvents::IID)
            .ok()?;
        let s: DDiscFormat2TrackAtOnceEvents = sink.into();
        let cookie = cp.Advise(&s).ok()?;
        Some((cp, cookie))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q_bits_are_deinterleaved() {
        let mut sub = [0u8; 96];
        // Q byte 0 = 0x01 (adr 1), byte 1 = 0x00 (lead-in)
        sub[7] = 0x40;
        let q = q_of(&sub);
        assert_eq!(q[0], 0x01);
        assert_eq!(q[1], 0x00);
    }
}
