//! Blu-ray building blocks: picture format, ffmpeg/x264 settings and the
//! tsMuxeR meta file.
//!
//! All titles are normalised to one format (1920×1080, same frame rate) so
//! tsMuxeR can join them into a single playlist that a player starts
//! automatically. Standard Blu-ray has no 1080p25/30, so 25/30 fps material
//! is encoded progressively but flagged interlaced ("fake interlaced",
//! 1080i50 / 1080i59.94) – the usual way to put such video on a BD.

use std::path::Path;

use crate::capacity;
use crate::command::PlannedCommand;
use crate::probe::VideoInfo;

/// Picture format of the Blu-ray (all titles share it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BdFormat {
    /// 1080p 23.976 (cinema / 24 fps material).
    Film,
    /// 1080i 50 carrying 25p (PAL cameras, 25/50 fps).
    Pal,
    /// 1080i 59.94 carrying 29.97p (phones, 30/60 fps).
    Ntsc,
}

impl BdFormat {
    /// Output frame rate for ffmpeg's `fps` filter.
    pub fn fps(self) -> &'static str {
        match self {
            BdFormat::Film => "24000/1001",
            BdFormat::Pal => "25",
            BdFormat::Ntsc => "30000/1001",
        }
    }

    /// Keyframe interval (≤ 1 s, Blu-ray requirement).
    pub fn gop(self) -> u32 {
        match self {
            BdFormat::Film => 24,
            BdFormat::Pal => 25,
            BdFormat::Ntsc => 30,
        }
    }

    /// Progressive frames flagged as interlaced fields.
    pub fn fake_interlaced(self) -> bool {
        self != BdFormat::Film
    }

    /// German UI label.
    pub fn label(self) -> &'static str {
        match self {
            BdFormat::Film => "1080p 23,976",
            BdFormat::Pal => "1080i 50 (25p)",
            BdFormat::Ntsc => "1080i 59,94 (29,97p)",
        }
    }
}

/// Format family of a single video, by frame rate.
fn format_of(fps: f64) -> BdFormat {
    if fps < 24.5 {
        BdFormat::Film
    } else if fps < 27.0 || (45.0..55.0).contains(&fps) {
        BdFormat::Pal
    } else {
        BdFormat::Ntsc
    }
}

/// The format most of the content (by duration) already has, so the least
/// material needs frame rate conversion. Ties prefer PAL.
pub fn choose_bd_format(infos: &[VideoInfo]) -> BdFormat {
    let mut totals = [
        (BdFormat::Pal, 0.0),
        (BdFormat::Ntsc, 0.0),
        (BdFormat::Film, 0.0),
    ];
    for i in infos {
        let f = format_of(i.fps);
        if let Some(t) = totals.iter_mut().find(|(k, _)| *k == f) {
            t.1 += i.duration_s;
        }
    }
    totals
        .iter()
        .fold((BdFormat::Pal, -1.0), |best, &(k, d)| {
            if d > best.1 {
                (k, d)
            } else {
                best
            }
        })
        .0
}

/// Scale (respecting non-square pixels) into 1920×1080 with black bars,
/// convert the frame rate, 8-bit 4:2:0.
pub fn bluray_video_filter(format: BdFormat) -> String {
    format!(
        "scale=trunc(iw*sar/2)*2:ih,setsar=1,\
         scale=1920:1080:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos,\
         pad=1920:1080:(ow-iw)/2:(oh-ih)/2:black,setsar=1,fps={},format=yuv420p",
        format.fps()
    )
}

/// ffmpeg: one title → Blu-ray compliant H.264 + AC3 in Matroska.
pub fn ffmpeg_bluray_command(
    ffmpeg: &Path,
    video: &VideoInfo,
    out: &Path,
    format: BdFormat,
    video_kbps: u32,
) -> PlannedCommand {
    let name = video
        .path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut c = PlannedCommand::new(
        format!(
            "Transcode {name} to Blu-ray H.264 ({}, {video_kbps} kbit/s)",
            format.label()
        ),
        ffmpeg,
    )
    .args([
        "-y",
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-nostats",
    ])
    .args(["-progress", "pipe:1", "-i"])
    .arg(video.path.to_string_lossy())
    .with_progress(video.duration_s);
    if video.has_audio {
        c = c.args(["-map", "0:v:0", "-map", "0:a:0"]);
    } else {
        c = c
            .args([
                "-f",
                "lavfi",
                "-i",
                "anullsrc=channel_layout=stereo:sample_rate=48000",
            ])
            .args(["-map", "0:v:0", "-map", "1:a:0", "-shortest"]);
    }
    let mut x264 = format!(
        "bluray-compat=1:keyint={}:min-keyint=1:slices=4:open-gop=0:b-pyramid=strict:\
         nal-hrd=vbr:aud=1:colorprim=bt709:transfer=bt709:colormatrix=bt709",
        format.gop()
    );
    if format.fake_interlaced() {
        x264.push_str(":fake-interlaced=1:pic-struct=1");
    }
    c.arg("-vf")
        .arg(bluray_video_filter(format))
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-profile:v",
            "high",
            "-level:v",
            "4.1",
            "-b:v",
        ])
        .arg(format!("{video_kbps}k"))
        .arg("-maxrate")
        .arg(format!("{}k", capacity::BD_MAX_VIDEO_KBPS))
        .args(["-bufsize", "30000k", "-x264-params"])
        .arg(x264)
        .args(["-c:a", "ac3", "-ar", "48000", "-ac", "2", "-b:a"])
        .arg(format!("{}k", capacity::BD_AUDIO_KBPS))
        .args(["-f", "matroska"])
        .arg(out.to_string_lossy())
}

