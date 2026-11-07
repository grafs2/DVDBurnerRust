//! Turns a [`DiscJob`] into a [`Plan`] and executes it.
//!
//! Analysis (ffprobe, see [`crate::probe`]) is done by the caller; the planner
//! receives the [`VideoInfo`]s so it never has to run anything itself.

use std::path::{Path, PathBuf};

use crate::command::PlannedCommand;
use crate::image::{ImageKind, ImageSpec};
use crate::job::{AspectRatio, DiscJob, DiscKind, DvdMenu};
use crate::probe::VideoInfo;
use crate::runner::Runner;
use crate::tools::{Tool, Toolbox};
use crate::{bluray, capacity, menu, menu_theme};
use crate::{Error, Result};

/// A file the pipeline writes before running commands (e.g. dvdauthor XML).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub path: PathBuf,
    pub contents: String,
}

/// Everything needed to produce the image.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// Output directories removed before running (stale results).
    pub clean_dirs: Vec<PathBuf>,
    pub files: Vec<PlannedFile>,
    pub commands: Vec<PlannedCommand>,
    /// Image built in-process after the commands (Windows: IMAPI2FS).
    pub image: Option<ImageSpec>,
    /// Intermediate files/directories that can be deleted after success.
    pub temp: Vec<PathBuf>,
    /// Chosen DVD video bitrate, if applicable.
    pub video_kbps: Option<u32>,
}

impl Plan {
    pub fn step_count(&self) -> usize {
        self.commands.len() + usize::from(self.image.is_some())
    }
}

/// Progress notifications from [`execute`].
#[derive(Debug)]
pub enum Event<'a> {
    Step {
        index: usize,
        total: usize,
        description: &'a str,
        command: Option<&'a PlannedCommand>,
    },
    /// Progress of the current command step (0.0 – 1.0).
    StepProgress {
        fraction: f64,
    },
    ImageProgress {
        done: u64,
        total: u64,
    },
}

pub struct Planner<'a> {
    pub tools: &'a Toolbox,
    pub dry_run: bool,
    /// Build images in-process (IMAPI2FS) instead of via xorriso.
    pub in_process_image: bool,
}

impl<'a> Planner<'a> {
    pub fn new(tools: &'a Toolbox, dry_run: bool) -> Self {
        Self {
            tools,
            dry_run,
            in_process_image: cfg!(windows),
        }
    }

    /// Plan all steps up to (and including) the image file.
    /// Burning itself is handled by a [`crate::burn::Burner`].
    pub fn plan(&self, job: &DiscJob, videos: &[VideoInfo]) -> Result<Plan> {
        if job.inputs.is_empty() {
            return Err(Error::NoInput);
        }
        match &job.kind {
            DiscKind::Data { label } => self.plan_data(job, label),
            DiscKind::DvdVideo {
                title,
                aspect,
                chapter_minutes,
                menu,
            } => self.plan_dvd(job, videos, title, *aspect, *chapter_minutes, menu.as_ref()),
            DiscKind::BluRay {
                title,
                chapter_minutes,
            } => self.plan_bluray(job, videos, title, *chapter_minutes),
        }
    }

    fn plan_data(&self, job: &DiscJob, label: &str) -> Result<Plan> {
        let mut plan = Plan::default();
        if self.in_process_image {
            plan.image = Some(ImageSpec {
                kind: ImageKind::Data,
                label: label.into(),
                inputs: job.inputs.clone(),
                media: job.media,
                out: job.image.clone(),
            });
        } else {
            let xorriso = self.tools.resolve(Tool::Xorriso, self.dry_run)?;
            plan.commands.push(
                PlannedCommand::new("Build data image (ISO 9660 + Joliet + UDF)", xorriso)
                    .args(["-as", "mkisofs", "-J", "-R", "-udf", "-V"])
                    .arg(volume_label(label))
                    .arg("-o")
                    .arg(path_str(&job.image))
                    .args(job.inputs.iter().map(|p| path_str(p))),
            );
        }
        Ok(plan)
    }

