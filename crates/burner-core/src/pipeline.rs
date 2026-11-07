//! Turns a [`DiscJob`] into an ordered list of [`PlannedCommand`]s.
//!
//! Step 1 (analysis via ffprobe) is done by the caller; the planner receives
//! the total duration so it can compute bitrates without running anything.

use std::path::Path;

use crate::capacity;
use crate::command::PlannedCommand;
use crate::job::{DiscJob, DiscKind};
use crate::tools::{Tool, Toolbox};
use crate::{Error, Result};

pub struct Planner<'a> {
    pub tools: &'a Toolbox,
    pub dry_run: bool,
}

impl<'a> Planner<'a> {
    pub fn new(tools: &'a Toolbox, dry_run: bool) -> Self {
        Self { tools, dry_run }
    }

    /// Plan all steps up to (and including) the image file.
    /// Burning itself is handled by a [`crate::burn::Burner`].
    pub fn plan(&self, job: &DiscJob, total_seconds: f64) -> Result<Vec<PlannedCommand>> {
        if job.inputs.is_empty() {
            return Err(Error::NoInput);
        }
        match &job.kind {
            DiscKind::Data { label } => self.plan_data(job, label),
            DiscKind::DvdVideo {
                title,
                aspect,
                chapter_minutes,
            } => {
                let kbps = capacity::dvd_video_bitrate_kbps(total_seconds, job.media).ok_or(
                    Error::DoesNotFit {
                        needed_mb: (total_seconds * capacity::DVD_MIN_VIDEO_KBPS as f64
                            / 8.0
                            / 1000.0) as u64,
                        capacity_mb: job.media.capacity_bytes() / 1_000_000,
                    },
                )?;
                self.plan_dvd(job, title, aspect.as_ffmpeg(), *chapter_minutes, kbps)
            }
            DiscKind::BluRay { title } => self.plan_bluray(job, title),
        }
    }

    fn plan_data(&self, job: &DiscJob, label: &str) -> Result<Vec<PlannedCommand>> {
        // On Windows the image is built via IMAPI2FS inside the Burner backend,
        // but xorriso works everywhere it is installed, so we plan it here.
        let xorriso = self.tools.resolve(Tool::Xorriso, self.dry_run)?;
        let cmd = PlannedCommand::new("Build data image (ISO 9660 + Joliet + UDF)", xorriso)
            .args(["-as", "mkisofs", "-J", "-R", "-udf", "-V"])
            .arg(volume_label(label))
            .arg("-o")
            .arg(path_str(&job.image))
            .args(job.inputs.iter().map(|p| path_str(p)));
        Ok(vec![cmd])
    }

    fn plan_dvd(
        &self,
        job: &DiscJob,
        title: &str,
        aspect: &str,
        chapter_minutes: u32,
        video_kbps: u32,
    ) -> Result<Vec<PlannedCommand>> {
        let ffmpeg = self.tools.resolve(Tool::Ffmpeg, self.dry_run)?;
        let dvdauthor = self.tools.resolve(Tool::Dvdauthor, self.dry_run)?;
        let xorriso = self.tools.resolve(Tool::Xorriso, self.dry_run)?;

        let mut steps = Vec::new();
        let dvd_dir = job.work_dir.join("dvd");
        let mut mpgs = Vec::new();

        for (i, input) in job.inputs.iter().enumerate() {
            let out = job.work_dir.join(format!("title_{:02}.mpg", i + 1));
            steps.push(
                PlannedCommand::new(
                    format!("Transcode {} to DVD MPEG-2 (PAL)", file_name(input)),
                    ffmpeg.clone(),
                )
                .args(["-y", "-i"])
                .arg(path_str(input))
                .args(["-target", "pal-dvd", "-aspect", aspect])
                .arg("-b:v")
                .arg(format!("{video_kbps}k"))
                .arg("-maxrate")
                .arg(format!("{}k", capacity::DVD_MAX_VIDEO_KBPS))
                .args(["-c:a", "ac3", "-b:a"])
                .arg(format!("{}k", capacity::DVD_AUDIO_KBPS))
                .arg(path_str(&out)),
            );
            mpgs.push(out);
        }

        let chapters = chapter_list(chapter_minutes);
        for mpg in &mpgs {
            let mut c = PlannedCommand::new(
                format!("Add {} as DVD title", file_name(mpg)),
                dvdauthor.clone(),
            )
            .arg("-o")
            .arg(path_str(&dvd_dir))
            .arg("-t");
            if let Some(ch) = &chapters {
                c = c.arg("-c").arg(ch.clone());
            }
            steps.push(c.arg(path_str(mpg)));
        }
        steps.push(
            PlannedCommand::new("Write DVD table of contents (VIDEO_TS.IFO)", dvdauthor)
                .arg("-o")
                .arg(path_str(&dvd_dir))
                .arg("-T"),
        );
        steps.push(
            PlannedCommand::new("Build DVD-Video image (UDF 1.02 bridge)", xorriso)
                .args(["-as", "mkisofs", "-dvd-video", "-V"])
                .arg(volume_label(title))
                .arg("-o")
                .arg(path_str(&job.image))
                .arg(path_str(&dvd_dir)),
        );
        Ok(steps)
    }

