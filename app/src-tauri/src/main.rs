//! DVDBurnie desktop GUI (Tauri v2).
//!
//! The web frontend lives in `app/ui` (static files, no bundler). This crate
//! only exposes thin `#[tauri::command]`s on top of `burner-core`; all business
//! logic stays in the core library.

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use burner_core::audio_cd::{self, AudioInfo};
use burner_core::burn::{default_burner, DriveInfo, MediaInfo};
use burner_core::job::AspectRatio;
use burner_core::probe::{self, VideoInfo};
use burner_core::runner::Runner;
use burner_core::tools::{Tool, Toolbox};
use burner_core::{bluray, capacity, inputs, menu, menu_theme};
use serde::Serialize;

mod job;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

/// Drive as sent to the frontend.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DriveDto {
    id: String,
    name: String,
    /// `D:` (first mount point), empty if unknown.
    letter: String,
    media: Option<MediaDto>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MediaDto {
    kind: String,
    status: String,
    blank: bool,
    /// Can be burned right now (blank, appendable or overwritable, not protected).
    writable: bool,
    rewritable: bool,
    /// Can be overwritten in place (DVD+RW, BD-RE, DVD-RW restricted overwrite).
    overwritable: bool,
    total_bytes: u64,
    free_bytes: u64,
}

impl From<&MediaInfo> for MediaDto {
    fn from(m: &MediaInfo) -> Self {
        MediaDto {
            kind: m.kind.clone(),
            status: m.status_text().to_string(),
            blank: m.blank,
            writable: m.supported
                && !m.write_protected
                && (m.blank || m.appendable || m.overwritable),
            rewritable: m.rewritable,
            overwritable: m.overwritable,
            total_bytes: m.total_bytes,
            free_bytes: m.free_bytes,
        }
    }
}

impl From<&DriveInfo> for DriveDto {
    fn from(d: &DriveInfo) -> Self {
        DriveDto {
            id: d.id.clone(),
            name: d.display_name.clone(),
            letter: d
                .mount_points
                .first()
                .map(|m| m.trim_end_matches(['\\', '/']).to_string())
                .unwrap_or_default(),
            media: d.media.as_ref().map(MediaDto::from),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolDto {
    name: &'static str,
    purpose: &'static str,
    required: bool,
    path: Option<String>,
}

/// Local `tools/` directory: next to the executable, in the working
/// directory, or (during development) in the workspace root.
fn tools_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("tools"));
        }
    }
    candidates.push(PathBuf::from("tools"));
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools"));
    candidates.into_iter().find(|p| p.is_dir())
}

/// COM/IMAPI2 calls block (and need their own apartment), so run them off the
/// async runtime.
async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> burner_core::Result<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_drives() -> Result<Vec<DriveDto>, String> {
    blocking(|| {
        let drives = default_burner().list_drives()?;
        Ok(drives.iter().map(DriveDto::from).collect())
    })
    .await
}

#[tauri::command]
fn doctor() -> Vec<ToolDto> {
    let tb = Toolbox::new(tools_dir());
    Tool::ALL
        .into_iter()
        .map(|t| ToolDto {
            name: t.name(),
            purpose: t.purpose(),
            required: t.required_here(),
            path: tb.find(t).map(|p| p.display().to_string()),
        })
        .collect()
}

// ------------------------------------------------------------------ videos

