mod progress;

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use burner_core::audio_cd::{self, AudioCdJob, AudioInfo, CdLength};
use burner_core::burn::{
    default_burner, select_drive, BurnOptions, BurnPhase, BurnProgress, DriveInfo, ProgressFn,
};
use burner_core::inputs::{self, SortOrder};
use burner_core::job::{AspectRatio, DiscJob, DiscKind, DvdMenu, MediaSize};
use burner_core::pipeline::{self, Event, Plan, Planner};
use burner_core::probe::{self, VideoInfo};
use burner_core::runner::Runner;
use burner_core::tools::{Tool, Toolbox};
use burner_core::{bluray, capacity, menu, menu_theme};
use clap::{Parser, Subcommand, ValueEnum};
use progress::Bar;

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
        /// Order of wildcard matches (explicit files keep their position).
        #[arg(long, value_enum, default_value_t = Sort::Name)]
        sort: Sort,
        /// Files and folders; wildcards like `*.jpg` are expanded.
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
        /// Start with a simple menu (play all + one button per title)
        /// instead of playing the titles right away.
        #[arg(long)]
        menu: bool,
        /// Background image for the menu (implies --menu).
        #[arg(long, value_name = "BILD")]
        menu_bg: Option<PathBuf>,
        /// Menu design (see `burner menu-preview --list`; implies --menu).
        #[arg(long, value_name = "DESIGN")]
        menu_theme: Option<String>,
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
        /// Order of wildcard matches (explicit files keep their position).
        #[arg(long, value_enum, default_value_t = Sort::Name)]
        sort: Sort,
        /// Videos in playing order; wildcards like `*.mp4` are expanded.
        inputs: Vec<PathBuf>,
    },
    /// Create a Blu-ray image (no menu, autoplay, 1080 H.264 + AC3).
    Bluray {
        #[arg(long, default_value = "BLURAY")]
        title: String,
        #[arg(long, value_enum, default_value_t = Media::Bd25)]
        media: Media,
        /// Chapter interval in minutes (0 = only at title starts).
        #[arg(long, default_value_t = 5)]
        chapters: u32,
        /// Assumed total duration in seconds for dry runs without ffprobe.
        #[arg(long)]
        duration: Option<f64>,
        /// Keep intermediate files (H.264/AC3 titles) in the work directory.
        #[arg(long)]
        keep_work: bool,
        #[arg(long, short)]
        out: PathBuf,
        #[command(flatten)]
        burn: BurnArgs,
        /// Order of wildcard matches (explicit files keep their position).
        #[arg(long, value_enum, default_value_t = Sort::Name)]
        sort: Sort,
        /// Videos in playing order; wildcards like `*.mp4` are expanded.
        inputs: Vec<PathBuf>,
    },
    /// Create an audio CD for CD players (burn it and/or save it as BIN/CUE).
    ///
    /// Texts default to the files' tags (title, artist, album, composer,
    /// ISRC). CD-Text, ISRC and UPC/EAN need a drive with disc-at-once.
    Audio {
        /// Album title (CD-Text); default: album tag.
        #[arg(long)]
        title: Option<String>,
        /// Album performer; default: album artist tag.
        #[arg(long)]
        performer: Option<String>,
        #[arg(long, default_value = "")]
        songwriter: String,
        #[arg(long, default_value = "")]
        composer: String,
        #[arg(long, default_value = "")]
        arranger: String,
        /// Free text message (CD-Text).
        #[arg(long, default_value = "")]
        message: String,
        /// Genre, e.g. "Rock" (CD-Text genre code + text); default: genre tag.
        #[arg(long)]
        genre: Option<String>,
        /// UPC/EAN barcode (12/13 digits), written as Media Catalog Number.
        #[arg(long, default_value = "")]
        upc: String,
        /// Catalogue number of the publisher (CD-Text disc id).
        #[arg(long, default_value = "")]
        disc_id: String,
        /// Pause between tracks in seconds (0 = gapless, standard 2).
        #[arg(long, default_value_t = 2.0)]
        pause: f64,
        /// Do not write CD-Text.
        #[arg(long)]
        no_cd_text: bool,
        /// Mark the tracks as "digital copy prohibited".
        #[arg(long)]
        no_copy: bool,
        /// Blank length in minutes.
        #[arg(long, value_enum, default_value_t = CdLen::Min80)]
        length: CdLen,
        /// Assumed duration per track in seconds for dry runs without ffprobe.
        #[arg(long)]
        duration: Option<f64>,
        /// Save as BIN/CUE (album.cue → album.bin + album.cue + album.cdt).
        #[arg(long, short)]
        out: Option<PathBuf>,
        #[command(flatten)]
        burn: BurnArgs,
        /// Order of wildcard matches (explicit files keep their position).
        #[arg(long, value_enum, default_value_t = Sort::Name)]
        sort: Sort,
        /// Audio files (MP3, FLAC, WAV, M4A, OGG …) in playing order;
        /// folders and wildcards are expanded.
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
    /// Preview images of the DVD menu designs (PNG, page 1).
    MenuPreview {
        /// Design id, or `all`.
        #[arg(long, default_value = "all")]
        theme: String,
        /// List the available designs.
        #[arg(long)]
        list: bool,
        #[arg(long, default_value = "Holiday 2025")]
        title: String,
        /// Background image instead of the design's own background.
        #[arg(long, value_name = "BILD")]
        bg: Option<PathBuf>,
        /// Output directory.
        #[arg(long, short, default_value = ".")]
        out: PathBuf,
        /// Title durations in seconds, comma-separated (default: sample values).
        #[arg(long, value_delimiter = ',')]
        durations: Vec<f64>,
        /// Example title names (default: a few sample names).
        names: Vec<String>,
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
enum CdLen {
    /// 74 min / 650 MB
    #[value(name = "74")]
    Min74,
    /// 80 min / 700 MB
    #[value(name = "80")]
    Min80,
}

#[derive(Clone, Copy, ValueEnum)]
enum Sort {
    /// File name, numbers by value (Tag 2 before Tag 10).
    Name,
    /// Recording date from the video metadata, else file modification time.
    Date,
}

impl From<Sort> for SortOrder {
    fn from(s: Sort) -> Self {
        match s {
            Sort::Name => SortOrder::Name,
            Sort::Date => SortOrder::Date,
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
            let infos = inputs::expand(&inputs, SortOrder::Name)?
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
        Cmd::Audio {
            title,
            performer,
            songwriter,
            composer,
            arranger,
            message,
            genre,
            upc,
            disc_id,
            pause,
            no_cd_text,
            no_copy,
            length,
            duration,
            out,
            burn: b,
            sort,
            inputs,
        } => {
            let infos = analyze_audio(&tb, &inputs, duration, dry, sort.into())?;
            let mut album = audio_cd::album_from_infos(&infos);
            if let Some(t) = title {
                album.text.title = t;
            }
            if let Some(p) = performer {
                album.text.performer = p;
            }
            if let Some(g) = genre {
                album.genre = g;
            }
            if !composer.is_empty() {
                album.text.composer = composer;
            }
            album.text.songwriter = songwriter;
            album.text.arranger = arranger;
            album.text.message = message;
            album.upc_ean = upc;
            album.disc_id = disc_id;
            album.cd_text = !no_cd_text;
            album.copy_permitted = !no_copy;
            let job = AudioCdJob {
                album,
                tracks: infos
                    .iter()
                    .map(|i| audio_cd::track_from_info(i, pause))
                    .collect(),
                length: match length {
                    CdLen::Min74 => CdLength::Min74,
                    CdLen::Min80 => CdLength::Min80,
                },
                work_dir: cli.work_dir,
            };
            audio(&tb, &job, out.as_deref(), &b, dry)
        }
        Cmd::MenuPreview {
            theme,
            list,
            title,
            bg,
            out,
            durations,
            names,
        } => menu_preview(
            &tb,
            &theme,
            list,
            &title,
            bg.as_deref(),
            &out,
            names,
            durations,
        ),
        Cmd::Data {
            label,
            media,
            out,
            burn: b,
            sort,
            inputs,
        } => {
            let inputs = inputs::expand(&inputs, sort.into())?;
            if inputs.len() > 1 {
                println!("{} entries:", inputs.len());
                for i in &inputs {
                    println!("  {}", i.display());
                }
                println!();
            }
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
            menu,
            menu_bg,
            menu_theme,
            duration,
            keep_work,
            out,
            burn: b,
            sort,
            inputs,
        } => {
            let videos = analyze_all(&tb, &inputs, duration, dry, sort.into())?;
            print_videos(&videos);
            let menu = (menu || menu_bg.is_some() || menu_theme.is_some()).then(|| DvdMenu {
                background: menu_bg,
                names: Vec::new(),
                theme: menu_theme.unwrap_or_else(|| "classic".into()),
            });
            let inputs: Vec<PathBuf> = videos.iter().map(|v| v.path.clone()).collect();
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
                    menu,
                },
                media: media.into(),
                inputs,
                work_dir: cli.work_dir,
                image: out,
            };
            let plan = Planner::new(&tb, dry).plan(&job, &videos)?;
            if let Some(kbps) = plan.video_kbps {
                println!(
                    "DVD: PAL 720×576, {} – Video {kbps} kbit/s, quality: {}\n",
                    aspect.as_ffmpeg(),
                    capacity::dvd_quality_hint(kbps)
                );
            }
            run_plan(&plan, dry)?;
            if !dry && !keep_work {
                pipeline::remove_temp(&plan);
            }
            println!("Tip: check the image in VLC before burning (Media → Open Disc → ISO).");
            burn_after(&b, &job.image, dry)
        }
        Cmd::Bluray {
            title,
            media,
            chapters,
            duration,
            keep_work,
            out,
            burn: b,
            sort,
            inputs,
        } => {
            let videos = analyze_all(&tb, &inputs, duration, dry, sort.into())?;
            print_videos(&videos);
            let job = DiscJob {
                kind: DiscKind::BluRay {
                    title,
                    chapter_minutes: chapters,
                },
                media: media.into(),
                inputs: videos.iter().map(|v| v.path.clone()).collect(),
                work_dir: cli.work_dir,
                image: out,
            };
            let plan = Planner::new(&tb, dry).plan(&job, &videos)?;
            if let Some(kbps) = plan.video_kbps {
                println!(
                    "Blu-ray: {} – Video {kbps} kbit/s, quality: {}
",
                    bluray::choose_bd_format(&videos).label(),
                    capacity::bluray_quality_hint(kbps)
                );
            }
            run_plan(&plan, dry)?;
            if !dry && !keep_work {
                pipeline::remove_temp(&plan);
            }
            burn_after(&b, &job.image, dry)
        }
    }
}

/// Expand wildcards, analyse every input and put them in playing order.
/// In dry-run mode missing files / ffprobe are replaced by assumptions so
/// the plan can still be shown.
fn analyze_all(
    tb: &Toolbox,
    args: &[PathBuf],
    duration: Option<f64>,
    dry: bool,
    sort: SortOrder,
) -> Result<Vec<VideoInfo>> {
    let groups = inputs::expand_groups(args, true)?;
    let count: usize = groups.iter().map(Vec::len).sum();
    if count == 0 {
        return Err(burner_core::Error::NoInput.into());
    }
    let assumed = duration.unwrap_or(3600.0) / count as f64;
    let can_probe = tb.find(Tool::Ffprobe).is_some();
    let mut analysed = Vec::with_capacity(groups.len());
    for group in groups {
        let mut infos = Vec::with_capacity(group.len());
        for input in group {
            if dry && (!can_probe || !input.is_file()) {
                infos.push(VideoInfo::assumed(&input, assumed));
            } else {
                infos.push(probe::analyze(tb, &input)?);
            }
        }
        analysed.push(infos);
    }
    let out = match sort {
        SortOrder::Name => analysed.into_iter().flatten().collect(),
        SortOrder::Date => inputs::sort_within_groups(analysed, VideoInfo::date_key),
    };
    if dry && out.iter().any(|v| v.video_codec == "?") {
        println!(
            "(dry run: inputs that cannot be analysed are assumed to be 16:9 / {assumed:.0} s)\n"
        );
    }
    Ok(out)
}

/// Expand folders / wildcards and analyse the audio files.
fn analyze_audio(
    tb: &Toolbox,
    args: &[PathBuf],
    duration: Option<f64>,
    dry: bool,
    sort: SortOrder,
) -> Result<Vec<AudioInfo>> {
    let args = inputs::expand_dropped_with(args, audio_cd::is_audio_file);
    let paths = inputs::expand(&args, sort)?;
    if paths.is_empty() {
        return Err(burner_core::Error::NoInput.into());
    }
    let can_probe = tb.find(Tool::Ffprobe).is_some();
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        if dry && (!can_probe || !p.is_file()) {
            out.push(AudioInfo::assumed(&p, duration.unwrap_or(240.0)));
        } else {
            out.push(audio_cd::analyze(tb, &p)?);
        }
    }
    Ok(out)
}

