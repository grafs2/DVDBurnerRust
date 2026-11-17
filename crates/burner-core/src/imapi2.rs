//! Windows backend: IMAPI2 (burning) and IMAPI2FS (image building) via COM.
//!
//! Interfaces used:
//! - `IDiscMaster2` – enumerate drives
//! - `IDiscRecorder2` – one drive (vendor, product, drive letters)
//! - `IDiscFormat2Data` – medium state and writing an image stream
//! - `IDiscFormat2Erase` – erasing CD-RW / DVD-RW
//! - `IFileSystemImage` – building ISO 9660 + Joliet + UDF images

use std::io::Write as _;
use std::path::Path;

use windows::core::{implement, Interface, Ref, BSTR, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_NOTIMPL, VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::Storage::Imapi::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IConnectionPointContainer, IDispatch,
    IDispatch_Impl, IStream, ITypeInfo, CLSCTX_ALL, COINIT_MULTITHREADED, DISPATCH_FLAGS,
    DISPPARAMS, EXCEPINFO, SAFEARRAY, STGM_READ, STGM_SHARE_DENY_WRITE,
};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound,
    SafeArrayUnaccessData,
};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR, VT_DISPATCH};
use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;

use crate::burn::{BurnOptions, BurnPhase, BurnProgress, Burner, DriveInfo, MediaInfo, ProgressFn};
use crate::image::{ImageKind, ImageSpec, ImageSummary};
use crate::job::MediaSize;
use crate::pipeline::volume_label;
use crate::{Error, Result};

mod audio;

const CLIENT_NAME: &str = "DVDBurnie";
const SECTOR: u64 = 2048;

// IMAPI2 HRESULTs (imapi2error.h / imapi2fserror.h).
const E_NO_MEDIA: HRESULT = HRESULT(0xC0AA_0202_u32 as i32);
const E_MEDIA_BECOMING_READY: HRESULT = HRESULT(0xC0AA_0203_u32 as i32);
const E_IMAGE_SIZE_LIMIT: HRESULT = HRESULT(0xC0AA_B120_u32 as i32);
const RPC_E_CHANGED_MODE: HRESULT = HRESULT(0x8001_0106_u32 as i32);

impl From<windows::core::Error> for Error {
    fn from(e: windows::core::Error) -> Self {
        match e.code() {
            E_NO_MEDIA | E_MEDIA_BECOMING_READY => Error::NoMedia,
            E_IMAGE_SIZE_LIMIT => Error::Platform(
                "image exceeds the capacity of the target medium (IMAPI_E_IMAGE_SIZE_LIMIT)".into(),
            ),
            code => {
                let msg = e.message();
                let msg = msg.trim();
                if msg.is_empty() {
                    Error::Platform(format!("IMAPI2 error 0x{:08X}", code.0 as u32))
                } else {
                    Error::Platform(format!("{msg} (0x{:08X})", code.0 as u32))
                }
            }
        }
    }
}

/// Initializes COM for the current thread for the lifetime of the guard.
struct Com {
    initialized: bool,
}

impl Com {
    fn init() -> Result<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Com { initialized: true })
        } else if hr == RPC_E_CHANGED_MODE {
            // Thread already has an STA (e.g. a GUI thread) – that works too.
            Ok(Com { initialized: false })
        } else {
            Err(windows::core::Error::from(hr).into())
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { CoUninitialize() };
        }
    }
}

fn create<T: Interface>(clsid: &GUID) -> Result<T> {
    Ok(unsafe { CoCreateInstance(clsid, None, CLSCTX_ALL) }?)
}

fn b(v: VARIANT_BOOL) -> bool {
    v != VARIANT_FALSE
}

fn vb(v: bool) -> VARIANT_BOOL {
    if v {
        VARIANT_TRUE
    } else {
        VARIANT_FALSE
    }
}

/// Reads a SAFEARRAY of BSTR VARIANTs and destroys it.
unsafe fn take_string_array(psa: *mut SAFEARRAY) -> Vec<String> {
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
                    let v = &*items.add(i as usize);
                    let inner = &v.Anonymous.Anonymous;
                    if inner.vt == VT_BSTR {
                        out.push(inner.Anonymous.bstrVal.to_string());
                    }
                }
                let _ = SafeArrayUnaccessData(psa);
            }
        }
        let _ = SafeArrayDestroy(psa);
    }
    out
}