/// Analysed videos, keyed by path. Filled by `analyze_video`, read by the
/// summary (and later by the burn pipeline), so the frontend only has to
/// send paths.
#[derive(Default)]
struct AppState {
    videos: Arc<Mutex<HashMap<PathBuf, VideoInfo>>>,
    /// Analysed audio files (audio CD tab).
    audio: Arc<Mutex<HashMap<PathBuf, AudioInfo>>>,
    /// Cancel flag of the running job (`None` = idle).
    job: Arc<Mutex<Option<Arc<AtomicBool>>>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoDto {
    path: String,
    name: String,
    duration_s: f64,
    width: u32,
    height: u32,
    fps: f64,
    codec: String,
    has_audio: bool,
    /// `wide` (≥ 16:10), `standard` (≈ 4:3) or `portrait`.
    shape: &'static str,
    /// Recording date (or file date) as Unix milliseconds.
    date_ms: Option<f64>,
    /// `true` if `date_ms` comes from the file instead of the video metadata.
    date_from_file: bool,
}

impl From<&VideoInfo> for VideoDto {
    fn from(v: &VideoInfo) -> Self {
        let ms = |t: SystemTime| {
            t.duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as f64)
                .ok()
        };
        VideoDto {
            path: v.path.display().to_string(),
            name: v
                .path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default(),
            duration_s: v.duration_s,
            width: v.width,
            height: v.height,
            fps: v.fps,
            codec: v.video_codec.clone(),
            has_audio: v.has_audio,
            shape: if v.dar >= 1.55 {
                "wide"
            } else if v.dar < 0.95 {
                "portrait"
            } else {
                "standard"
            },
            date_ms: v.date_key().and_then(ms),
            date_from_file: v.recorded.is_none(),
        }
    }
}

/// Files passed on the command line (e.g. dropped onto the program icon).
#[tauri::command]
fn initial_inputs() -> Vec<String> {
    std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect()
}

/// Native file dialog for videos.
#[tauri::command]
async fn pick_videos(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Select videos")
            .add_filter("Videos", inputs::VIDEO_EXTENSIONS)
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|f| f.into_path().ok())
            .map(|p| p.display().to_string())
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Dropped/picked paths → list of files (folders are replaced by their videos).
#[tauri::command]
fn expand_inputs(paths: Vec<String>) -> Vec<String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    inputs::expand_dropped(&paths)
        .into_iter()
        .map(|p| p.display().to_string())
        .collect()
}