/// Decode, lay out and burn / save an audio CD.
fn audio(
    tb: &Toolbox,
    job: &AudioCdJob,
    out: Option<&Path>,
    b: &BurnArgs,
    dry: bool,
) -> Result<()> {
    if out.is_none() && b.drive.is_none() {
        bail!("nothing to do: give --out album.cue and/or --burn <drive>");
    }
    let or = |s: &str, d: &'static str| {
        if s.is_empty() {
            d.to_string()
        } else {
            s.to_string()
        }
    };
    let a = &job.album.text;
    println!(
        "Album:  {} – {}",
        or(&a.title, "(no title)"),
        or(&a.performer, "(no performer)")
    );
    for (i, t) in job.tracks.iter().enumerate() {
        println!(
            "{:>2}. {:<40} {:<24} {:>8}  {}",
            i + 1,
            shorten(&t.text.title, 40),
            shorten(&t.text.performer, 24),
            hms(t.duration_s),
            t.isrc
        );
    }
    let lay = audio_cd::layout_estimate(job);
    println!(
        "    {:<40} {:<24} {:>8}  of {} min{}\n",
        "Total (incl. pauses)",
        "",
        hms(lay.total_sectors as f64 / 75.0),
        job.length.sectors() / 75 / 60,
        if lay.gap_mode == audio_cd::GapMode::Gapless {
            ", gapless"
        } else {
            ""
        }
    );
    audio_cd::validate(job)?;

    let runner = Runner::new(dry);
    let cmds = audio_cd::decode_commands(tb, job, dry)?;
    if !dry {
        std::fs::create_dir_all(&job.work_dir)?;
    }
    let total = cmds.len() + 1;
    let mut bar = Bar::new();
    for (i, c) in cmds.iter().enumerate() {
        bar.restart();
        println!("[{}/{total}] {}", i + 1, c.description);
        if dry {
            println!("      {c}");
        }
        runner.run(c, &mut |f| {
            let eta = bar.eta(f);
            bar.draw(f, &eta);
        })?;
        bar.finish();
    }
    println!("[{total}/{total}] Lay out tracks (sectors, pauses)");
    if dry {
        if let Some(cue) = out {
            println!("      → {} (+ .bin, .cdt)", cue.display());
        }
        if let Some(d) = &b.drive {
            println!("[burn] audio CD → drive {d}");
        }
        return Ok(());
    }
    let disc = audio_cd::prepare(job, &mut |f| bar.draw(f, ""))?;
    bar.finish();
    let mut result = Ok(());
    if let Some(cue) = out {
        result = audio_cd::write_bin_cue(job, &disc, cue, &mut |d, t| {
            let f = if t == 0 { 1.0 } else { d as f64 / t as f64 };
            bar.draw(f, &format!("{} / {}", mb(d), mb(t)));
        })
        .map(|_| println!("\nImage: {}", cue.display()))
        .map_err(Into::into);
        bar.finish();
    }
    if result.is_ok() {
        if let Some(d) = &b.drive {
            result = burn_audio(d, &disc, &b.flags);
        }
    }
    for t in &disc.tracks {
        let _ = std::fs::remove_file(&t.pcm);
    }
    result
}

