//! Running a disc job (video DVD or data disc) from the GUI: plan with
//! burner-core, execute with progress events, optionally burn.
//!
//! Progress goes to the frontend as `job-event` events; the command itself
//! resolves when the job is done (or failed / cancelled).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use burner_core::audio_cd::{self, AlbumMeta, AudioCdJob, AudioInfo, CdLength, TrackMeta};
use burner_core::burn::{
    default_burner, select_drive, BurnOptions, BurnProgress, DriveInfo, ProgressFn,
};
use burner_core::cdtext::TextFields;
use burner_core::job::{AspectRatio, DiscJob, DiscKind, DvdMenu, MediaSize};
use burner_core::pipeline::{self, Event, Planner};
use burner_core::probe::{self, VideoInfo};
use burner_core::runner::Runner;
use burner_core::tools::Toolbox;
use burner_core::{disk, inputs, Error};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRequest {
    /// `dvd`, `bluray`, `data`, `iso` (burn an existing image, `paths[0]`)
    /// or `erase` (erase the rewritable medium in `burn.drive_id`).
    pub kind: String,
    pub paths: Vec<String>,
    /// DVD title / data disc label (also the volume label).
    pub title: String,
    /// `cd`, `dvd5`, `dvd9`, `bd25`, `bd50`.
    pub media: String,
    /// `auto`, `16:9`, `4:3` (DVD only).
    #[serde(default)]
    pub aspect: String,
    /// Chapter interval in minutes, 0 = none (DVD only).
    #[serde(default)]
    pub chapters: u32,
    /// DVD with simple menu instead of autoplay.
    #[serde(default)]
    pub menu: bool,
    /// Menu background image (optional).
    #[serde(default)]
    pub menu_bg: Option<String>,
    /// Button texts per title (empty entries = file name).
    #[serde(default)]
    pub names: Vec<String>,
    /// Menu design id.
    #[serde(default)]
    pub menu_theme: String,
    /// Where to keep the ISO. `None` = temporary (burn only).
    pub iso_path: Option<String>,
    pub burn: Option<BurnRequest>,
    /// `erase` only: full instead of quick erase.
    #[serde(default)]
    pub full_erase: bool,
    /// `audio` only: album and track metadata (`paths` = track order).
    #[serde(default)]
    pub audio: Option<AudioRequest>,
}

/// Audio CD as set up in the GUI.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioRequest {
    pub album: AlbumRequest,
    pub tracks: Vec<TrackRequest>,
    /// `cd74` or `cd80`.
    pub media: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Texts {
    pub title: String,
    pub performer: String,
    pub songwriter: String,
    pub composer: String,
    pub arranger: String,
    pub message: String,
}