fn open_recorder(unique_id: &str) -> Result<IDiscRecorder2> {
    let rec: IDiscRecorder2 = create(&MsftDiscRecorder2)?;
    unsafe { rec.InitializeDiscRecorder(&BSTR::from(unique_id)) }?;
    Ok(rec)
}

fn open_read_stream(path: &Path) -> Result<IStream> {
    let p = HSTRING::from(std::path::absolute(path)?.as_path());
    Ok(unsafe {
        SHCreateStreamOnFileEx(
            &p,
            (STGM_READ | STGM_SHARE_DENY_WRITE).0,
            0,
            false,
            None::<&IStream>,
        )
    }?)
}

fn media_kind(t: IMAPI_MEDIA_PHYSICAL_TYPE) -> &'static str {
    match t {
        IMAPI_MEDIA_TYPE_CDROM => "CD-ROM",
        IMAPI_MEDIA_TYPE_CDR => "CD-R",
        IMAPI_MEDIA_TYPE_CDRW => "CD-RW",
        IMAPI_MEDIA_TYPE_DVDROM => "DVD-ROM",
        IMAPI_MEDIA_TYPE_DVDRAM => "DVD-RAM",
        IMAPI_MEDIA_TYPE_DVDPLUSR => "DVD+R",
        IMAPI_MEDIA_TYPE_DVDPLUSRW => "DVD+RW",
        IMAPI_MEDIA_TYPE_DVDPLUSR_DUALLAYER => "DVD+R DL",
        IMAPI_MEDIA_TYPE_DVDDASHR => "DVD-R",
        IMAPI_MEDIA_TYPE_DVDDASHRW => "DVD-RW",
        IMAPI_MEDIA_TYPE_DVDDASHR_DUALLAYER => "DVD-R DL",
        IMAPI_MEDIA_TYPE_DVDPLUSRW_DUALLAYER => "DVD+RW DL",
        IMAPI_MEDIA_TYPE_BDROM => "BD-ROM",
        IMAPI_MEDIA_TYPE_BDR => "BD-R",
        IMAPI_MEDIA_TYPE_BDRE => "BD-RE",
        IMAPI_MEDIA_TYPE_HDDVDROM | IMAPI_MEDIA_TYPE_HDDVDR | IMAPI_MEDIA_TYPE_HDDVDRAM => "HD DVD",
        IMAPI_MEDIA_TYPE_DISK => "Disk",
        _ => "unknown",
    }
}

fn is_rewritable(t: IMAPI_MEDIA_PHYSICAL_TYPE) -> bool {
    matches!(
        t,
        IMAPI_MEDIA_TYPE_CDRW
            | IMAPI_MEDIA_TYPE_DVDRAM
            | IMAPI_MEDIA_TYPE_DVDPLUSRW
            | IMAPI_MEDIA_TYPE_DVDDASHRW
            | IMAPI_MEDIA_TYPE_DVDPLUSRW_DUALLAYER
            | IMAPI_MEDIA_TYPE_BDRE
            | IMAPI_MEDIA_TYPE_HDDVDRAM
    )
}

fn has(status: IMAPI_FORMAT2_DATA_MEDIA_STATE, flag: IMAPI_FORMAT2_DATA_MEDIA_STATE) -> bool {
    status.0 & flag.0 != 0
}

/// A data writer bound to a drive, plus what it sees in the tray.
struct Writer {
    format: IDiscFormat2Data,
    media: Option<MediaInfo>,
    status: IMAPI_FORMAT2_DATA_MEDIA_STATE,
}