    fn plan_dvd(
        &self,
        job: &DiscJob,
        videos: &[VideoInfo],
        title: &str,
        aspect: AspectRatio,
        chapter_minutes: u32,
        menu: Option<&DvdMenu>,
    ) -> Result<Plan> {
        if videos.len() != job.inputs.len() {
            return Err(Error::ProbeFailed(format!(
                "expected analysis for {} inputs, got {}",
                job.inputs.len(),
                videos.len()
            )));
        }
        let total_seconds: f64 = videos.iter().map(|v| v.duration_s).sum();
        let kbps = capacity::dvd_video_bitrate_kbps(total_seconds, job.media).ok_or(
            Error::DoesNotFit {
                needed_mb: capacity::dvd_min_size_bytes(total_seconds) / 1_000_000,
                capacity_mb: job.media.capacity_bytes() / 1_000_000,
            },
        )?;

        let ffmpeg = self.tools.resolve(Tool::Ffmpeg, self.dry_run)?;
        let dvdauthor = self.tools.resolve(Tool::Dvdauthor, self.dry_run)?;

        let dvd_dir = job.work_dir.join("dvd");
        let xml_path = job.work_dir.join("dvdauthor.xml");
        let mut plan = Plan {
            clean_dirs: vec![dvd_dir.clone()],
            video_kbps: Some(kbps),
            ..Plan::default()
        };

        let mut titles = Vec::new();
        for (i, video) in videos.iter().enumerate() {
            let out = job.work_dir.join(format!("title_{:02}.mpg", i + 1));
            plan.commands
                .push(ffmpeg_dvd_command(&ffmpeg, video, &out, aspect, kbps));
            titles.push(DvdTitle {
                mpg: out.clone(),
                chapters: chapter_list(chapter_minutes, video.duration_s),
            });
            plan.temp.push(out);
        }

        let menus = match menu {
            Some(m) => Some(self.plan_menu(&mut plan, job, videos, title, m, &ffmpeg)?),
            None => None,
        };
        plan.files.insert(
            0,
            PlannedFile {
                path: xml_path.clone(),
                contents: dvdauthor_xml(&dvd_dir, &titles, aspect, menus.as_ref()),
            },
        );
        let what = if menus.is_some() { "menu" } else { "autoplay" };
        plan.commands.push(
            PlannedCommand::new(format!("Author DVD-Video (VIDEO_TS, {what})"), dvdauthor)
                // Without menus dvdauthor cannot infer the VMGM video format.
                .env("VIDEO_FORMAT", "PAL")
                .arg("-x")
                .arg(path_str(&xml_path)),
        );
        plan.temp.push(xml_path);
        plan.temp.push(dvd_dir.clone());

        if self.in_process_image {
            plan.image = Some(ImageSpec {
                kind: ImageKind::DvdVideo,
                label: title.into(),
                inputs: vec![dvd_dir],
                media: job.media,
                out: job.image.clone(),
            });
        } else {
            let xorriso = self.tools.resolve(Tool::Xorriso, self.dry_run)?;
            plan.commands.push(
                PlannedCommand::new("Build DVD-Video image (UDF 1.02 bridge)", xorriso)
                    .args(["-as", "mkisofs", "-dvd-video", "-V"])
                    .arg(volume_label(title))
                    .arg("-o")
                    .arg(path_str(&job.image))
                    .arg(path_str(&dvd_dir)),
            );
        }
        Ok(plan)
    }