fn burn_audio(sel: &str, disc: &audio_cd::PreparedDisc, flags: &BurnFlags) -> Result<()> {
    let drive = find_drive(sel)?;
    println!(
        "Drive:    {} {}",
        drive.mount_points.join(" "),
        drive.display_name
    );
    println!("Disc:     {}", media_line(&drive));
    println!(
        "Content:  {} tracks, {}{}",
        disc.tracks.len(),
        hms(disc.duration_s()),
        if disc.cd_text.is_empty() {
            ""
        } else {
            ", CD-Text"
        }
    );
    if !flags.yes && !confirm("Burn audio CD now?")? {
        bail!("cancelled");
    }
    println!("Burning – do not open the drive or interrupt the process.");
    let state = Arc::new(Mutex::new((Bar::new(), None::<BurnPhase>)));
    let s = Arc::clone(&state);
    let on_progress: ProgressFn = Arc::new(move |p: BurnProgress| {
        let Ok(mut guard) = s.lock() else { return };
        let (bar, phase) = &mut *guard;
        if *phase != Some(p.phase) {
            *phase = Some(p.phase);
            bar.restart();
            if p.phase != BurnPhase::Completed {
                println!("  · {}", p.phase.label());
            }
        }
        if let Some(f) = p.fraction.filter(|_| p.phase == BurnPhase::Writing) {
            let eta = bar.eta(f);
            bar.draw(f, &eta);
        }
    });
    let opts = BurnOptions {
        verify: flags.verify,
        speed: None,
    };
    let notes = default_burner().burn_audio(&drive, disc, &opts, on_progress);
    if let Ok(mut g) = state.lock() {
        g.0.finish();
    }
    for n in notes? {
        println!("Note: {n}");
    }
    println!("Done – the disc can be removed.");
    Ok(())
}