    fn plan_bluray(&self, job: &DiscJob, title: &str) -> Result<Vec<PlannedCommand>> {
        let tsmuxer = self.tools.resolve(Tool::TsMuxer, self.dry_run)?;
        // TODO(roadmap 5): transcode non-compliant inputs with ffmpeg first and
        // write the .meta file to disk (see `bluray_meta`).
        let meta = job.work_dir.join("bluray.meta");
        Ok(vec![PlannedCommand::new(
            format!(
                "Mux Blu-ray '{title}' (BDMV + ISO) – meta file: {}",
                path_str(&meta)
            ),
            tsmuxer,
        )
        .arg(path_str(&meta))
        .arg(path_str(&job.image))])
    }
}

/// Content of a tsMuxeR meta file for a menu-less Blu-ray.
/// Track lines are simplified; real implementation must use ffprobe results.
pub fn bluray_meta(title: &str, inputs: &[impl AsRef<Path>]) -> String {
    let mut s = format!(
        "MUXOPT --no-pcr-on-video-pid --new-audio-pes --blu-ray --vbr --label=\"{}\"\n",
        volume_label(title)
    );
    for (i, input) in inputs.iter().enumerate() {
        let p = path_str(input.as_ref());
        let join = if i == 0 { "" } else { "+" };
        s.push_str(&format!("V_MPEG4/ISO/AVC, {join}\"{p}\", track=1\n"));
        s.push_str(&format!("A_AC3, {join}\"{p}\", track=2\n"));
    }
    s
}

/// dvdauthor chapter list like `0,5:00,10:00,...` up to 4 hours.
fn chapter_list(minutes: u32) -> Option<String> {
    if minutes == 0 {
        return None;
    }
    let mut parts = vec!["0".to_string()];
    let mut t = minutes;
    while t < 240 {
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
    use crate::job::{AspectRatio, MediaSize};
    use std::path::PathBuf;

    fn job(kind: DiscKind, inputs: &[&str]) -> DiscJob {
        DiscJob {
            kind,
            media: MediaSize::Dvd5,
            inputs: inputs.iter().map(PathBuf::from).collect(),
            work_dir: PathBuf::from("work"),
            image: PathBuf::from("out.iso"),
        }
    }

    #[test]
    fn label_is_sanitized() {
        assert_eq!(volume_label("Ferien 2025 – Tessin"), "FERIEN_2025___TESSIN");
        assert_eq!(volume_label(""), "DISC");
    }

    #[test]
    fn chapters_every_five_minutes() {
        let c = chapter_list(5).unwrap();
        assert!(c.starts_with("0,0:05:00,0:10:00"));
        assert!(chapter_list(0).is_none());
    }

    #[test]
    fn dvd_plan_has_expected_steps() {
        let tb = Toolbox::default();
        let p = Planner::new(&tb, true);
        let j = job(
            DiscKind::DvdVideo {
                title: "Ferien".into(),
                aspect: AspectRatio::SixteenNine,
                chapter_minutes: 5,
            },
            &["a.mp4", "b.mov"],
        );
        let steps = p.plan(&j, 3600.0).unwrap();
        // 2× ffmpeg, 2× dvdauthor title, 1× dvdauthor TOC, 1× xorriso
        assert_eq!(steps.len(), 6);
        assert!(steps[0].args.contains(&"pal-dvd".to_string()));
        assert!(steps[5].args.contains(&"-dvd-video".to_string()));
    }

    #[test]
    fn too_long_dvd_is_rejected() {
        let tb = Toolbox::default();
        let p = Planner::new(&tb, true);
        let j = job(
            DiscKind::DvdVideo {
                title: "x".into(),
                aspect: AspectRatio::FourThree,
                chapter_minutes: 0,
            },
            &["a.mp4"],
        );
        assert!(matches!(
            p.plan(&j, 10.0 * 3600.0),
            Err(Error::DoesNotFit { .. })
        ));
    }

    #[test]
    fn empty_input_is_rejected() {
        let tb = Toolbox::default();
        let p = Planner::new(&tb, true);
        let j = job(DiscKind::Data { label: "x".into() }, &[]);
        assert!(matches!(p.plan(&j, 0.0), Err(Error::NoInput)));
    }
}