    /// Menu pages: text files + filtergraph, render, button PNGs, spumux.
    fn plan_menu(
        &self,
        plan: &mut Plan,
        job: &DiscJob,
        videos: &[VideoInfo],
        title: &str,
        spec: &DvdMenu,
        ffmpeg: &Path,
    ) -> Result<MenuAuthoring> {
        let spumux = self.tools.resolve(Tool::Spumux, self.dry_run)?;
        let fonts = match menu::find_fonts(self.tools.local_dir.as_deref()) {
            Some(f) => f,
            None if self.dry_run => menu::FontSet::dummy(),
            None => return Err(Error::ToolMissing("Schriftart (TTF) für das DVD-Menü")),
        };
        let theme = menu_theme::theme(&spec.theme);
        let dir = job.work_dir.join("menu");
        plan.clean_dirs.push(dir.clone());
        plan.temp.push(dir.clone());

        let names: Vec<String> = videos
            .iter()
            .enumerate()
            .map(|(i, v)| match spec.names.get(i).map(|s| s.trim()) {
                Some(n) if !n.is_empty() => n.to_string(),
                // "ferien_tag_1" reads better as "ferien tag 1".
                _ => v
                    .path
                    .file_stem()
                    .map(|s| s.to_string_lossy().replace('_', " "))
                    .unwrap_or_default(),
            })
            .collect();
        let durations: Vec<f64> = videos.iter().map(|v| v.duration_s).collect();
        let pages = menu::layout(&names, &durations, theme);
        let mut mpgs = Vec::new();
        for page in &pages {
            let n = page.index + 1;
            let texts = menu::page_texts(page, title, &dir, theme);
            for t in &texts {
                plan.files.push(PlannedFile {
                    path: t.file.clone(),
                    contents: t.contents.clone(),
                });
            }
            let graph = dir.join(format!("p{n}_graph.txt"));
            plan.files.push(PlannedFile {
                path: graph.clone(),
                contents: menu::page_graph(
                    page,
                    &texts,
                    theme,
                    &fonts,
                    spec.background.is_some(),
                    menu::GraphTarget::Disc,
                ),
            });
            let still = dir.join(format!("menu_{n}_bg.mpg"));
            plan.commands.push(menu::render_page_command(
                ffmpeg,
                page,
                spec.background.as_deref(),
                &graph,
                &still,
            ));
            let hl = dir.join(format!("p{n}_highlight.png"));
            let sel = dir.join(format!("p{n}_select.png"));
            plan.commands
                .push(menu::highlight_command(ffmpeg, page, theme, &hl, &sel));
            let xml = dir.join(format!("p{n}_spumux.xml"));
            plan.files.push(PlannedFile {
                path: xml.clone(),
                contents: menu::spumux_xml(page, &hl, &sel),
            });
            let out = dir.join(format!("menu_{n}.mpg"));
            plan.commands
                .push(menu::spumux_command(&spumux, page, &xml, &still, &out));
            mpgs.push(out);
        }
        Ok(MenuAuthoring { pages, mpgs })
    }

    fn plan_bluray(
        &self,
        job: &DiscJob,
        videos: &[VideoInfo],
        title: &str,
        chapter_minutes: u32,
    ) -> Result<Plan> {
        if videos.len() != job.inputs.len() {
            return Err(Error::ProbeFailed(format!(
                "expected analysis for {} inputs, got {}",
                job.inputs.len(),
                videos.len()
            )));
        }
        let total_seconds: f64 = videos.iter().map(|v| v.duration_s).sum();
        let kbps = capacity::bluray_video_bitrate_kbps(total_seconds, job.media).ok_or(
            Error::DoesNotFit {
                needed_mb: (total_seconds
                    * f64::from(capacity::BD_MIN_VIDEO_KBPS + capacity::BD_AUDIO_KBPS)
                    / 8.0
                    / 1000.0) as u64,
                capacity_mb: job.media.capacity_bytes() / 1_000_000,
            },
        )?;
        let ffmpeg = self.tools.resolve(Tool::Ffmpeg, self.dry_run)?;
        let tsmuxer = self.tools.resolve(Tool::TsMuxer, self.dry_run)?;
        let format = bluray::choose_bd_format(videos);

        let mut plan = Plan {
            video_kbps: Some(kbps),
            ..Plan::default()
        };
        let mut titles = Vec::new();
        for (i, video) in videos.iter().enumerate() {
            let out = job.work_dir.join(format!("title_{:02}.mkv", i + 1));
            plan.commands.push(bluray::ffmpeg_bluray_command(
                &ffmpeg, video, &out, format, kbps,
            ));
            plan.temp.push(out.clone());
            titles.push(out);
        }
        let durations: Vec<f64> = videos.iter().map(|v| v.duration_s).collect();
        let meta = job.work_dir.join("bluray.meta");
        plan.files.push(PlannedFile {
            path: meta.clone(),
            contents: bluray::bluray_meta(
                &volume_label(title),
                &titles,
                &bluray::bluray_chapters(&durations, chapter_minutes),
            ),
        });
        plan.temp.push(meta.clone());
        plan.commands.push(
            PlannedCommand::new("Mux Blu-ray (BDMV, UDF 2.50 ISO)", tsmuxer)
                .arg(path_str(&meta))
                .arg(path_str(&job.image))
                .with_percent_progress(),
        );
        Ok(plan)
    }
}