fn shorten(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}...", s.chars().take(n - 3).collect::<String>())
    } else {
        s.to_string()
    }
}

fn print_videos(videos: &[VideoInfo]) {
    for (i, v) in videos.iter().enumerate() {
        let date = match (v.recorded, v.date_key()) {
            (Some(t), _) => probe::format_date(t),
            (None, Some(t)) => format!("{}*", probe::format_date(t)),
            (None, None) => "–".into(),
        };
        println!(
            "{:>2}. {:<40} {:<17} {:>9}  {:>4}×{:<4}  {:>5.2}:1  {:>5.2} fps  {:<6} {}",
            i + 1,
            file_label(&v.path),
            date,
            hms(v.duration_s),
            v.width,
            v.height,
            v.dar,
            v.fps,
            v.video_codec,
            if v.has_audio { "audio" } else { "no audio" }
        );
    }
    let total: f64 = videos.iter().map(|v| v.duration_s).sum();
    println!("    {:<40} {:<17} {:>9}", "Total", "", hms(total));
    if videos.iter().any(|v| v.recorded.is_none()) {
        println!("    (* = no recording date in the file, modification date used; times in UTC)");
    }
    println!();
}

#[allow(clippy::too_many_arguments)]
fn menu_preview(
    tb: &Toolbox,
    theme: &str,
    list: bool,
    title: &str,
    bg: Option<&Path>,
    out: &Path,
    names: Vec<String>,
    durations: Vec<f64>,
) -> Result<()> {
    if list {
        for t in &menu_theme::THEMES {
            println!("{:<11} {:<17} {}", t.id, t.name, t.description);
        }
        return Ok(());
    }
    let ffmpeg = tb.resolve(Tool::Ffmpeg, false)?;
    let fonts = menu::find_fonts(tb.local_dir.as_deref()).context("no font found")?;
    let names = if names.is_empty() {
        [
            "Arrival at the lake",
            "Boat trip",
            "Grandma's birthday",
            "Hike in the valley",
            "Goodbye",
        ]
        .map(String::from)
        .to_vec()
    } else {
        names
    };
    let durations: Vec<f64> = (0..names.len())
        .map(|i| durations.get(i).copied().unwrap_or(95.0 + 137.0 * i as f64))
        .collect();
    let themes: Vec<&menu_theme::Theme> = if theme == "all" {
        menu_theme::THEMES.iter().collect()
    } else {
        vec![menu_theme::theme(theme)]
    };
    std::fs::create_dir_all(out)?;
    let work = std::env::temp_dir().join(format!("burner-menu-preview-{}", std::process::id()));
    let runner = Runner::new(false);
    for t in themes {
        let dir = work.join(t.id);
        let png = out.join(format!("menu_{}.png", t.id));
        let (files, cmd) = menu::plan_preview(
            &ffmpeg,
            t,
            &fonts,
            title,
            &names,
            &durations,
            bg,
            0,
            &dir,
            Some(&png),
        );
        std::fs::create_dir_all(&dir)?;
        for (p, c) in files {
            std::fs::write(p, c)?;
        }
        runner.run(&cmd, &mut |_| {})?;
        println!("{:<11} {}", t.id, png.display());
    }
    let _ = std::fs::remove_dir_all(&work);
    Ok(())
}

