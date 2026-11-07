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

use windows::core::{Interface, BSTR, GUID, HRESULT, HSTRING};
use windows::Win32::Foundation::{VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::Storage::Imapi::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IStream, CLSCTX_ALL, COINIT_MULTITHREADED,
    SAFEARRAY, STGM_READ, STGM_SHARE_DENY_WRITE,
};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound,
    SafeArrayUnaccessData,
};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR};
use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;

use crate::burn::{BurnOptions, Burner, DriveInfo, MediaInfo};
use crate::image::{ImageKind, ImageSpec, ImageSummary};
use crate::job::MediaSize;
use crate::pipeline::volume_label;
use crate::{Error, Result};

const CLIENT_NAME: &str = "DVDBurnerRust";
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
        _ => "unbekannt",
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
                write_protected: false,
                total_bytes: 0,
                free_bytes: 0,
            };
            let mut status = IMAPI_FORMAT2_DATA_MEDIA_STATE_UNKNOWN;
            if supported {
                status = format.CurrentMediaStatus()?;
                media.blank = has(status, IMAPI_FORMAT2_DATA_MEDIA_STATE_BLANK);
                media.appendable = has(status, IMAPI_FORMAT2_DATA_MEDIA_STATE_APPENDABLE);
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

    fn burn_image(&self, drive: &DriveInfo, image: &Path, opts: &BurnOptions) -> Result<()> {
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
            // TODO(roadmap 6): progress via DDiscFormat2DataEvents connection point.
            w.format.Write(&stream)?;
        }
        Ok(())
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