/// Run a plan: clean output dirs, write files, run commands, build the image.
pub fn execute(plan: &Plan, runner: &Runner, on_event: &mut dyn FnMut(Event<'_>)) -> Result<()> {
    if !runner.dry_run {
        for d in &plan.clean_dirs {
            if d.exists() {
                std::fs::remove_dir_all(d)?;
            }
        }
        for f in &plan.files {
            if let Some(parent) = f.path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&f.path, &f.contents)?;
        }
    }
    let total = plan.step_count();
    for (i, cmd) in plan.commands.iter().enumerate() {
        runner.check_cancel()?;
        on_event(Event::Step {
            index: i + 1,
            total,
            description: &cmd.description,
            command: Some(cmd),
        });
        runner.run(cmd, &mut |fraction| {
            on_event(Event::StepProgress { fraction })
        })?;
    }
    if let Some(spec) = &plan.image {
        runner.check_cancel()?;
        let description = match spec.kind {
            ImageKind::Data => "Build data image (ISO 9660 + Joliet + UDF, IMAPI2FS)",
            ImageKind::DvdVideo => "Build DVD-Video image (ISO 9660 + UDF 1.02, IMAPI2FS)",
        };
        on_event(Event::Step {
            index: total,
            total,
            description,
            command: None,
        });
        if !runner.dry_run {
            crate::image::build_image(spec, &mut |done, total| {
                on_event(Event::ImageProgress { done, total })
            })?;
        }
    }
    Ok(())
}

/// Remove a plan's intermediate files after success.
pub fn remove_temp(plan: &Plan) {
    for p in &plan.temp {
        let _ = if p.is_dir() {
            std::fs::remove_dir_all(p)
        } else {
            std::fs::remove_file(p)
        };
    }
}

fn ffmpeg_dvd_command(
    ffmpeg: &Path,
    video: &VideoInfo,
    out: &Path,
    aspect: AspectRatio,
    video_kbps: u32,
) -> PlannedCommand {
    let mut c = PlannedCommand::new(
        format!(
            "Transcode {} to DVD MPEG-2 (PAL {}, {} kbit/s)",
            file_name(&video.path),
            aspect.as_ffmpeg(),
            video_kbps
        ),
        ffmpeg,
    )
    // Quiet output; machine-readable progress on stdout.
    .args([
        "-y",
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-nostats",
    ])
    .args(["-progress", "pipe:1", "-i"])
    .arg(path_str(&video.path))
    .with_progress(video.duration_s);
    if video.has_audio {
        c = c.args(["-map", "0:v:0", "-map", "0:a:0"]);
    } else {
        // DVD players expect an audio track: add silence.
        c = c
            .args([
                "-f",
                "lavfi",
                "-i",
                "anullsrc=channel_layout=stereo:sample_rate=48000",
            ])
            .args(["-map", "0:v:0", "-map", "1:a:0", "-shortest"]);
    }
    c.arg("-vf")
        .arg(dvd_video_filter(video.dar, aspect))
        .args(["-target", "pal-dvd", "-aspect", aspect.as_ffmpeg()])
        .arg("-b:v")
        .arg(format!("{video_kbps}k"))
        .arg("-maxrate")
        .arg(format!("{}k", capacity::DVD_MAX_VIDEO_KBPS))
        .args(["-c:a", "ac3", "-ar", "48000", "-ac", "2", "-b:a"])
        .arg(format!("{}k", capacity::DVD_AUDIO_KBPS))
        .arg(path_str(out))
}