#[tauri::command]
async fn analyze_video(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Result<VideoDto, String> {
    let cache = state.videos.clone();
    let path = PathBuf::from(path);
    if let Some(v) = cache.lock().unwrap().get(&path) {
        return Ok(VideoDto::from(v));
    }
    let info = tauri::async_runtime::spawn_blocking(move || {
        probe::analyze(&Toolbox::new(tools_dir()), &path)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| analyze_error_text(&e))?;
    let dto = VideoDto::from(&info);
    cache.lock().unwrap().insert(info.path.clone(), info);
    Ok(dto)
}

/// Short message for a track that cannot be used.
fn analyze_error_text(e: &burner_core::Error) -> String {
    use burner_core::Error as E;
    match e {
        E::InputMissing(_) => "File not found".into(),
        E::NotAVideo(_) => "No video track found".into(),
        E::ToolMissing(t) => format!("{t} is missing – see tool status at the top right"),
        E::CommandFailed { output, .. } => {
            // ffprobe prints "<path>: <reason>"; keep only the reason.
            let reason = output
                .lines()
                .last()
                .map(|l| l.rsplit(": ").next().unwrap_or(l).trim())
                .filter(|r| !r.is_empty())
                .unwrap_or("unknown error");
            format!("Cannot be read – {reason}")
        }
        other => other
            .to_string()
            .lines()
            .next()
            .unwrap_or_default()
            .to_string(),
    }
}

/// Preview frame of an analysed video as `data:` URL.
#[tauri::command]
async fn thumbnail(path: String, state: tauri::State<'_, AppState>) -> Result<String, String> {
    let info = state
        .videos
        .lock()
        .unwrap()
        .get(&PathBuf::from(&path))
        .cloned()
        .ok_or("Video not analysed")?;
    let jpeg =
        blocking(move || probe::thumbnail(&Toolbox::new(tools_dir()), &info, 176, 100)).await?;
    Ok(format!("data:image/jpeg;base64,{}", BASE64.encode(jpeg)))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ThemeDto {
    id: &'static str,
    name: &'static str,
    description: &'static str,
}

/// Available DVD menu designs.
mod songs {
    include!(concat!(env!("OUT_DIR"), "/songs.rs"));
}

/// File names of the burn music (`app/ui/mp3/`, collected at build time).
#[tauri::command]
fn songs() -> Vec<&'static str> {
    songs::SONGS.to_vec()
}

#[tauri::command]
fn menu_themes() -> Vec<ThemeDto> {
    menu_theme::THEMES
        .iter()
        .map(|t| ThemeDto {
            id: t.id,
            name: t.name,
            description: t.description,
        })
        .collect()
}

/// Preview (JPEG data URL, 768×576) of a menu page in a design, with the
/// current titles. Durations come from the analysis cache.
#[tauri::command]
async fn menu_preview(
    theme: String,
    title: String,
    paths: Vec<String>,
    names: Option<Vec<String>>,
    background: Option<String>,
    page: Option<usize>,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let cache = state.videos.lock().unwrap().clone();
    let durations: Vec<f64> = paths
        .iter()
        .map(|p| cache.get(&PathBuf::from(p)).map_or(0.0, |v| v.duration_s))
        .collect();
    // Custom names win; otherwise the file name, like the real menu.
    let custom = names.unwrap_or_default();
    let names: Vec<String> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| match custom.get(i).map(|s| s.trim()) {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => Path::new(p)
                .file_stem()
                .map(|s| s.to_string_lossy().replace('_', " "))
                .unwrap_or_default(),
        })
        .collect();
    let jpeg = blocking(move || -> burner_core::Result<Vec<u8>> {
        let tb = Toolbox::new(tools_dir());
        let ffmpeg = tb.resolve(Tool::Ffmpeg, false)?;
        let fonts = menu::find_fonts(tb.local_dir.as_deref())
            .ok_or(burner_core::Error::ToolMissing("font (TTF)"))?;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir()
            .join("DVDBurnie")
            .join(format!("preview-{}-{n}", std::process::id()));
        let (files, cmd) = menu::plan_preview(
            &ffmpeg,
            menu_theme::theme(&theme),
            &fonts,
            if title.trim().is_empty() {
                "DVD"
            } else {
                title.trim()
            },
            &names,
            &durations,
            background.as_deref().map(Path::new),
            page.unwrap_or(0),
            &dir,
            None,
        );
        std::fs::create_dir_all(&dir)?;
        let result = files
            .iter()
            .try_for_each(|(p, c)| std::fs::write(p, c))
            .map_err(burner_core::Error::from)
            .and_then(|()| Runner::new(false).capture_bytes(&cmd));
        let _ = std::fs::remove_dir_all(&dir);
        result
    })
    .await?;
    Ok(format!("data:image/jpeg;base64,{}", BASE64.encode(jpeg)))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DvdSummaryDto {
    titles: usize,
    total_s: f64,
    /// Aspect ratio that will be used (`16:9` / `4:3`).
    aspect: &'static str,
    video_kbps: Option<u32>,
    fits: bool,
    used_fraction: f64,
    quality: &'static str,
    capacity_bytes: u64,
}

/// Live capacity / quality for the Blu-ray tab. `aspect` carries the
/// picture format label (all titles are 1920×1080 with bars as needed).
#[tauri::command]
fn bluray_summary(
    paths: Vec<String>,
    media: String,
    state: tauri::State<'_, AppState>,
) -> DvdSummaryDto {
    let infos: Vec<VideoInfo> = {
        let cache = state.videos.lock().unwrap();
        paths
            .iter()
            .filter_map(|p| cache.get(&PathBuf::from(p)).cloned())
            .collect()
    };
    let media = job::parse_media(&media);
    let total_s: f64 = infos.iter().map(|i| i.duration_s).sum();
    let est = capacity::bluray_estimate(total_s, media);
    DvdSummaryDto {
        titles: infos.len(),
        total_s,
        aspect: bluray::choose_bd_format(&infos).label(),
        video_kbps: est.video_kbps,
        fits: est.fits(),
        used_fraction: est.used_fraction,
        quality: est.quality,
        capacity_bytes: media.capacity_bytes(),
    }
}

/// Live capacity / quality for the video DVD tab.
#[tauri::command]
fn dvd_summary(
    paths: Vec<String>,
    media: String,
    aspect: String,
    state: tauri::State<'_, AppState>,
) -> DvdSummaryDto {
    let infos: Vec<VideoInfo> = {
        let cache = state.videos.lock().unwrap();
        paths
            .iter()
            .filter_map(|p| cache.get(&PathBuf::from(p)).cloned())
            .collect()
    };
    let media = job::parse_media(&media);
    let aspect = match aspect.as_str() {
        "16:9" => AspectRatio::SixteenNine,
        "4:3" => AspectRatio::FourThree,
        _ => probe::choose_aspect(&infos),
    };
    let total_s: f64 = infos.iter().map(|i| i.duration_s).sum();
    let est = capacity::dvd_estimate(total_s, media);
    DvdSummaryDto {
        titles: infos.len(),
        total_s,
        aspect: aspect.as_ffmpeg(),
        video_kbps: est.video_kbps,
        fits: est.fits(),
        used_fraction: est.used_fraction,
        quality: est.quality,
        capacity_bytes: media.capacity_bytes(),
    }
}

// -------------------------------------------------------------- data disc

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryDto {
    path: String,
    name: String,
    is_dir: bool,
    bytes: u64,
    files: u64,
    dirs: u64,
}

/// Size of a file or folder for the data disc tab.
#[tauri::command]
async fn inspect_entry(path: String) -> Result<EntryDto, String> {
    let p = PathBuf::from(&path);
    let size = blocking({
        let p = p.clone();
        move || inputs::tree_size(&p)
    })
    .await?;
    Ok(EntryDto {
        name: p
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone()),
        is_dir: p.is_dir(),
        path,
        bytes: size.bytes,
        files: size.files,
        dirs: size.dirs,
    })
}

/// Native file dialog for files to put on a data disc.
#[tauri::command]
async fn pick_files(
    app: tauri::AppHandle,
    folders: bool,
    extensions: Option<Vec<String>>,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut d = app.dialog().file();
        if let Some(ext) = &extensions {
            let ext: Vec<&str> = ext.iter().map(String::as_str).collect();
            d = d.add_filter("Files", &ext);
        }
        let picked = if folders {
            d.set_title("Select folders").blocking_pick_folders()
        } else {
            d.set_title("Select files").blocking_pick_files()
        };
        picked
            .unwrap_or_default()
            .into_iter()
            .filter_map(|f| f.into_path().ok())
            .map(|p| p.display().to_string())
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

// --------------------------------------------------------------- audio CD

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AudioDto {
    path: String,
    name: String,
    duration_s: f64,
    codec: String,
    sample_rate: u32,
    channels: u32,
    /// Track title suggestion (tag, else file name).
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    composer: String,
    genre: String,
    /// Normalised ISRC from the tags, or empty.
    isrc: String,
    track_no: Option<u32>,
}

impl From<&AudioInfo> for AudioDto {
    fn from(a: &AudioInfo) -> Self {
        AudioDto {
            path: a.path.display().to_string(),
            name: a
                .path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default(),
            duration_s: a.duration_s,
            codec: a.codec.clone(),
            sample_rate: a.sample_rate,
            channels: a.channels,
            title: a.display_title(),
            artist: a.artist.clone(),
            album: a.album.clone(),
            album_artist: a.album_artist.clone(),
            composer: a.composer.clone(),
            genre: a.genre.clone(),
            isrc: audio_cd::normalize_isrc(&a.isrc).unwrap_or_default(),
            track_no: a.track_no,
        }
    }
}

/// Dropped/picked paths → audio files (folders are replaced by their audio files).
#[tauri::command]
fn expand_audio_inputs(paths: Vec<String>) -> Vec<String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    inputs::expand_dropped_with(&paths, audio_cd::is_audio_file)
        .into_iter()
        .map(|p| p.display().to_string())
        .collect()
}

#[tauri::command]
fn audio_extensions() -> Vec<&'static str> {
    audio_cd::AUDIO_EXTENSIONS.to_vec()
}

