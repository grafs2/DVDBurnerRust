use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use burner_core::burn::{default_burner, select_drive, BurnOptions, DriveInfo};
use burner_core::job::{AspectRatio, DiscJob, DiscKind, MediaSize};
use burner_core::pipeline::Planner;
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
    /// Create a data disc image (and optionally burn it).
    Data {
        #[arg(long, default_value = "DATA")]
        label: String,
        #[arg(long, value_enum, default_value_t = Media::Dvd5)]
        media: Media,
        #[arg(long, short)]
        out: PathBuf,
        /// Burn the image afterwards to this drive (index, letter or id).
        #[arg(long, value_name = "DRIVE")]
        burn: Option<String>,
        #[command(flatten)]
        burn_flags: BurnFlags,
        inputs: Vec<PathBuf>,
    },
    /// Burn an existing image file.
    Burn {
        /// Drive (index from `burner drives`, drive letter like `E:`, or id).
        #[arg(long, short)]
        drive: String,
        #[command(flatten)]
        burn_flags: BurnFlags,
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
    /// Create a DVD-Video image (PAL, no menu, autoplay).
    Dvd {
        #[arg(long, default_value = "DVD")]
        title: String,
        #[arg(long, value_enum, default_value_t = Media::Dvd5)]
        media: Media,
        #[arg(long, value_enum, default_value_t = Aspect::Wide)]
        aspect: Aspect,
        /// Chapter interval in minutes (0 = none).
        #[arg(long, default_value_t = 5)]
        chapters: u32,
        /// Total duration in seconds (temporary until ffprobe analysis is implemented).
        #[arg(long, default_value_t = 3600.0)]
        duration: f64,
        #[arg(long, short)]
        out: PathBuf,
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
    /// 4:3
    Standard,
    /// 16:9
    Wide,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let toolbox = Toolbox::new(Some(cli.tools_dir.clone()));

    let (job, seconds) = match cli.cmd {
        Cmd::Doctor => return doctor(&toolbox),
        Cmd::Drives => return drives(),
        Cmd::Burn {
            drive,
            burn_flags,
            image,
        } => return burn(&drive, &image, &burn_flags, cli.dry_run),
        Cmd::Erase { drive, full, yes } => return erase(&drive, full, yes, cli.dry_run),
        Cmd::Data {
            label,
            media,
            out,
            burn: burn_to,
            burn_flags,
            inputs,
        } => {
            let job = DiscJob {
                kind: DiscKind::Data { label },
                media: media.into(),
                inputs,
                work_dir: cli.work_dir.clone(),
                image: out,
            };
            if cfg!(windows) {
                data_image_imapi(&job, cli.dry_run)?;
            } else {
                run_pipeline(&toolbox, &job, 0.0, cli.dry_run)?;
            }
            if let Some(d) = burn_to {
                burn(&d, &job.image, &burn_flags, cli.dry_run)?;
            }
            return Ok(());
        }
        Cmd::Dvd {
            title,
            media,
            aspect,
            chapters,
            duration,
            out,
            inputs,
        } => (
            DiscJob {
                kind: DiscKind::DvdVideo {
                    title,
                    aspect: match aspect {
                        Aspect::Standard => AspectRatio::FourThree,
                        Aspect::Wide => AspectRatio::SixteenNine,
                    },
                    chapter_minutes: chapters,
                },
                media: media.into(),
                inputs,
                work_dir: cli.work_dir.clone(),
                image: out,
            },
            duration,
        ),
        Cmd::Bluray {
            title,
            media,
            out,
            inputs,
        } => (
            DiscJob {
                kind: DiscKind::BluRay { title },
                media: media.into(),
                inputs,
                work_dir: cli.work_dir.clone(),
                image: out,
            },
            0.0,
        ),
    };

    run_pipeline(&toolbox, &job, seconds, cli.dry_run)
}

fn run_pipeline(toolbox: &Toolbox, job: &DiscJob, seconds: f64, dry_run: bool) -> Result<()> {
    if !dry_run {
        std::fs::create_dir_all(&job.work_dir).context("creating work dir")?;
    }
    let steps = Planner::new(toolbox, dry_run).plan(job, seconds)?;
    Runner::new(dry_run).run_all(&steps, |i, n, s| {
        println!("[{i}/{n}] {}", s.description);
        if dry_run {
            println!("      {s}");
        }
    })?;
    println!("Image: {}", job.image.display());
    Ok(())
}

/// Data image via IMAPI2FS (Windows, no external tool needed).
fn data_image_imapi(job: &DiscJob, dry_run: bool) -> Result<()> {
    let DiscKind::Data { label } = &job.kind else {
        unreachable!()
    };
    println!(
        "[1/1] Build data image (ISO 9660 + Joliet + UDF, IMAPI2FS) → {}",
        job.image.display()
    );
    if dry_run {
        for i in &job.inputs {
            println!("      + {}", i.display());
        }
        return Ok(());
    }
    let spec = burner_core::image::DataImageSpec {
        label,
        inputs: &job.inputs,
        media: job.media,
        out: &job.image,
    };
    let mut last_pct = u64::MAX;
    let summary = burner_core::image::build_data_image(&spec, &mut |done, total| {
        let pct = (done * 100).checked_div(total).unwrap_or(100);
        if pct != last_pct {
            last_pct = pct;
            print!("\r      {pct:3} %  ({} / {})", mb(done), mb(total));
            let _ = std::io::stdout().flush();
        }
    })?;
    println!();
    println!(
        "Image: {}  ({}, {} Dateien, {} Ordner)",
        job.image.display(),
        mb(summary.bytes),
        summary.files,
        summary.directories
    );
    Ok(())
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

fn burn(sel: &str, image: &Path, flags: &BurnFlags, dry_run: bool) -> Result<()> {
    if dry_run {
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

fn erase(sel: &str, full: bool, yes: bool, dry_run: bool) -> Result<()> {
    let mode = if full { "vollständig" } else { "schnell" };
    if dry_run {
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