impl Writer {
    /// `Ok(None)` if the drive cannot write at all (e.g. a DVD-ROM drive).
    fn open(rec: &IDiscRecorder2) -> Result<Option<Writer>> {
        let format: IDiscFormat2Data = create(&MsftDiscFormat2Data)?;
        unsafe {
            if !b(format.IsRecorderSupported(rec)?) {
                return Ok(None);
            }
            format.SetRecorder(rec)?;
            format.SetClientName(&BSTR::from(CLIENT_NAME))?;

            let supported = b(format.IsCurrentMediaSupported(rec)?);
            let ty = match format.CurrentPhysicalMediaType() {
                Ok(t) => t,
                Err(e) if matches!(e.code(), E_NO_MEDIA | E_MEDIA_BECOMING_READY) => {
                    return Ok(Some(Writer {
                        format,
                        media: None,
                        status: IMAPI_FORMAT2_DATA_MEDIA_STATE_UNKNOWN,
                    }))
                }
                Err(e) => return Err(e.into()),
            };
            let mut media = MediaInfo {
                kind: media_kind(ty).into(),
                supported,
                blank: false,
                appendable: false,
                rewritable: is_rewritable(ty),
                overwritable: false,
                write_protected: false,
                total_bytes: 0,
                free_bytes: 0,
            };
            let mut status = IMAPI_FORMAT2_DATA_MEDIA_STATE_UNKNOWN;
            if supported {
                status = format.CurrentMediaStatus()?;
                media.blank = has(status, IMAPI_FORMAT2_DATA_MEDIA_STATE_BLANK);
                media.appendable = has(status, IMAPI_FORMAT2_DATA_MEDIA_STATE_APPENDABLE);
                media.overwritable = has(status, IMAPI_FORMAT2_DATA_MEDIA_STATE_RANDOMLY_WRITABLE);
                media.write_protected = has(status, IMAPI_FORMAT2_DATA_MEDIA_STATE_WRITE_PROTECTED);
                media.total_bytes = format.TotalSectorsOnMedia()?.max(0) as u64 * SECTOR;
                media.free_bytes = format.FreeSectorsOnMedia()?.max(0) as u64 * SECTOR;
            }
            Ok(Some(Writer {
                format,
                media: Some(media),
                status,
            }))
        }
    }
}

pub struct Imapi2Burner;

impl Burner for Imapi2Burner {
    fn list_drives(&self) -> Result<Vec<DriveInfo>> {
        let _com = Com::init()?;
        let master: IDiscMaster2 = create(&MsftDiscMaster2)?;
        let mut drives = Vec::new();
        unsafe {
            if !b(master.IsSupportedEnvironment()?) {
                return Ok(drives);
            }
            for i in 0..master.Count()? {
                let id = master.get_Item(i)?.to_string();
                let rec = open_recorder(&id)?;
                let vendor = rec.VendorId()?.to_string();
                let product = rec.ProductId()?.to_string();
                let mount_points = take_string_array(rec.VolumePathNames()?);
                let media = Writer::open(&rec)?.and_then(|w| w.media);
                drives.push(DriveInfo {
                    id,
                    display_name: format!("{} {}", vendor.trim(), product.trim()),
                    mount_points,
                    media,
                });
            }
        }
        Ok(drives)
    }

    fn burn_image(
        &self,
        drive: &DriveInfo,
        image: &Path,
        opts: &BurnOptions,
        on_progress: ProgressFn,
    ) -> Result<()> {
        let image_bytes = std::fs::metadata(image)?.len();
        let _com = Com::init()?;
        let rec = open_recorder(&drive.id)?;
        let w = Writer::open(&rec)?
            .ok_or_else(|| Error::MediaNotWritable("drive cannot write discs".into()))?;
        let media = w.media.clone().ok_or(Error::NoMedia)?;
        if !media.supported {
            return Err(Error::MediaNotWritable(format!(
                "{} is not supported by this drive",
                media.kind
            )));
        }
        if media.write_protected || has(w.status, IMAPI_FORMAT2_DATA_MEDIA_STATE_UNSUPPORTED_MASK) {
            return Err(Error::MediaNotWritable(format!(
                "{} ({})",
                media.kind,
                media.status_text()
            )));
        }

        unsafe {
            // DVD+RW, BD-RE, DVD-RAM: randomly writable, can simply be overwritten.
            let overwrite = has(w.status, IMAPI_FORMAT2_DATA_MEDIA_STATE_RANDOMLY_WRITABLE);
            let capacity_sectors = if overwrite {
                w.format.SetForceOverwrite(VARIANT_TRUE)?;
                w.format.TotalSectorsOnMedia()?
            } else if media.blank {
                w.format.FreeSectorsOnMedia()?
            } else {
                // Our images are complete single-session ISOs starting at sector 0.
                return Err(Error::MediaNotBlank(media.kind));
            };
            let needed_sectors = image_bytes.div_ceil(SECTOR);
            if needed_sectors > capacity_sectors.max(0) as u64 {
                return Err(Error::DoesNotFit {
                    needed_mb: image_bytes / 1_000_000,
                    capacity_mb: capacity_sectors.max(0) as u64 * SECTOR / 1_000_000,
                });
            }

            // Close the disc: best compatibility with players and other OSes.
            w.format.SetForceMediaToBeClosed(VARIANT_TRUE)?;
            if let Some(kbps) = opts.speed {
                let sectors_per_s = (kbps as u64 * 1000 / SECTOR).max(1) as i32;
                w.format.SetWriteSpeed(sectors_per_s, VARIANT_FALSE)?;
            }
            if let Ok(v) = w.format.cast::<IBurnVerification>() {
                v.SetBurnVerificationLevel(if opts.verify {
                    IMAPI_BURN_VERIFICATION_FULL
                } else {
                    IMAPI_BURN_VERIFICATION_QUICK
                })?;
            }

            let stream = open_read_stream(image)?;
            // Progress events; burning works without them, so failures are ignored.
            let events = advise_progress(&w.format, on_progress.clone());
            let result = w.format.Write(&stream);
            if let Some((cp, cookie)) = events {
                let _ = cp.Unadvise(cookie);
            }
            result?;
            on_progress(BurnProgress {
                phase: BurnPhase::Completed,
                fraction: Some(1.0),
                elapsed_s: 0,
                remaining_s: Some(0),
            });
        }
        Ok(())
    }