#[tauri::command]
async fn analyze_audio(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Result<AudioDto, String> {
    let cache = state.audio.clone();
    let path = PathBuf::from(path);
    if let Some(a) = cache.lock().unwrap().get(&path) {
        return Ok(AudioDto::from(a));
    }
    let info = blocking(move || audio_cd::analyze(&Toolbox::new(tools_dir()), &path))
        .await
        .map_err(|e| {
            if e.contains("no audio stream") {
                "No audio track found".to_string()
            } else {
                e
            }
        })?;
    let dto = AudioDto::from(&info);
    cache.lock().unwrap().insert(info.path.clone(), info);
    Ok(dto)
}

/// Folder for converted preview files (`%TEMP%\DVDBurnie\listen-<pid>`).
fn listen_dir() -> PathBuf {
    std::env::temp_dir()
        .join("DVDBurnie")
        .join(format!("listen-{}", std::process::id()))
}

/// File the web view can play for an analysed audio track (preview button).
/// Formats Chromium cannot play (WMA, AIFF, ALAC, APE …) are converted to a
/// temporary WAV. Only that file is opened up for the asset protocol.
#[tauri::command]
async fn preview_audio(
    path: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    let info = state
        .audio
        .lock()
        .unwrap()
        .get(Path::new(&path))
        .cloned()
        .ok_or("Track has not been analysed yet")?;
    let file = if audio_cd::preview_playable(&info) {
        info.path
    } else {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        blocking(move || -> burner_core::Result<PathBuf> {
            let ffmpeg = Toolbox::new(tools_dir()).resolve(Tool::Ffmpeg, false)?;
            let dir = listen_dir();
            // Only the latest preview is kept.
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir)?;
            let out = dir.join(format!("track-{n}.wav"));
            Runner::new(false).capture(&audio_cd::preview_command(&ffmpeg, &info.path, &out))?;
            Ok(out)
        })
        .await?
    };
    app.asset_protocol_scope()
        .allow_file(&file)
        .map_err(|e| e.to_string())?;
    Ok(file.display().to_string())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AudioCheckDto {
    /// Playing time incl. pauses.
    total_s: f64,
    capacity_s: f64,
    gapless: bool,
    fits: bool,
    /// First problem that blocks burning (English, for the UI), or `None`.
    problem: Option<String>,
}

/// Capacity and validation of the audio CD as the user set it up.
#[tauri::command]
fn audio_check(req: job::AudioRequest, state: tauri::State<'_, AppState>) -> AudioCheckDto {
    let infos: Vec<AudioInfo> = state.audio.lock().unwrap().values().cloned().collect();
    let job = job::audio_job(&req, &infos, Path::new("."));
    let lay = audio_cd::layout_estimate(&job);
    let capacity = job.length.sectors();
    let problem = if job.tracks.is_empty() {
        None
    } else {
        audio_cd::validate(&job).err().map(|e| job::error_text(&e))
    };
    AudioCheckDto {
        total_s: lay.total_sectors as f64 / 75.0,
        capacity_s: capacity as f64 / 75.0,
        gapless: lay.gap_mode == audio_cd::GapMode::Gapless,
        fits: lay.total_sectors <= capacity,
        problem,
    }
}

/// "Save as" dialog for the BIN/CUE image of an audio CD.
#[tauri::command]
async fn pick_cue_path(app: tauri::AppHandle, name: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Save audio CD image (BIN/CUE)")
            .set_file_name(format!("{name}.cue"))
            .add_filter("Cue sheet + BIN", &["cue"])
            .blocking_save_file()
            .and_then(|f| f.into_path().ok())
            .map(|p| p.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())
}

// -------------------------------------------------------------------- jobs

/// "Save as" dialog for the ISO image.
#[tauri::command]
async fn pick_iso_path(app: tauri::AppHandle, name: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Save ISO image")
            .set_file_name(format!("{name}.iso"))
            .add_filter("ISO image", &["iso"])
            .blocking_save_file()
            .and_then(|f| f.into_path().ok())
            .map(|p| p.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())
}

/// Run a disc job. Progress arrives as `job-event` events.
#[tauri::command]
async fn start_job(
    app: tauri::AppHandle,
    req: job::JobRequest,
    state: tauri::State<'_, AppState>,
) -> Result<job::JobDone, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut running = state.job.lock().unwrap();
        if running.is_some() {
            return Err("A job is already running.".into());
        }
        *running = Some(Arc::clone(&cancel));
    }
    let videos: Vec<VideoInfo> = state.videos.lock().unwrap().values().cloned().collect();
    let audio: Vec<AudioInfo> = state.audio.lock().unwrap().values().cloned().collect();
    let slot = Arc::clone(&state.job);
    let result = tauri::async_runtime::spawn_blocking(move || {
        job::run(
            app,
            req,
            &Toolbox::new(tools_dir()),
            &videos,
            &audio,
            cancel,
        )
    })
    .await;
    *slot.lock().unwrap() = None;
    result
        .map_err(|e| e.to_string())?
        .map_err(|e| job::error_text(&e))
}