/// ffmpeg filter that fits a source with display aspect `dar` into a
/// 720×576 PAL frame with display aspect `target`, adding black bars
/// (letterbox / pillarbox) instead of distorting the picture.
pub fn dvd_video_filter(dar: f64, target: AspectRatio) -> String {
    const W: f64 = 720.0;
    const H: f64 = 576.0;
    let t = target.value();
    let sar = target.pal_sar();
    if dar <= 0.0 || ((dar - t) / t).abs() < 0.03 {
        return format!("scale=720:576,setsar={sar}");
    }
    let (w, h) = if dar > t {
        (W, even(H * t / dar))
    } else {
        (even(W * dar / t), H)
    };
    format!("scale={w}:{h},pad=720:576:(ow-iw)/2:(oh-ih)/2:black,setsar={sar}")
}

fn even(x: f64) -> f64 {
    ((x / 2.0).round() * 2.0).max(2.0)
}

struct DvdTitle {
    mpg: PathBuf,
    chapters: Option<String>,
}

/// Menu pages and their finished (spumuxed) MPEGs.
struct MenuAuthoring {
    pages: Vec<menu::MenuPage>,
    mpgs: Vec<PathBuf>,
}

/// dvdauthor project. Without menu the disc starts title 1 automatically
/// and plays all titles one after another; with menu it starts on menu
/// page 1 and returns there after each title.
fn dvdauthor_xml(
    dest: &Path,
    titles: &[DvdTitle],
    aspect: AspectRatio,
    menus: Option<&MenuAuthoring>,
) -> String {
    let widescreen = match aspect {
        AspectRatio::SixteenNine => " widescreen=\"nopanscan\"",
        AspectRatio::FourThree => "",
    };
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    s += &format!("<dvdauthor dest=\"{}\">\n", xml_escape(&path_str(dest)));
    match menus {
        None => s += "  <vmgm>\n    <fpc>jump title 1;</fpc>\n  </vmgm>\n",
        Some(m) => {
            s += "  <vmgm>\n    <fpc>g0 = 0; g1 = 0; jump vmgm menu 1;</fpc>\n    <menus>\n";
            s += "      <video format=\"pal\" aspect=\"4:3\"/>\n      <audio format=\"ac3\"/>\n";
            for (page, mpg) in m.pages.iter().zip(&m.mpgs) {
                let entry = if page.index == 0 {
                    " entry=\"title\""
                } else {
                    ""
                };
                s += &format!("      <pgc{entry}>\n");
                s += "        <pre>if (g1 gt 0) { button = g1; g1 = 0; }</pre>\n";
                s += &format!(
                    "        <vob file=\"{}\" pause=\"inf\"/>\n",
                    xml_escape(&path_str(mpg))
                );
                for (i, cmd) in menu::button_commands(page).iter().enumerate() {
                    s += &format!("        <button name=\"b{}\">{cmd}</button>\n", i + 1);
                }
                s += "      </pgc>\n";
            }
            s += "    </menus>\n  </vmgm>\n";
        }
    }
    s += "  <titleset>\n";
    if menus.is_some() {
        // The remote's "menu" key in a title goes to the titleset root menu.
        s += "    <menus>\n      <video format=\"pal\" aspect=\"4:3\"/>\n";
        s += "      <pgc entry=\"root\">\n        <pre>jump vmgm menu 1;</pre>\n      </pgc>\n";
        s += "    </menus>\n";
    }
    s += "    <titles>\n";
    s += &format!(
        "      <video format=\"pal\" aspect=\"{}\"{widescreen}/>\n",
        aspect.as_ffmpeg()
    );
    s += "      <audio format=\"ac3\"/>\n";
    for (i, t) in titles.iter().enumerate() {
        let chapters = t
            .chapters
            .as_ref()
            .map(|c| format!(" chapters=\"{c}\""))
            .unwrap_or_default();
        let post = match menus {
            Some(m) => menu::title_post(&m.pages, i, titles.len()),
            None if i + 1 < titles.len() => format!("jump title {};", i + 2),
            None => "exit;".to_string(),
        };
        s += "      <pgc>\n";
        s += &format!(
            "        <vob file=\"{}\"{chapters}/>\n",
            xml_escape(&path_str(&t.mpg))
        );
        s += &format!("        <post>{post}</post>\n");
        s += "      </pgc>\n";
    }
    s += "    </titles>\n  </titleset>\n</dvdauthor>\n";
    s
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// dvdauthor chapter list like `0,0:05:00,0:10:00` for a title of the given
/// length. No chapter is placed in the last 10 seconds.
fn chapter_list(minutes: u32, duration_s: f64) -> Option<String> {
    if minutes == 0 {
        return None;
    }
    let mut parts = vec!["0".to_string()];
    let mut t = minutes;
    while f64::from(t * 60) < duration_s - 10.0 {
        parts.push(format!("{}:{:02}:00", t / 60, t % 60));
        t += minutes;
    }
    Some(parts.join(","))
}

/// ISO volume labels: max 32 chars, uppercase A-Z0-9_.
pub fn volume_label(s: &str) -> String {
    let l: String = s
        .chars()
        .map(|c| {
            let c = c.to_ascii_uppercase();
            if c.is_ascii_alphanumeric() {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    if l.is_empty() {
        "DISC".into()
    } else {
        l
    }
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| path_str(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::MediaSize;

    fn job(kind: DiscKind, inputs: &[&str]) -> DiscJob {
        DiscJob {
            kind,
            media: MediaSize::Dvd5,
            inputs: inputs.iter().map(PathBuf::from).collect(),
            work_dir: PathBuf::from("work"),
            image: PathBuf::from("out.iso"),
        }
    }

    fn dvd(chapter_minutes: u32) -> DiscKind {
        DiscKind::DvdVideo {
            title: "Ferien".into(),
            aspect: AspectRatio::SixteenNine,
            chapter_minutes,
            menu: None,
        }
    }

    fn videos(inputs: &[&str], seconds: f64) -> Vec<VideoInfo> {
        inputs
            .iter()
            .map(|p| VideoInfo::assumed(Path::new(p), seconds))
            .collect()
    }

    fn planner(tb: &Toolbox, in_process: bool) -> Planner<'_> {
        Planner {
            tools: tb,
            dry_run: true,
            in_process_image: in_process,
        }
    }

    #[test]
    fn label_is_sanitized() {
        assert_eq!(volume_label("Ferien 2025 – Tessin"), "FERIEN_2025___TESSIN");
        assert_eq!(volume_label(""), "DISC");
    }

    #[test]
    fn chapters_stop_before_end_of_title() {
        assert_eq!(
            chapter_list(5, 16.0 * 60.0).unwrap(),
            "0,0:05:00,0:10:00,0:15:00"
        );
        // 10:05 long → no chapter at 10:00 (too close to the end)
        assert_eq!(chapter_list(5, 605.0).unwrap(), "0,0:05:00");
        assert_eq!(
            chapter_list(30, 2.0 * 3600.0).unwrap().matches(',').count(),
            3
        );
        assert!(chapter_list(0, 600.0).is_none());
    }

    #[test]
    fn filter_keeps_aspect_with_bars() {
        let w = AspectRatio::SixteenNine;
        assert_eq!(
            dvd_video_filter(16.0 / 9.0, w),
            "scale=720:576,setsar=64/45"
        );
        // Cinemascope 2.39:1 → letterbox inside 16:9
        assert_eq!(
            dvd_video_filter(2.39, w),
            "scale=720:428,pad=720:576:(ow-iw)/2:(oh-ih)/2:black,setsar=64/45"
        );
        // Portrait phone video 9:16 → pillarbox
        assert_eq!(
            dvd_video_filter(9.0 / 16.0, w),
            "scale=228:576,pad=720:576:(ow-iw)/2:(oh-ih)/2:black,setsar=64/45"
        );
        // 16:9 source on a 4:3 disc → letterbox
        assert_eq!(
            dvd_video_filter(16.0 / 9.0, AspectRatio::FourThree),
            "scale=720:432,pad=720:576:(ow-iw)/2:(oh-ih)/2:black,setsar=16/15"
        );
    }

    #[test]
    fn dvd_plan_windows_builds_image_in_process() {
        let tb = Toolbox::default();
        let inputs = ["a.mp4", "b.mov"];
        let plan = planner(&tb, true)
            .plan(&job(dvd(5), &inputs), &videos(&inputs, 1800.0))
            .unwrap();
        // 2× ffmpeg, 1× dvdauthor, image in-process
        assert_eq!(plan.commands.len(), 3);
        assert_eq!(plan.step_count(), 4);
        assert!(plan.commands[0].args.contains(&"pal-dvd".to_string()));
        assert_eq!(plan.commands[2].args[0], "-x");
        let img = plan.image.as_ref().unwrap();
        assert_eq!(img.kind, ImageKind::DvdVideo);
        assert_eq!(img.inputs, vec![PathBuf::from("work").join("dvd")]);
        assert_eq!(plan.clean_dirs, vec![PathBuf::from("work").join("dvd")]);
        // 1 h on DVD-5 → maximum quality
        assert_eq!(plan.video_kbps, Some(capacity::DVD_MAX_AVG_VIDEO_KBPS));
    }

    #[test]
    fn dvd_plan_elsewhere_uses_xorriso() {
        let tb = Toolbox::default();
        let plan = planner(&tb, false)
            .plan(&job(dvd(5), &["a.mp4"]), &videos(&["a.mp4"], 600.0))
            .unwrap();
        assert!(plan.image.is_none());
        assert!(plan
            .commands
            .last()
            .unwrap()
            .args
            .contains(&"-dvd-video".to_string()));
    }

    #[test]
    fn dvdauthor_xml_autoplays_and_chains_titles() {
        let tb = Toolbox::default();
        let inputs = ["a.mp4", "b & c.mp4"];
        let plan = planner(&tb, true)
            .plan(&job(dvd(5), &inputs), &videos(&inputs, 700.0))
            .unwrap();
        let xml = &plan.files[0].contents;
        let author = &plan.commands[2];
        assert!(author
            .env
            .contains(&("VIDEO_FORMAT".to_string(), "PAL".to_string())));
        assert!(xml.contains("<fpc>jump title 1;</fpc>"));
        assert!(xml.contains("<post>jump title 2;</post>"));
        assert!(xml.contains("<post>exit;</post>"));
        assert!(xml.contains("aspect=\"16:9\" widescreen=\"nopanscan\""));
        assert!(xml.contains("chapters=\"0,0:05:00,0:10:00\""));
        assert!(xml.contains("title_02.mpg"));
        assert_eq!(xml.matches("<pgc>").count(), 2);
    }

    #[test]
    fn dvd_menu_plan_renders_pages_and_links_titles() {
        let tb = Toolbox::default();
        let inputs: Vec<String> = (1..=10).map(|i| format!("clip{i}.mp4")).collect();
        let inputs: Vec<&str> = inputs.iter().map(String::as_str).collect();
        let kind = DiscKind::DvdVideo {
            title: "Ferien".into(),
            aspect: AspectRatio::SixteenNine,
            chapter_minutes: 0,
            menu: Some(DvdMenu {
                background: None,
                names: vec!["Ankunft".into()],
                theme: "classic".into(),
            }),
        };
        let plan = planner(&tb, true)
            .plan(&job(kind, &inputs), &videos(&inputs, 60.0))
            .unwrap();
        // 10 titles + 2 pages x (render, highlight, spumux) + dvdauthor
        assert_eq!(plan.commands.len(), 10 + 6 + 1);
        let spumux = &plan.commands[12];
        assert!(spumux
            .stdin_file
            .as_ref()
            .unwrap()
            .ends_with("menu_1_bg.mpg"));
        assert!(spumux.stdout_file.as_ref().unwrap().ends_with("menu_1.mpg"));
        assert!(plan.commands[16].description.contains("menu"));
        let menu_dir = PathBuf::from("work").join("menu");
        assert!(plan.clean_dirs.contains(&menu_dir));
        assert!(plan.temp.contains(&menu_dir));
        assert!(plan.files.iter().any(|f| f.contents == "1  Ankunft"));
        assert!(plan.files.iter().any(|f| f.contents == "2  clip2"));

        let xml = &plan.files[0].contents;
        assert!(xml.contains("<fpc>g0 = 0; g1 = 0; jump vmgm menu 1;</fpc>"));
        assert!(xml.contains("<pgc entry=\"title\">"));
        assert!(xml.contains("menu_2.mpg\" pause=\"inf\""));
        assert!(xml.contains("<button name=\"b1\">g0 = 1; jump title 1;</button>"));
        assert!(xml.contains("<pre>jump vmgm menu 1;</pre>"));
        assert!(
            xml.contains("<post>if (g0 == 1) jump title 2; g1 = 2048; call vmgm menu 1;</post>")
        );
        assert_eq!(xml.matches("<pgc>").count(), 10 + 1);
    }

    #[test]
    fn silent_video_gets_audio_track() {
        let tb = Toolbox::default();
        let mut v = videos(&["a.mp4"], 60.0);
        v[0].has_audio = false;
        let plan = planner(&tb, true)
            .plan(&job(dvd(0), &["a.mp4"]), &v)
            .unwrap();
        let args = &plan.commands[0].args;
        assert!(args.iter().any(|a| a.starts_with("anullsrc")));
        assert!(args.contains(&"-shortest".to_string()));
        assert!(!plan.files[0].contents.contains("chapters="));
    }

    #[test]
    fn too_long_dvd_is_rejected() {
        let tb = Toolbox::default();
        let r =
            planner(&tb, true).plan(&job(dvd(0), &["a.mp4"]), &videos(&["a.mp4"], 10.0 * 3600.0));
        assert!(matches!(r, Err(Error::DoesNotFit { .. })));
    }

    #[test]
    fn data_plan_per_platform() {
        let tb = Toolbox::default();
        let j = job(DiscKind::Data { label: "x".into() }, &["C:\\Bilder"]);
        let p = planner(&tb, true).plan(&j, &[]).unwrap();
        assert!(p.commands.is_empty());
        assert_eq!(p.image.unwrap().kind, ImageKind::Data);
        let p = planner(&tb, false).plan(&j, &[]).unwrap();
        assert!(p.commands[0].args.contains(&"-udf".to_string()));
    }

    #[test]
    fn empty_input_is_rejected() {
        let tb = Toolbox::default();
        let j = job(DiscKind::Data { label: "x".into() }, &[]);
        assert!(matches!(
            planner(&tb, true).plan(&j, &[]),
            Err(Error::NoInput)
        ));
    }
}
