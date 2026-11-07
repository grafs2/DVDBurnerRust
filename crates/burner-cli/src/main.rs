use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use burner_core::burn::{default_burner, select_drive, BurnOptions, DriveInfo};
use burner_core::capacity;
use burner_core::job::{AspectRatio, DiscJob, DiscKind, MediaSize};
use burner_core::pipeline::{self, Event, Plan, Planner};
use burner_core::probe::{self, VideoInfo};
use burner_core::runner::Runner;
use burner_core::tools::{Tool, Toolbox};
use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(name = "burner", version, about = "Data / DVD-Video / Blu-ray burner")]
struct Cli {
    /// Directory with portable tools (ffmpeg, dvdauthor, tsMuxeR, xorriso).
    #[arg(long, global = true, default_value = "tools")]
    tools_dir: PathBuf,

    /// Working directory for intermediate files.
    #[arg(long, global = true, default_value = "work")]
    work_dir: PathBuf,

    /// Only print the planned steps, do not execute anything.
    #[arg(long, global = true)]
    dry_run: bool,

    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Check that required tools are available.
    Doctor,
    /// List optical drives and the inserted media.
    Drives,
    /// Analyse video files (duration, resolution, aspect ratio).
    Probe { inputs: Vec<PathBuf> },
    /// Create a data disc image (and optionally burn it).
    Data {
        #[arg(long, default_value = "DATA")]
        label: String,
        #[arg(long, value_enum, default_value_t = Media::Dvd5)]
        media: Media,
        #[arg(long, short)]
        out: PathBuf,
        #[command(flatten)]
        burn: BurnArgs,
        inputs: Vec<PathBuf>,
    },
    /// Create a DVD-Video image (PAL, no menu, autoplay) and optionally burn it.
    Dvd {
        #[arg(long, default_value = "DVD")]
        title: String,
        #[arg(long, value_enum, default_value_t = Media::Dvd5)]
        media: Media,
        /// Picture format of the disc; `auto` follows the videos.
        #[arg(long, value_enum, default_value_t = Aspect::Auto)]
        aspect: Aspect,
        /// Chapter interval in minutes (0 = none).
        #[arg(long, default_value_t = 5)]
        chapters: u32,
        /// Assumed total duration in seconds for dry runs without ffprobe.
        #[arg(long)]
        duration: Option<f64>,
        /// Keep intermediate files (MPEG-2, VIDEO_TS) in the work directory.
        #[arg(long)]
        keep_work: bool,
        #[arg(long, short)]
        out: PathBuf,
        #[command(flatten)]
        burn: BurnArgs,
        inputs: Vec<PathBuf>,
    },
    /// Create a Blu-ray image (no menu).
    Bluray {
        #[arg(long, default_value = "BLURAY")]
        title: String,
        #[arg(long, value_enum, default_value_t = Media::Bd25)]
        media: Media,
        #[arg(long, short)]
        out: PathBuf,
        inputs: Vec<PathBuf>,
    },
    /// Burn an existing image file.
    Burn {
        /// Drive (index from `burner drives`, drive letter like `E:`, or id).
        #[arg(long, short)]
        drive: String,
        #[command(flatten)]
        flags: BurnFlags,
        image: PathBuf,
    },
    /// Erase a rewritable medium (CD-RW, DVD-RW).
    Erase {
        #[arg(long, short)]
        drive: String,
        /// Full erase (slow) instead of quick erase.
        #[arg(long)]
        full: bool,
        /// Do not ask for confirmation.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(clap::Args)]
struct BurnArgs {
    /// Burn the image afterwards to this drive (index, letter or id).
    #[arg(long = "burn", value_name = "DRIVE")]
    drive: Option<String>,
    #[command(flatten)]
    flags: BurnFlags,
}

#[derive(clap::Args)]
struct BurnFlags {
    /// Full read-back verification after burning.
    #[arg(long)]
    verify: bool,
    /// Do not ask for confirmation before burning.
    #[arg(long)]
    yes: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Media {
    Cd,
    Dvd5,
    Dvd9,
    Bd25,
    Bd50,
}

impl From<Media> for MediaSize {
    fn from(m: Media) -> Self {
        match m {
            Media::Cd => MediaSize::Cd700,
            Media::Dvd5 => MediaSize::Dvd5,
            Media::Dvd9 => MediaSize::Dvd9,
            Media::Bd25 => MediaSize::Bd25,
            Media::Bd50 => MediaSize::Bd50,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Aspect {
    /// Follow the input videos (majority of playing time).
    Auto,
    /// 4:3
    Standard,
    /// 16:9
    Wide,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let tb = Toolbox::new(Some(cli.tools_dir.clone()));
    let dry = cli.dry_run;

    match cli.cmd {
        Cmd::Doctor => doctor(&tb),
        Cmd::Drives => drives(),
        Cmd::Probe { inputs } => {
            let infos = inputs
                .iter()
                .map(|i| probe::analyze(&tb, i))
                .collect::<burner_core::Result<Vec<_>>>()?;
            print_videos(&infos);
            Ok(())
        }
        Cmd::Burn {
            drive,
            flags,
            image,
        } => burn(&drive, &image, &flags, dry),
        Cmd::Erase { drive, full, yes } => erase(&drive, full, yes, dry),
        Cmd::Data {
            label,
            media,
            out,
            burn: b,
            inputs,
        } => {
            let job = DiscJob {
                kind: DiscKind::Data { label },
                media: media.into(),
                inputs,
                work_dir: cli.work_dir,
                image: out,
            };
            let plan = Planner::new(&tb, dry).plan(&job, &[])?;
            run_plan(&plan, dry)?;
            burn_after(&b, &job.image, dry)
        }
        Cmd::Dvd {
            title,
            media,
            aspect,
            chapters,
            duration,
            keep_work,
            out,
            burn: b,
            inputs,
        } => {
            let videos = analyze_all(&tb, &inputs, duration, dry)?;
            print_videos(&videos);
            let aspect = match aspect {
                Aspect::Auto => probe::choose_aspect(&videos),
                Aspect::Standard => AspectRatio::FourThree,
                Aspect::Wide => AspectRatio::SixteenNine,
            };
            let job = DiscJob {
                kind: DiscKind::DvdVideo {
                    title,
                    aspect,
                    chapter_minutes: chapters,
                },
                media: media.into(),
                inputs,
                work_dir: cli.work_dir,
                image: out,
            };
            let plan = Planner::new(&tb, dry).plan(&job, &videos)?;
            if let Some(kbps) = plan.video_kbps {
                println!(
                    "DVD: PAL 720×576, {} – Video {kbps} kbit/s, Qualität: {}\n",
                    aspect.as_ffmpeg(),
                    capacity::dvd_quality_hint(kbps)
                );
            }
            run_plan(&plan, dry)?;
            if !dry && !keep_work {
                pipeline::remove_temp(&plan);
            }
            println!("Tipp: Image vor dem Brennen in VLC prüfen (Medien → Disc öffnen → ISO).");
            burn_after(&b, &job.image, dry)
        }
        Cmd::Bluray {
            title,
            media,
            out,
            inputs,
        } => {
            let job = DiscJob {
                kind: DiscKind::BluRay { title },
                media: media.into(),
                inputs,
                work_dir: cli.work_dir,
                image: out,
            };
            let plan = Planner::new(&tb, dry).plan(&job, &[])?;
            run_plan(&plan, dry)
        }
    }
}

/// Analyse every input. In dry-run mode missing files / ffprobe are replaced
/// by assumptions so the plan can still be shown.
fn analyze_all(
    tb: &Toolbox,
    inputs: &[PathBuf],
    duration: Option<f64>,
    dry: bool,
) -> Result<Vec<VideoInfo>> {
    if inputs.is_empty() {
        return Err(burner_core::Error::NoInput.into());
    }
    let assumed = duration.unwrap_or(3600.0) / inputs.len() as f64;
    let can_probe = tb.find(Tool::Ffprobe).is_some();
    let mut out = Vec::new();
    for input in inputs {
        if dry && (!can_probe || !input.is_file()) {
            out.push(VideoInfo::assumed(input, assumed));
            continue;
        }
        out.push(probe::analyze(tb, input)?);
    }
    if dry && out.iter().any(|v| v.video_codec == "?") {
        println!("(Dry-Run: nicht analysierbare Eingaben als 16:9 / {assumed:.0} s angenommen)\n");
    }
    Ok(out)
}

fn print_videos(videos: &[VideoInfo]) {
    for v in videos {
        println!(
            "{:<40} {:>9}  {:>4}×{:<4}  {:>5.2}:1  {:>5.2} fps  {:<6} {}",
            file_label(&v.path),
            hms(v.duration_s),
            v.width,
            v.height,
            v.dar,
            v.fps,
            v.video_codec,
            if v.has_audio { "Ton" } else { "ohne Ton" }
        );
    }
    let total: f64 = videos.iter().map(|v| v.duration_s).sum();
    println!("{:<40} {:>9}\n", "Total", hms(total));
}

fn run_plan(plan: &Plan, dry: bool) -> Result<()> {
    let mut last_pct = u64::MAX;
    pipeline::execute(plan, &Runner::new(dry), &mut |e| match e {
        Event::Step {
            index,
            total,
            description,
            command,
        } => {
            println!("[{index}/{total}] {description}");
            if dry {
                match command {
                    Some(c) => println!("      {c}"),
                    None => {
                        if let Some(img) = &plan.image {
                            for i in &img.inputs {
                                println!("      + {}", i.display());
                            }
                            println!("      → {}", img.out.display());
                        }
                    }
                }
            }
        }
        Event::ImageProgress { done, total } => {
            let pct = (done * 100).checked_div(total).unwrap_or(100);
            if pct != last_pct {
                last_pct = pct;
                print!("\r      {pct:3} %  ({} / {})", mb(done), mb(total));
                let _ = std::io::stdout().flush();
                if done == total {
                    println!();
                }
            }
        }
    })?;
    if dry {
        for f in &plan.files {
            println!("\n--- {} ---\n{}", f.path.display(), f.contents);
        }
    }
    if let Some(img) = &plan.image {
        if !dry {
            println!("Image: {}", img.out.display());
        }
    }
    Ok(())
}

fn burn_after(b: &BurnArgs, image: &Path, dry: bool) -> Result<()> {
    match &b.drive {
        Some(d) => burn(d, image, &b.flags, dry),
        None => Ok(()),
    }
}

fn drives() -> Result<()> {
    let drives = default_burner().list_drives()?;
    if drives.is_empty() {
        println!("Keine Brenner gefunden.");
    }
    for (i, d) in drives.iter().enumerate() {
        println!("[{i}] {}  {}", d.mount_points.join(" "), d.display_name);
        println!("    Medium: {}", media_line(d));
        println!("    Id:     {}", d.id);
    }
    Ok(())
}

fn media_line(d: &DriveInfo) -> String {
    match &d.media {
        None => "keins".into(),
        Some(m) if !m.supported => format!("{} ({})", m.kind, m.status_text()),
        Some(m) => format!(
            "{} – {} – {} frei von {}",
            m.kind,
            m.status_text(),
            mb(m.free_bytes),
            mb(m.total_bytes)
        ),
    }
}

fn find_drive(sel: &str) -> Result<DriveInfo> {
    let drives = default_burner().list_drives()?;
    select_drive(&drives, sel)
        .cloned()
        .ok_or_else(|| burner_core::Error::DriveNotFound(sel.into()).into())
}

fn burn(sel: &str, image: &Path, flags: &BurnFlags, dry: bool) -> Result<()> {
    if dry {
        println!(
            "[burn] {} → Laufwerk {sel}{}",
            image.display(),
            if flags.verify {
                " (mit Verifikation)"
            } else {
                ""
            }
        );
        return Ok(());
    }
    let size = std::fs::metadata(image)
        .with_context(|| format!("image {}", image.display()))?
        .len();
    let drive = find_drive(sel)?;
    println!("Image:    {} ({})", image.display(), mb(size));
    println!(
        "Laufwerk: {} {}",
        drive.mount_points.join(" "),
        drive.display_name
    );
    println!("Medium:   {}", media_line(&drive));
    match &drive.media {
        None => return Err(burner_core::Error::NoMedia.into()),
        Some(m) if m.free_bytes < size && !m.rewritable => {
            return Err(burner_core::Error::DoesNotFit {
                needed_mb: size / 1_000_000,
                capacity_mb: m.free_bytes / 1_000_000,
            }
            .into())
        }
        _ => {}
    }
    if !flags.yes && !confirm("Jetzt brennen?")? {
        bail!("abgebrochen");
    }
    println!("Brenne … (Fortschrittsanzeige folgt später; bitte Laufwerk nicht entnehmen)");
    let opts = BurnOptions {
        verify: flags.verify,
        speed: None,
    };
    default_burner().burn_image(&drive, image, &opts)?;
    println!("Fertig.");
    Ok(())
}

fn erase(sel: &str, full: bool, yes: bool, dry: bool) -> Result<()> {
    let mode = if full { "vollständig" } else { "schnell" };
    if dry {
        println!("[erase] Laufwerk {sel} ({mode})");
        return Ok(());
    }
    let drive = find_drive(sel)?;
    println!(
        "Laufwerk: {} {}",
        drive.mount_points.join(" "),
        drive.display_name
    );
    println!("Medium:   {}", media_line(&drive));
    if !yes
        && !confirm(&format!(
            "Medium {mode} löschen? Alle Daten gehen verloren."
        ))?
    {
        bail!("abgebrochen");
    }
    default_burner().erase(&drive, full)?;
    println!("Gelöscht.");
    Ok(())
}

fn confirm(question: &str) -> Result<bool> {
    print!("{question} Zum Bestätigen 'ja' eingeben: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().eq_ignore_ascii_case("ja"))
}

fn mb(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.2} GB", bytes as f64 / 1e9)
    } else {
        format!("{:.1} MB", bytes as f64 / 1e6)
    }
}

fn hms(seconds: f64) -> String {
    let s = seconds.round() as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn file_label(p: &Path) -> String {
    let name = p
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string());
    if name.chars().count() > 40 {
        let short: String = name.chars().take(37).collect();
        format!("{short}...")
    } else {
        name
    }
}

fn doctor(tb: &Toolbox) -> Result<()> {
    let mut missing_required = false;
    for t in Tool::ALL {
        let found = tb.find(t);
        let mark = match (&found, t.required_here()) {
            (Some(_), _) => "OK  ",
            (None, true) => {
                missing_required = true;
                "FEHLT"
            }
            (None, false) => "opt.",
        };
        println!(
            "{mark} {:<10} {:<45} {}",
            t.name(),
            t.purpose(),
            found.map(|p| p.display().to_string()).unwrap_or_default()
        );
    }
    if missing_required {
        println!("\nFehlende Tools in den Ordner `tools/` legen oder in den PATH aufnehmen.");
    }
    Ok(())
}