    fn burn_audio(
        &self,
        drive: &DriveInfo,
        disc: &crate::audio_cd::PreparedDisc,
        opts: &BurnOptions,
        on_progress: ProgressFn,
    ) -> Result<Vec<String>> {
        audio::burn_audio(drive, disc, opts, on_progress)
    }

    fn erase(&self, drive: &DriveInfo, full: bool) -> Result<()> {
        let _com = Com::init()?;
        let rec = open_recorder(&drive.id)?;
        let eraser: IDiscFormat2Erase = create(&MsftDiscFormat2Erase)?;
        unsafe {
            eraser.SetRecorder(&rec)?;
            eraser.SetClientName(&BSTR::from(CLIENT_NAME))?;
            eraser.SetFullErase(vb(full))?;
            eraser.EraseMedia()?;
        }
        Ok(())
    }
}

/// DISPID of `DDiscFormat2DataEvents::Update`.
const DISPID_UPDATE: i32 = 0x200;

/// COM event sink for `IDiscFormat2Data::Write` progress.
///
/// IMAPI2 may deliver events through the vtable (`Update`) or via
/// `IDispatch::Invoke`, so both paths are handled.
#[implement(DDiscFormat2DataEvents)]
struct BurnSink {
    callback: ProgressFn,
}

impl BurnSink {
    fn report(&self, progress: &IDispatch) {
        let Ok(args) = progress.cast::<IDiscFormat2DataEventArgs>() else {
            return;
        };
        unsafe {
            let Ok(action) = args.CurrentAction() else {
                return;
            };
            let phase = match action {
                IMAPI_FORMAT2_DATA_WRITE_ACTION_VALIDATING_MEDIA => BurnPhase::ValidatingMedia,
                IMAPI_FORMAT2_DATA_WRITE_ACTION_FORMATTING_MEDIA => BurnPhase::FormattingMedia,
                IMAPI_FORMAT2_DATA_WRITE_ACTION_INITIALIZING_HARDWARE => {
                    BurnPhase::InitializingHardware
                }
                IMAPI_FORMAT2_DATA_WRITE_ACTION_CALIBRATING_POWER => BurnPhase::CalibratingPower,
                IMAPI_FORMAT2_DATA_WRITE_ACTION_WRITING_DATA => BurnPhase::Writing,
                IMAPI_FORMAT2_DATA_WRITE_ACTION_FINALIZATION => BurnPhase::Finalizing,
                IMAPI_FORMAT2_DATA_WRITE_ACTION_VERIFYING => BurnPhase::Verifying,
                _ => BurnPhase::Completed,
            };
            let fraction = if phase == BurnPhase::Writing {
                let start = args.StartLba().unwrap_or(0);
                let count = args.SectorCount().unwrap_or(0);
                let last = args.LastWrittenLba().unwrap_or(start);
                (count > 0).then(|| ((last - start) as f64 / count as f64).clamp(0.0, 1.0))
            } else {
                None
            };
            (self.callback)(BurnProgress {
                phase,
                fraction,
                elapsed_s: args.ElapsedTime().unwrap_or(0).max(0) as u32,
                remaining_s: args
                    .RemainingTime()
                    .ok()
                    .filter(|r| *r > 0)
                    .map(|r| r as u32),
            });
        }
    }
}