/// Chapter marks (seconds) for titles played back to back: every title
/// start, plus every `minutes` within a title (not in the last 10 s).
pub fn bluray_chapters(durations: &[f64], minutes: u32) -> Vec<f64> {
    let mut marks = Vec::new();
    let mut start = 0.0;
    for &d in durations {
        marks.push(start);
        if minutes > 0 {
            let step = f64::from(minutes) * 60.0;
            let mut t = step;
            while t < d - 10.0 {
                marks.push(start + t);
                t += step;
            }
        }
        start += d;
    }
    marks
}

fn timestamp(s: f64) -> String {
    let ms = (s * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

/// tsMuxeR meta file: all titles joined into one playlist, AVC + AC3,
/// written as Blu-ray ISO (UDF 2.50) with volume `label`.
pub fn bluray_meta(label: &str, titles: &[impl AsRef<Path>], chapters: &[f64]) -> String {
    let joined = titles
        .iter()
        .map(|t| format!("\"{}\"", t.as_ref().to_string_lossy()))
        .collect::<Vec<_>>()
        .join("+");
    let marks = chapters
        .iter()
        .map(|&c| timestamp(c))
        .collect::<Vec<_>>()
        .join(";");
    let mut s =
        String::from("MUXOPT --no-pcr-on-video-pid --new-audio-pes --blu-ray --vbr --vbv-len=500");
    if !marks.is_empty() {
        s.push_str(&format!(" --custom-chapters={marks}"));
    }
    s.push_str(&format!(" --label=\"{label}\"\n"));
    s.push_str(&format!(
        "V_MPEG4/ISO/AVC, {joined}, insertSEI, contSPS, track=1\n"
    ));
    s.push_str(&format!("A_AC3, {joined}, track=2\n"));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(fps: f64, dur: f64) -> VideoInfo {
        let mut v = VideoInfo::assumed(Path::new("a.mp4"), dur);
        v.fps = fps;
        v
    }

    #[test]
    fn format_follows_most_content() {
        assert_eq!(
            choose_bd_format(&[video(25.0, 600.0), video(29.97, 100.0)]),
            BdFormat::Pal
        );
        assert_eq!(
            choose_bd_format(&[video(25.0, 60.0), video(30.0, 100.0)]),
            BdFormat::Ntsc
        );
        assert_eq!(choose_bd_format(&[video(50.0, 60.0)]), BdFormat::Pal);
        assert_eq!(choose_bd_format(&[video(59.94, 60.0)]), BdFormat::Ntsc);
        assert_eq!(choose_bd_format(&[video(23.976, 60.0)]), BdFormat::Film);
        assert_eq!(choose_bd_format(&[]), BdFormat::Pal);
    }

    #[test]
    fn ffmpeg_args_are_bluray_compliant() {
        let c = ffmpeg_bluray_command(
            Path::new("ffmpeg"),
            &video(30.0, 60.0),
            Path::new("t1.mkv"),
            BdFormat::Ntsc,
            15_000,
        );
        let a = c.args.join(" ");
        assert!(a.contains("-c:v libx264"), "{a}");
        assert!(a.contains("-level:v 4.1"));
        assert!(a.contains("-b:v 15000k -maxrate 30000k"));
        assert!(a.contains("bluray-compat=1:keyint=30"));
        assert!(a.contains(":fake-interlaced=1:pic-struct=1"));
        assert!(a.contains("fps=30000/1001"));
        assert!(a.contains("-c:a ac3"));
        assert!(a.ends_with("-f matroska t1.mkv"));
        assert_eq!(c.progress_duration_s, Some(60.0));

        let film = ffmpeg_bluray_command(
            Path::new("ffmpeg"),
            &video(24.0, 60.0),
            Path::new("t.mkv"),
            BdFormat::Film,
            9_000,
        );
        assert!(!film.args.join(" ").contains("fake-interlaced"));
    }

    #[test]
    fn chapters_mark_titles_and_intervals() {
        assert_eq!(
            bluray_chapters(&[700.0, 200.0], 5),
            vec![0.0, 300.0, 600.0, 700.0]
        );
        assert_eq!(bluray_chapters(&[700.0, 200.0], 0), vec![0.0, 700.0]);
        assert_eq!(timestamp(3725.5), "01:02:05.500");
    }

    #[test]
    fn meta_joins_titles_into_one_playlist() {
        let m = bluray_meta("FERIEN", &["C:\\w\\t1.mkv", "C:\\w\\t2.mkv"], &[0.0, 61.0]);
        let lines: Vec<&str> = m.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("MUXOPT "));
        assert!(lines[0].contains("--blu-ray"));
        assert!(lines[0].contains("--custom-chapters=00:00:00.000;00:01:01.000"));
        assert!(lines[0].ends_with("--label=\"FERIEN\""));
        assert_eq!(
            lines[1],
            "V_MPEG4/ISO/AVC, \"C:\\w\\t1.mkv\"+\"C:\\w\\t2.mkv\", insertSEI, contSPS, track=1"
        );
        assert_eq!(
            lines[2],
            "A_AC3, \"C:\\w\\t1.mkv\"+\"C:\\w\\t2.mkv\", track=2"
        );
    }
}