/// Request cancellation of the running job (not possible while burning).
#[tauri::command]
fn cancel_job(state: tauri::State<'_, AppState>) {
    if let Some(flag) = state.job.lock().unwrap().as_ref() {
        flag.store(true, Ordering::Relaxed);
    }
}

/// Show a file in Explorer.
#[tauri::command]
fn reveal(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{path}"))
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("not supported on this platform".into())
    }
}

/// The default window (1280×820) does not fit small or strongly scaled screens
/// (e.g. 1366×768 at 125 %): then it would hang over the screen edge. Maximise
/// it in that case, otherwise centre it on its monitor.
fn fit_to_screen(win: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = match win.current_monitor()? {
        Some(m) => m,
        None => match win.primary_monitor()? {
            Some(m) => m,
            None => return Ok(()),
        },
    };
    let area = monitor.work_area().size;
    let outer = win.outer_size()?;
    if outer.width > area.width || outer.height > area.height {
        win.maximize()
    } else {
        win.center()
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Preview files left behind by a crashed/killed earlier run.
            if let Ok(dirs) = std::fs::read_dir(std::env::temp_dir().join("DVDBurnie")) {
                for d in dirs.flatten() {
                    if d.file_name().to_string_lossy().starts_with("listen-") {
                        let _ = std::fs::remove_dir_all(d.path());
                    }
                }
            }
            if let Some(win) = app.get_webview_window("main") {
                if let Err(e) = fit_to_screen(&win) {
                    eprintln!("fit window to screen: {e}");
                }
            }
            Ok(())
        })
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            list_drives,
            doctor,
            initial_inputs,
            pick_videos,
            expand_inputs,
            analyze_video,
            thumbnail,
            songs,
            menu_themes,
            menu_preview,
            dvd_summary,
            bluray_summary,
            inspect_entry,
            pick_files,
            pick_iso_path,
            expand_audio_inputs,
            audio_extensions,
            analyze_audio,
            audio_check,
            preview_audio,
            pick_cue_path,
            start_job,
            cancel_job,
            reveal
        ])
        .build(tauri::generate_context!())
        .expect("error while running DVDBurnie")
        .run(|_, event| {
            if let tauri::RunEvent::Exit = event {
                let _ = std::fs::remove_dir_all(listen_dir());
            }
        });
}