impl IDispatch_Impl for BurnSink_Impl {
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
                // Arguments are passed in reverse order: rgvarg[0] = progress.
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

impl DDiscFormat2DataEvents_Impl for BurnSink_Impl {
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

/// Connect a [`BurnSink`]; returns what is needed to disconnect it.
fn advise_progress(
    format: &IDiscFormat2Data,
    callback: ProgressFn,
) -> Option<(windows::Win32::System::Com::IConnectionPoint, u32)> {
    unsafe {
        let container: IConnectionPointContainer = format.cast().ok()?;
        let cp = container
            .FindConnectionPoint(&DDiscFormat2DataEvents::IID)
            .ok()?;
        let sink: DDiscFormat2DataEvents = BurnSink { callback }.into();
        let cookie = cp.Advise(&sink).ok()?;
        Some((cp, cookie))
    }
}

fn media_type_for(m: MediaSize) -> IMAPI_MEDIA_PHYSICAL_TYPE {
    match m {
        MediaSize::Cd700 => IMAPI_MEDIA_TYPE_CDR,
        MediaSize::Dvd5 => IMAPI_MEDIA_TYPE_DVDPLUSR,
        MediaSize::Dvd9 => IMAPI_MEDIA_TYPE_DVDPLUSR_DUALLAYER,
        MediaSize::Bd25 | MediaSize::Bd50 => IMAPI_MEDIA_TYPE_BDR,
    }
}

/// UDF 1.02 – the only revision DVD-Video players are required to read.
const UDF_102: i32 = 0x0102;

pub(crate) fn build_image(
    spec: &ImageSpec,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<ImageSummary> {
    let _com = Com::init()?;
    let fsi: IFileSystemImage = create(&MsftFileSystemImage)?;
    let (stream, total, files, directories) = unsafe {
        // Sets UDF revision etc. for the medium (UDF 1.02 for DVD, 2.50 for BD).
        fsi.ChooseImageDefaultsForMediaType(media_type_for(spec.media))?;
        match spec.kind {
            ImageKind::Data => fsi.SetFileSystemsToCreate(FsiFileSystems(
                FsiFileSystemISO9660.0 | FsiFileSystemJoliet.0 | FsiFileSystemUDF.0,
            ))?,
            ImageKind::DvdVideo => {
                // "UDF bridge": ISO 9660 for old drives, UDF 1.02 for players.
                fsi.SetFileSystemsToCreate(FsiFileSystems(
                    FsiFileSystemISO9660.0 | FsiFileSystemUDF.0,
                ))?;
                fsi.SetUDFRevision(UDF_102)?;
            }
        }
        fsi.SetFreeMediaBlocks((spec.media.capacity_bytes() / SECTOR) as i32)?;
        fsi.SetVolumeName(&BSTR::from(volume_label(&spec.label)))?;

        let root = fsi.Root()?;
        let single_dir = spec.inputs.len() == 1 && spec.inputs[0].is_dir();
        for input in &spec.inputs {
            let abs = std::path::absolute(input)?;
            if abs.is_dir() {
                root.AddTree(&bstr_os(abs.as_os_str()), vb(!single_dir))?;
            } else {
                let name = abs
                    .file_name()
                    .ok_or_else(|| Error::InputMissing(input.clone()))?;
                let s = open_read_stream(&abs)?;
                root.AddFile(&bstr_os(name), &s)?;
            }
        }

        let result = fsi.CreateResultImage()?;
        let total = result.TotalBlocks()? as u64 * result.BlockSize()? as u64;
        (
            result.ImageStream()?,
            total,
            fsi.FileCount()?.max(0) as u32,
            fsi.DirectoryCount()?.max(0) as u32,
        )
    };

    let file = std::fs::File::create(&spec.out)?;
    let mut out = std::io::BufWriter::with_capacity(1 << 20, file);
    let mut buf = vec![0u8; 1 << 20];
    let mut written = 0u64;
    on_progress(0, total);
    loop {
        let mut read = 0u32;
        unsafe { stream.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut read)) }.ok()?;
        if read == 0 {
            break;
        }
        out.write_all(&buf[..read as usize])?;
        written += read as u64;
        on_progress(written, total);
    }
    out.flush()?;

    Ok(ImageSummary {
        bytes: written,
        files,
        directories,
    })
}

fn bstr_os(s: &std::ffi::OsStr) -> BSTR {
    use std::os::windows::ffi::OsStrExt;
    BSTR::from_wide(&s.encode_wide().collect::<Vec<u16>>())
}