impl From<&Texts> for TextFields {
    fn from(t: &Texts) -> Self {
        TextFields {
            title: t.title.clone(),
            performer: t.performer.clone(),
            songwriter: t.songwriter.clone(),
            composer: t.composer.clone(),
            arranger: t.arranger.clone(),
            message: t.message.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AlbumRequest {
    #[serde(flatten)]
    pub text: Texts,
    pub genre: String,
    pub disc_id: String,
    pub upc_ean: String,
    pub cd_text: bool,
    pub copy_permitted: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackRequest {
    pub path: String,
    #[serde(flatten)]
    pub text: Texts,
    pub isrc: String,
    pub pause_s: f64,
    pub pre_emphasis: bool,
}

/// Core job from the GUI request; durations come from the analysis cache.
pub fn audio_job(req: &AudioRequest, infos: &[AudioInfo], work_dir: &Path) -> AudioCdJob {
    AudioCdJob {
        album: AlbumMeta {
            text: (&req.album.text).into(),
            genre: req.album.genre.clone(),
            disc_id: req.album.disc_id.clone(),
            upc_ean: req.album.upc_ean.clone(),
            cd_text: req.album.cd_text,
            copy_permitted: req.album.copy_permitted,
        },
        tracks: req
            .tracks
            .iter()
            .map(|t| {
                let path = PathBuf::from(&t.path);
                TrackMeta {
                    duration_s: infos
                        .iter()
                        .find(|i| i.path == path)
                        .map_or(0.0, |i| i.duration_s),
                    path,
                    text: (&t.text).into(),
                    isrc: t.isrc.clone(),
                    pause_s: t.pause_s,
                    pre_emphasis: t.pre_emphasis,
                }
            })
            .collect(),
        length: if req.media == "cd74" {
            CdLength::Min74
        } else {
            CdLength::Min80
        },
        work_dir: work_dir.to_path_buf(),
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BurnRequest {
    pub drive_id: String,
    pub verify: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum JobEvent {
    /// All steps of this job (German labels), sent first.
    Plan { steps: Vec<String> },
    /// Step `index` (0-based) started.
    Step { index: usize },
    /// Progress of the current step.
    #[serde(rename_all = "camelCase")]
    Progress {
        fraction: f64,
        detail: Option<String>,
        remaining_s: Option<u32>,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobDone {
    pub iso: Option<String>,
    pub iso_bytes: u64,
    pub burned: bool,
    pub seconds: f64,
    /// Hints for the user (e.g. CD-Text not supported by the drive).
    pub notes: Vec<String>,
}

pub fn parse_media(media: &str) -> MediaSize {
    match media {
        "cd" => MediaSize::Cd700,
        "dvd9" => MediaSize::Dvd9,
        "bd25" => MediaSize::Bd25,
        "bd50" => MediaSize::Bd50,
        _ => MediaSize::Dvd5,
    }
}

/// Emits events, throttling progress to ~10 per second.
struct Reporter {
    app: AppHandle,
    last: Mutex<Instant>,
}

impl Reporter {
    fn send(&self, ev: JobEvent) {
        let _ = self.app.emit("job-event", ev);
    }

    fn progress(&self, fraction: f64, detail: Option<String>, remaining_s: Option<u32>) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if fraction < 1.0 && last.elapsed().as_millis() < 100 {
            return;
        }
        *last = Instant::now();
        self.send(JobEvent::Progress {
            fraction,
            detail,
            remaining_s,
        });
    }
}

fn gb(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / 1e9).replace('.', ",")
}

/// Runs the whole job. Blocking – call from a worker thread.
pub fn run(
    app: AppHandle,
    req: JobRequest,
    tools: &Toolbox,
    videos: &[VideoInfo],
    audio: &[AudioInfo],
    cancel: Arc<AtomicBool>,
) -> Result<JobDone, Error> {
    let started = Instant::now();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let work_dir = std::env::temp_dir()
        .join("DVDBurnie")
        .join(format!("job-{stamp}"));
    std::fs::create_dir_all(&work_dir)?;
    let keep_iso = req.iso_path.is_some();
    let image = match (&req.iso_path, req.kind.as_str()) {
        (_, "iso") => PathBuf::from(req.paths.first().cloned().unwrap_or_default()),
        (Some(p), _) => PathBuf::from(p),
        (None, _) => work_dir.join("disc.iso"),
    };
    let iso_existed = image.exists();

    let mut notes = Vec::new();
    let result = if req.kind == "audio" {
        let cue = keep_iso.then_some(image.as_path());
        run_audio(app, &req, tools, audio, cancel, &work_dir, cue, &mut notes)
    } else {
        run_in(app, &req, tools, videos, cancel, &work_dir, &image)
    };

    // Clean up: the work dir always, a half-written ISO / BIN+CUE on failure.
    let _ = std::fs::remove_dir_all(&work_dir);
    if result.is_err() && keep_iso && !iso_existed {
        let _ = std::fs::remove_file(&image);
        if req.kind == "audio" {
            let _ = std::fs::remove_file(image.with_extension("bin"));
            let _ = std::fs::remove_file(image.with_extension("cdt"));
        }
    }
    let (iso_bytes, burned) = result?;
    Ok(JobDone {
        iso: keep_iso.then(|| image.display().to_string()),
        iso_bytes,
        burned,
        seconds: started.elapsed().as_secs_f64(),
        notes,
    })
}

fn run_in(
    app: AppHandle,
    req: &JobRequest,
    tools: &Toolbox,
    videos: &[VideoInfo],
    cancel: Arc<AtomicBool>,
    work_dir: &Path,
    image: &Path,
) -> Result<(u64, bool), Error> {
    let rep = Arc::new(Reporter {
        app,
        last: Mutex::new(Instant::now()),
    });
    match req.kind.as_str() {
        "erase" => {
            let burn = req.burn.as_ref().ok_or(Error::NoInput)?;
            rep.send(JobEvent::Plan {
                steps: vec![if req.full_erase {
                    "Full erase".into()
                } else {
                    "Quick erase".into()
                }],
            });
            rep.send(JobEvent::Step { index: 0 });
            default_burner().erase(&find_drive(&burn.drive_id)?, req.full_erase)?;
            return Ok((0, false));
        }
        "iso" => {
            let burn = req.burn.as_ref().ok_or(Error::NoInput)?;
            if !image.is_file() {
                return Err(Error::InputMissing(image.to_path_buf()));
            }
            let iso_bytes = std::fs::metadata(image)?.len();
            rep.send(JobEvent::Plan {
                steps: vec!["Burn".into()],
            });
            burn_image(&rep, burn, image, iso_bytes, 0)?;
            return Ok((iso_bytes, true));
        }
        _ => {}
    }

    let inputs: Vec<PathBuf> = req.paths.iter().map(PathBuf::from).collect();
    let media = parse_media(&req.media);

    // Analysis results in the requested order (re-analyse anything missing).
    let mut infos = Vec::new();
    let kind = if req.kind == "data" {
        DiscKind::Data {
            label: req.title.clone(),
        }
    } else {
        for p in &inputs {
            infos.push(match videos.iter().find(|v| &v.path == p) {
                Some(v) => v.clone(),
                None => probe::analyze(tools, p)?,
            });
        }
        if req.kind == "bluray" {
            DiscKind::BluRay {
                title: req.title.clone(),
                chapter_minutes: req.chapters,
            }
        } else {
            let aspect = match req.aspect.as_str() {
                "16:9" => AspectRatio::SixteenNine,
                "4:3" => AspectRatio::FourThree,
                _ => probe::choose_aspect(&infos),
            };
            DiscKind::DvdVideo {
                title: req.title.clone(),
                aspect,
                chapter_minutes: req.chapters,
                menu: req.menu.then(|| DvdMenu {
                    background: req.menu_bg.as_ref().map(PathBuf::from),
                    names: req.names.clone(),
                    theme: req.menu_theme.clone(),
                }),
            }
        }
    };
    let job = DiscJob {
        kind,
        media,
        inputs,
        work_dir: work_dir.to_path_buf(),
        image: image.to_path_buf(),
    };
    let plan = Planner::new(tools, false).plan(&job, &infos)?;

    // Enough room for intermediate files and the image? (Fail now, not after
    // an hour of transcoding.)
    let disc_bytes = estimate_disc_bytes(&job, &infos, plan.video_kbps)?;
    let mut needs = vec![(image.to_path_buf(), disc_bytes)];
    if !infos.is_empty() {
        // Transcoded titles + authored structure exist side by side.
        needs.push((work_dir.to_path_buf(), disc_bytes * 2));
    }
    disk::check_space(&needs)?;

    // Step labels for the GUI, mirroring the plan.
    let mut steps: Vec<String> = Vec::new();
    for (i, cmd) in plan.commands.iter().enumerate() {
        steps.push(match infos.get(i) {
            Some(v) => format!(
                "Convert title {} · {}",
                i + 1,
                v.path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default()
            ),
            None if cmd.description.contains("DVD menu") => {
                let page: String = cmd
                    .description
                    .split("page ")
                    .nth(1)
                    .unwrap_or("")
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                let what = if cmd.description.starts_with("Render") {
                    "render"
                } else if cmd.description.starts_with("Draw") {
                    "highlight buttons"
                } else {
                    "insert buttons"
                };
                format!("Menu page {page}: {what}")
            }
            None if cmd.description.contains("DVD-Video") => "Build DVD structure".into(),
            None if cmd.description.contains("Blu-ray") => {
                "Build Blu-ray structure + image (tsMuxeR)".into()
            }
            None => cmd.description.clone(),
        });
    }
    if plan.image.is_some() {
        steps.push("Create image".into());
    }
    if req.burn.is_some() {
        steps.push("Burn".into());
    }
    rep.send(JobEvent::Plan {
        steps: steps.clone(),
    });

    let runner = Runner::new(false).with_cancel(Arc::clone(&cancel));
    pipeline::execute(&plan, &runner, &mut |e| match e {
        Event::Step { index, .. } => {
            rep.send(JobEvent::Step { index: index - 1 });
        }
        Event::StepProgress { fraction } => rep.progress(fraction, None, None),
        Event::ImageProgress { done, total } => {
            let f = if total == 0 {
                1.0
            } else {
                done as f64 / total as f64
            };
            rep.progress(f, Some(format!("{} / {}", gb(done), gb(total))), None);
        }
    })?;
    runner.check_cancel()?;
    let iso_bytes = std::fs::metadata(image)?.len();

    let Some(burn) = &req.burn else {
        return Ok((iso_bytes, false));
    };
    // Free the disk space of the intermediate files before burning.
    pipeline::remove_temp(&plan);

    burn_image(&rep, burn, image, iso_bytes, steps.len() - 1)?;
    Ok((iso_bytes, true))
}

/// Audio CD: decode every track, lay out, save BIN/CUE and/or burn.
#[allow(clippy::too_many_arguments)]
fn run_audio(
    app: AppHandle,
    req: &JobRequest,
    tools: &Toolbox,
    infos: &[AudioInfo],
    cancel: Arc<AtomicBool>,
    work_dir: &Path,
    cue: Option<&Path>,
    notes: &mut Vec<String>,
) -> Result<(u64, bool), Error> {
    let rep = Arc::new(Reporter {
        app,
        last: Mutex::new(Instant::now()),
    });
    let areq = req.audio.as_ref().ok_or(Error::NoInput)?;
    // Analyse anything the GUI did not.
    let mut known: Vec<AudioInfo> = infos.to_vec();
    for t in &areq.tracks {
        let p = PathBuf::from(&t.path);
        if !known.iter().any(|i| i.path == p) {
            known.push(audio_cd::analyze(tools, &p)?);
        }
    }
    let job = audio_job(areq, &known, work_dir);
    audio_cd::validate(&job)?;
    let cmds = audio_cd::decode_commands(tools, &job, false)?;

    // Decoded + laid-out tracks exist side by side; the BIN once more.
    let bytes = audio_cd::layout_estimate(&job).total_sectors * audio_cd::SECTOR_BYTES;
    let mut needs = vec![(work_dir.to_path_buf(), bytes * 2)];
    if let Some(c) = cue {
        needs.push((c.to_path_buf(), bytes));
    }
    disk::check_space(&needs)?;

    let mut steps: Vec<String> = job
        .tracks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            format!(
                "Decode track {} · {}",
                i + 1,
                t.path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default()
            )
        })
        .collect();
    steps.push("Prepare tracks".into());
    if cue.is_some() {
        steps.push("Save BIN/CUE".into());
    }
    if req.burn.is_some() {
        steps.push("Burn".into());
    }
    rep.send(JobEvent::Plan { steps });

    let runner = Runner::new(false).with_cancel(Arc::clone(&cancel));
    for (i, c) in cmds.iter().enumerate() {
        runner.check_cancel()?;
        rep.send(JobEvent::Step { index: i });
        runner.run(c, &mut |f| rep.progress(f, None, None))?;
    }
    let mut step = cmds.len();
    rep.send(JobEvent::Step { index: step });
    runner.check_cancel()?;
    let disc = audio_cd::prepare(&job, &mut |f| rep.progress(f, None, None))?;
    let mut out_bytes = disc.total_sectors * audio_cd::SECTOR_BYTES;
    if let Some(c) = cue {
        step += 1;
        rep.send(JobEvent::Step { index: step });
        runner.check_cancel()?;
        out_bytes = audio_cd::write_bin_cue(&job, &disc, c, &mut |d, t| {
            let f = if t == 0 { 1.0 } else { d as f64 / t as f64 };
            rep.progress(f, Some(format!("{} / {}", gb(d), gb(t))), None);
        })?;
    }
    let Some(burn) = &req.burn else {
        return Ok((out_bytes, false));
    };
    runner.check_cancel()?;
    step += 1;
    rep.send(JobEvent::Step { index: step });
    let drive = find_drive(&burn.drive_id)?;
    let r = Arc::clone(&rep);
    let on_progress: ProgressFn = Arc::new(move |p: BurnProgress| {
        r.progress(
            p.fraction.unwrap_or(0.0),
            Some(p.phase.label().to_string()),
            p.remaining_s,
        );
    });
    notes.extend(default_burner().burn_audio(
        &drive,
        &disc,
        &BurnOptions {
            verify: false,
            speed: None,
        },
        on_progress,
    )?);
    Ok((out_bytes, true))
}

fn find_drive(id: &str) -> Result<DriveInfo, Error> {
    let drives = default_burner().list_drives()?;
    select_drive(&drives, id)
        .cloned()
        .ok_or_else(|| Error::DriveNotFound(id.to_string()))
}

/// Burn `image` as step `step` of the job.
fn burn_image(
    rep: &Arc<Reporter>,
    burn: &BurnRequest,
    image: &Path,
    iso_bytes: u64,
    step: usize,
) -> Result<(), Error> {
    rep.send(JobEvent::Step { index: step });
    let drive = find_drive(&burn.drive_id)?;
    match &drive.media {
        None => return Err(Error::NoMedia),
        Some(m) if m.free_bytes < iso_bytes && !m.overwritable && !m.rewritable => {
            return Err(Error::DoesNotFit {
                needed_mb: iso_bytes / 1_000_000,
                capacity_mb: m.free_bytes / 1_000_000,
            })
        }
        _ => {}
    }
    let r = Arc::clone(rep);
    let on_progress: ProgressFn = Arc::new(move |p: BurnProgress| {
        r.progress(
            p.fraction.unwrap_or(0.0),
            Some(p.phase.label().to_string()),
            p.remaining_s,
        );
    });
    default_burner().burn_image(
        &drive,
        image,
        &BurnOptions {
            verify: burn.verify,
            speed: None,
        },
        on_progress,
    )
}

/// Expected size of the disc image.
fn estimate_disc_bytes(
    job: &DiscJob,
    infos: &[VideoInfo],
    video_kbps: Option<u32>,
) -> Result<u64, Error> {
    if infos.is_empty() {
        let mut bytes = 0;
        for p in &job.inputs {
            bytes += inputs::tree_size(p)?.bytes;
        }
        return Ok(bytes + bytes / 30);
    }
    let total_s: f64 = infos.iter().map(|v| v.duration_s).sum();
    let kbps = video_kbps.unwrap_or(8_000) + 448; // + audio, generous
    Ok((total_s * kbps as f64 * 1000.0 / 8.0 * 1.05) as u64)
}

/// Short text for errors shown in the GUI.
pub fn error_text(e: &Error) -> String {
    match e {
        Error::Cancelled => "Cancelled.".into(),
        Error::NoMedia => "No disc in the drive.".into(),
        Error::NoSpace {
            path,
            needed_mb,
            free_mb,
        } => format!(
            "Not enough disk space on {path}: about {} GB needed, {} GB free.",
            needed_mb.div_ceil(1000),
            free_mb / 1000
        ),
        Error::DoesNotFit {
            needed_mb,
            capacity_mb,
        } => format!("Does not fit on the disc: {needed_mb} MB needed, {capacity_mb} MB available."),
        Error::DoesNotFitTime {
            needed_s,
            capacity_s,
        } => format!(
            "Too long for the CD: {}:{:02} min needed, {}:{:02} min available.",
            needed_s / 60,
            needed_s % 60,
            capacity_s / 60,
            capacity_s % 60
        ),
        Error::InvalidInput(msg) => {
            let mut c = msg.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str() + ".")
                .unwrap_or_default()
        }
        Error::MediaNotBlank(kind) => format!(
            "The {kind} is not blank. Erase rewritable discs first (\"Erase\" button next to the disc)."
        ),
        Error::MediaNotWritable(why) => format!("Disc cannot be written: {why}"),
        Error::ToolMissing(t) => format!("{t} is missing – see tool status at the top right."),
        Error::CommandFailed {
            program, output, ..
        } => {
            let last = output.lines().rev().find(|l| !l.trim().is_empty());
            format!(
                "{program} failed{}",
                last.map(|l| format!(": {}", l.trim())).unwrap_or_default()
            )
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_request_from_frontend_json() {
        let json = r#"{"kind":"audio","paths":["a.mp3"],"title":"T","media":"cd80",
          "audio":{"media":"cd74","album":{"title":"Album","performer":"Band","songwriter":"",
            "composer":"","arranger":"","message":"Hi","genre":"Rock","discId":"X1",
            "upcEan":"4006381333931","cdText":true,"copyPermitted":false},
          "tracks":[{"path":"a.mp3","title":"Song","performer":"P","songwriter":"",
            "composer":"","arranger":"","message":"","isrc":"CHABC2500001","pauseS":0,
            "preEmphasis":true}]},
          "isoPath":null,"burn":null}"#;
        let req: JobRequest = serde_json::from_str(json).unwrap();
        let a = req.audio.unwrap();
        let mut info = AudioInfo::assumed(Path::new("a.mp3"), 61.0);
        info.title = "x".into();
        let job = audio_job(&a, &[info], Path::new("w"));
        assert_eq!(job.length, CdLength::Min74);
        assert_eq!(job.album.text.title, "Album");
        assert_eq!(job.album.text.message, "Hi");
        assert_eq!(job.album.disc_id, "X1");
        assert!(!job.album.copy_permitted && job.album.cd_text);
        let t = &job.tracks[0];
        assert_eq!(
            (t.text.title.as_str(), t.isrc.as_str()),
            ("Song", "CHABC2500001")
        );
        assert!(t.pre_emphasis);
        assert_eq!(t.duration_s, 61.0);
    }
}
