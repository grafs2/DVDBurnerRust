//! Running a disc job (video DVD or data disc) from the GUI: plan with
//! burner-core, execute with progress events, optionally burn.
//!
//! Progress goes to the frontend as `job-event` events; the command itself
//! resolves when the job is done (or failed / cancelled).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use burner_core::burn::{default_burner, select_drive, BurnOptions, BurnProgress, ProgressFn};
use burner_core::job::{AspectRatio, DiscJob, DiscKind, MediaSize};
use burner_core::pipeline::{self, Event, Planner};
use burner_core::probe::{self, VideoInfo};
use burner_core::runner::Runner;
use burner_core::tools::Toolbox;
use burner_core::Error;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRequest {
    /// `dvd` or `data`.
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
    /// Where to keep the ISO. `None` = temporary (burn only).
    pub iso_path: Option<String>,
    pub burn: Option<BurnRequest>,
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
    cancel: Arc<AtomicBool>,
) -> Result<JobDone, Error> {
    let started = Instant::now();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let work_dir = std::env::temp_dir()
        .join("DVDBurner")
        .join(format!("job-{stamp}"));
    std::fs::create_dir_all(&work_dir)?;
    let keep_iso = req.iso_path.is_some();
    let image = req
        .iso_path
        .clone()
        .map(PathBuf::from)
        .unwrap_or_else(|| work_dir.join("disc.iso"));
    let iso_existed = image.exists();

    let result = run_in(app, &req, tools, videos, cancel, &work_dir, &image);

    // Clean up: the work dir always, a half-written ISO on failure.
    let _ = std::fs::remove_dir_all(&work_dir);
    if result.is_err() && keep_iso && !iso_existed {
        let _ = std::fs::remove_file(&image);
    }
    let (iso_bytes, burned) = result?;
    Ok(JobDone {
        iso: keep_iso.then(|| image.display().to_string()),
        iso_bytes,
        burned,
        seconds: started.elapsed().as_secs_f64(),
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
        let aspect = match req.aspect.as_str() {
            "16:9" => AspectRatio::SixteenNine,
            "4:3" => AspectRatio::FourThree,
            _ => probe::choose_aspect(&infos),
        };
        DiscKind::DvdVideo {
            title: req.title.clone(),
            aspect,
            chapter_minutes: req.chapters,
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

    // German step labels, mirroring the plan.
    let mut steps: Vec<String> = Vec::new();
    for (i, cmd) in plan.commands.iter().enumerate() {
        steps.push(match infos.get(i) {
            Some(v) => format!(
                "Titel {} umwandeln · {}",
                i + 1,
                v.path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default()
            ),
            None if cmd.description.contains("DVD-Video") => "DVD-Struktur erstellen".into(),
            None => cmd.description.clone(),
        });
    }
    if plan.image.is_some() {
        steps.push("Image erstellen".into());
    }
    if req.burn.is_some() {
        steps.push("Brennen".into());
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

    rep.send(JobEvent::Step {
        index: steps.len() - 1,
    });
    let burner = default_burner();
    let drives = burner.list_drives()?;
    let drive = select_drive(&drives, &burn.drive_id)
        .cloned()
        .ok_or_else(|| Error::DriveNotFound(burn.drive_id.clone()))?;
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
    let r = Arc::clone(&rep);
    let on_progress: ProgressFn = Arc::new(move |p: BurnProgress| {
        r.progress(
            p.fraction.unwrap_or(0.0),
            Some(p.phase.label().to_string()),
            p.remaining_s,
        );
    });
    burner.burn_image(
        &drive,
        image,
        &BurnOptions {
            verify: burn.verify,
            speed: None,
        },
        on_progress,
    )?;
    Ok((iso_bytes, true))
}

/// Short German text for errors shown in the GUI.
pub fn error_text(e: &Error) -> String {
    match e {
        Error::Cancelled => "Abgebrochen.".into(),
        Error::NoMedia => "Kein Medium im Laufwerk.".into(),
        Error::DoesNotFit {
            needed_mb,
            capacity_mb,
        } => format!("Passt nicht auf die Disc: {needed_mb} MB nötig, {capacity_mb} MB verfügbar."),
        Error::MediaNotBlank(kind) => format!(
            "Die {kind} ist nicht leer. Wiederbeschreibbare Discs zuerst löschen (start.bat erase)."
        ),
        Error::MediaNotWritable(why) => format!("Medium nicht beschreibbar: {why}"),
        Error::ToolMissing(t) => format!("{t} fehlt – siehe Tool-Status oben rechts."),
        Error::CommandFailed {
            program, output, ..
        } => {
            let last = output.lines().rev().find(|l| !l.trim().is_empty());
            format!(
                "{program} ist fehlgeschlagen{}",
                last.map(|l| format!(": {}", l.trim())).unwrap_or_default()
            )
        }
        other => other.to_string(),
    }
}