fn run_plan(plan: &Plan, dry: bool) -> Result<()> {
    let mut bar = Bar::new();
    let result = pipeline::execute(plan, &Runner::new(dry), &mut |e| match e {
        Event::Step {
            index,
            total,
            description,
            command,
        } => {
            bar.restart();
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
        Event::StepProgress { fraction } => {
            let eta = bar.eta(fraction);
            bar.draw(fraction, &eta);
        }
        Event::ImageProgress { done, total } => {
            let fraction = if total == 0 {
                1.0
            } else {
                done as f64 / total as f64
            };
            bar.draw(fraction, &format!("{} / {}", mb(done), mb(total)));
        }
    });
    bar.finish();
    result?;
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
        println!("No burners found.");
    }
    for (i, d) in drives.iter().enumerate() {
        println!("[{i}] {}  {}", d.mount_points.join(" "), d.display_name);
        println!("    Disc:   {}", media_line(d));
        println!("    Id:     {}", d.id);
    }
    Ok(())
}

fn media_line(d: &DriveInfo) -> String {
    match &d.media {
        None => "none".into(),
        Some(m) if !m.supported => format!("{} ({})", m.kind, m.status_text()),
        Some(m) => format!(
            "{} – {} – {} free of {}",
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
            "[burn] {} → drive {sel}{}",
            image.display(),
            if flags.verify {
                " (with verification)"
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
        "Drive:    {} {}",
        drive.mount_points.join(" "),
        drive.display_name
    );
    println!("Disc:     {}", media_line(&drive));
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
    if !flags.yes && !confirm("Burn now?")? {
        bail!("cancelled");
    }
    println!("Burning – do not open the drive or interrupt the process.");
    let opts = BurnOptions {
        verify: flags.verify,
        speed: None,
    };
    // IMAPI2 reports from its own thread, hence the Mutex.
    let state = Arc::new(Mutex::new((Bar::new(), None::<BurnPhase>)));
    let s = Arc::clone(&state);
    let on_progress: ProgressFn = Arc::new(move |p: BurnProgress| {
        let Ok(mut guard) = s.lock() else { return };
        let (bar, phase) = &mut *guard;
        if *phase != Some(p.phase) {
            *phase = Some(p.phase);
            bar.restart();
            if p.phase != BurnPhase::Completed {
                println!("  · {}", p.phase.label());
            }
        }
        if let Some(f) = p.fraction.filter(|_| p.phase == BurnPhase::Writing) {
            let eta = match p.remaining_s {
                Some(r) => format!("{} left", progress::mmss(r.into())),
                None => bar.eta(f),
            };
            bar.draw(f, &eta);
        }
    });
    let result = default_burner().burn_image(&drive, image, &opts, on_progress);
    if let Ok(mut guard) = state.lock() {
        guard.0.finish();
    }
    result?;
    println!("Done – the disc can be removed.");
    Ok(())
}

fn erase(sel: &str, full: bool, yes: bool, dry: bool) -> Result<()> {
    let mode = if full { "full" } else { "quick" };
    if dry {
        println!("[erase] drive {sel} ({mode})");
        return Ok(());
    }
    let drive = find_drive(sel)?;
    println!(
        "Drive:    {} {}",
        drive.mount_points.join(" "),
        drive.display_name
    );
    println!("Disc:     {}", media_line(&drive));
    if !yes && !confirm(&format!("Erase disc ({mode})? All data will be lost."))? {
        bail!("cancelled");
    }
    default_burner().erase(&drive, full)?;
    println!("Erased.");
    Ok(())
}

fn confirm(question: &str) -> Result<bool> {
    print!("{question} Type 'yes' to confirm: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().eq_ignore_ascii_case("yes"))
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
                "MISSING"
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
        println!("\nPut missing tools into the `tools/` folder or on the PATH.");
    }
    Ok(())
}
