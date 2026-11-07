//! Input analysis via `ffprobe -print_format json`.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::command::PlannedCommand;
use crate::job::AspectRatio;
use crate::runner::Runner;
use crate::tools::{Tool, Toolbox};
use crate::{Error, Result};

/// What we need to know about an input video.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoInfo {
    pub path: PathBuf,
    pub duration_s: f64,
    /// Displayed size (after applying rotation metadata).
    pub width: u32,
    pub height: u32,
    /// Display aspect ratio (width / height as shown on screen).
    pub dar: f64,
    pub fps: f64,
    pub video_codec: String,
    pub has_audio: bool,
    /// Recording date from the container metadata, if present.
    pub recorded: Option<SystemTime>,
}

impl VideoInfo {
    /// Recording date, falling back to the file's modification time.
    pub fn date_key(&self) -> Option<SystemTime> {
        self.recorded
            .or_else(|| crate::inputs::modified(&self.path))
    }

    /// Placeholder used for dry runs when files or ffprobe are not available.
    pub fn assumed(path: &Path, duration_s: f64) -> Self {
        Self {
            path: path.to_path_buf(),
            duration_s,
            width: 1920,
            height: 1080,
            dar: 16.0 / 9.0,
            fps: 25.0,
            video_codec: "?".into(),
            has_audio: true,
            recorded: None,
        }
    }
}

/// The ffprobe invocation for one input.
pub fn probe_command(ffprobe: &Path, input: &Path) -> PlannedCommand {
    PlannedCommand::new(format!("Analyse {}", input.display()), ffprobe)
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(input.to_string_lossy())
}

/// ffmpeg invocation that writes one JPEG frame (at `at_s` seconds, fitted
/// into `max_w`×`max_h`, rotation applied) to stdout.
pub fn thumbnail_command(
    ffmpeg: &Path,
    input: &Path,
    at_s: f64,
    max_w: u32,
    max_h: u32,
) -> PlannedCommand {
    PlannedCommand::new(format!("Vorschaubild {}", input.display()), ffmpeg)
        .args(["-loglevel", "error", "-ss"])
        .arg(format!("{:.2}", at_s.max(0.0)))
        .arg("-i")
        .arg(input.to_string_lossy())
        .args(["-frames:v", "1", "-an", "-vf"])
        .arg(format!(
            "scale={max_w}:{max_h}:force_original_aspect_ratio=decrease"
        ))
        .args(["-f", "image2pipe", "-c:v", "mjpeg", "-q:v", "5", "pipe:1"])
}

/// A JPEG preview frame of `info` taken at 10 % of its duration.
pub fn thumbnail(tools: &Toolbox, info: &VideoInfo, max_w: u32, max_h: u32) -> Result<Vec<u8>> {
    let ffmpeg = tools.resolve(Tool::Ffmpeg, false)?;
    let at = (info.duration_s * 0.1).min(30.0);
    let jpeg = Runner::new(false)
        .capture_bytes(&thumbnail_command(&ffmpeg, &info.path, at, max_w, max_h))?;
    if jpeg.is_empty() {
        return Err(Error::ProbeFailed(format!(
            "{}: no preview frame",
            info.path.display()
        )));
    }
    Ok(jpeg)
}

/// Run ffprobe on `input` and parse the result.
pub fn analyze(tools: &Toolbox, input: &Path) -> Result<VideoInfo> {
    if !input.is_file() {
        return Err(Error::InputMissing(input.to_path_buf()));
    }
    let ffprobe = tools.resolve(Tool::Ffprobe, false)?;
    let json = Runner::new(false).capture(&probe_command(&ffprobe, input))?;
    parse_ffprobe_json(input, &json)
}

/// Parse ffprobe JSON output.
pub fn parse_ffprobe_json(path: &Path, json: &str) -> Result<VideoInfo> {
    let v: Value = serde_json::from_str(json).map_err(|e| {
        Error::ProbeFailed(format!("{}: invalid ffprobe output: {e}", path.display()))
    })?;
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        .ok_or_else(|| Error::NotAVideo(path.to_path_buf()))?;
    let has_audio = streams.iter().any(|s| s["codec_type"] == "audio");

    let mut width = as_u32(&video["width"]);
    let mut height = as_u32(&video["height"]);
    if width == 0 || height == 0 {
        return Err(Error::NotAVideo(path.to_path_buf()));
    }

    let mut dar = ratio(&video["display_aspect_ratio"])
        .or_else(|| {
            ratio(&video["sample_aspect_ratio"]).map(|sar| sar * width as f64 / height as f64)
        })
        .unwrap_or(width as f64 / height as f64);

    // Phones store portrait videos as landscape + rotation metadata;
    // ffmpeg auto-rotates, so we report the displayed orientation.
    if rotation(video).rem_euclid(180) == 90 {
        std::mem::swap(&mut width, &mut height);
        dar = 1.0 / dar;
    }

    let fps = ratio(&video["avg_frame_rate"])
        .or_else(|| ratio(&video["r_frame_rate"]))
        .unwrap_or(25.0);

    let duration_s = as_f64(&v["format"]["duration"])
        .or_else(|| as_f64(&video["duration"]))
        .ok_or_else(|| Error::ProbeFailed(format!("{}: unknown duration", path.display())))?;

    Ok(VideoInfo {
        path: path.to_path_buf(),
        duration_s,
        width,
        height,
        dar,
        fps,
        video_codec: video["codec_name"].as_str().unwrap_or("?").to_string(),
        has_audio,
        recorded: recording_date(&v["format"]["tags"], &video["tags"]),
    })
}

/// iPhones store local time with offset in `com.apple.quicktime.creationdate`
/// (preferred); most cameras write UTC `creation_time`.
fn recording_date(format_tags: &Value, stream_tags: &Value) -> Option<SystemTime> {
    [
        &format_tags["com.apple.quicktime.creationdate"],
        &format_tags["creation_time"],
        &stream_tags["creation_time"],
    ]
    .iter()
    .find_map(|v| v.as_str().and_then(parse_iso8601))
}

/// Parses `2025-07-14T10:22:33[.ffffff][Z|+0200|+02:00]` (also with a space
/// instead of `T`). Dates before 1990 are treated as missing – encoders
/// often write the epoch when they know nothing.
pub fn parse_iso8601(s: &str) -> Option<SystemTime> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b' ') {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);

    let mut rest = &s[19..];
    if let Some(frac) = rest.strip_prefix('.') {
        rest = frac.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest.chars().next() {
        None | Some('Z') => 0,
        Some(sign @ ('+' | '-')) => {
            let digits: String = rest[1..].chars().filter(char::is_ascii_digit).collect();
            let hh: i64 = digits.get(0..2)?.parse().ok()?;
            let mm: i64 = digits.get(2..4).and_then(|m| m.parse().ok()).unwrap_or(0);
            let o = hh * 3600 + mm * 60;
            if sign == '-' {
                -o
            } else {
                o
            }
        }
        _ => return None,
    };

    let secs = days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se - offset;
    (secs >= 631_152_000).then(|| UNIX_EPOCH + Duration::from_secs(secs as u64))
}

/// `2025-07-14 08:22` (UTC).
pub fn format_date(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", s / 3600, s / 60 % 60)
}

/// Inverse of [`days_from_civil`].
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// 16:9 if most of the playing time is wide, else 4:3.
pub fn choose_aspect(infos: &[VideoInfo]) -> AspectRatio {
    let wide: f64 = infos
        .iter()
        .filter(|i| i.dar >= 1.55)
        .map(|i| i.duration_s)
        .sum();
    let total: f64 = infos.iter().map(|i| i.duration_s).sum();
    if wide * 2.0 >= total {
        AspectRatio::SixteenNine
    } else {
        AspectRatio::FourThree
    }
}

fn rotation(stream: &Value) -> i64 {
    if let Some(list) = stream["side_data_list"].as_array() {
        if let Some(r) = list.iter().find_map(|d| d["rotation"].as_f64()) {
            return r.round() as i64;
        }
    }
    as_f64(&stream["tags"]["rotate"]).map_or(0, |r| r.round() as i64)
}

fn as_u32(v: &Value) -> u32 {
    v.as_u64().unwrap_or(0) as u32
}

/// Number or numeric string.
fn as_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .filter(|x: &f64| x.is_finite())
}

/// `"16:9"` / `"30000/1001"` → value; `None` for `0:1`, `N/A`, …
fn ratio(v: &Value) -> Option<f64> {
    let s = v.as_str()?;
    let (a, b) = s.split_once([':', '/'])?;
    let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (a > 0.0 && b > 0.0).then(|| a / b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE_PORTRAIT: &str = r#"{
      "streams": [
        {"index":0,"codec_name":"h264","codec_type":"video","width":1920,"height":1080,
         "sample_aspect_ratio":"1:1","display_aspect_ratio":"16:9",
         "r_frame_rate":"30/1","avg_frame_rate":"30000/1001",
         "side_data_list":[{"side_data_type":"Display Matrix","rotation":-90}]},
        {"index":1,"codec_name":"aac","codec_type":"audio","sample_rate":"48000","channels":2}
      ],
      "format": {"duration":"62.400000", "tags": {
        "creation_time": "2025-07-14T08:22:40.000000Z",
        "com.apple.quicktime.creationdate": "2025-07-14T10:22:33+0200"}}
    }"#;

    const ANAMORPHIC_PAL_NO_AUDIO: &str = r#"{
      "streams": [
        {"codec_name":"mpeg2video","codec_type":"video","width":720,"height":576,
         "sample_aspect_ratio":"64:45","display_aspect_ratio":"0:1",
         "avg_frame_rate":"25/1"}
      ],
      "format": {"duration":"600.0"}
    }"#;

    #[test]
    fn thumbnail_writes_one_fitted_jpeg_to_stdout() {
        let c = thumbnail_command(Path::new("ffmpeg"), Path::new("a.mp4"), 6.24, 160, 90);
        let a = c.args.join(" ");
        assert!(a.contains("-ss 6.24 -i a.mp4 -frames:v 1"), "{a}");
        assert!(a.contains("scale=160:90:force_original_aspect_ratio=decrease"));
        assert!(a.ends_with("-c:v mjpeg -q:v 5 pipe:1"));
    }

    #[test]
    fn portrait_phone_video_is_rotated() {
        let i = parse_ffprobe_json(Path::new("a.mp4"), PHONE_PORTRAIT).unwrap();
        assert_eq!((i.width, i.height), (1080, 1920));
        assert!((i.dar - 9.0 / 16.0).abs() < 1e-6);
        assert!((i.fps - 29.97).abs() < 0.01);
        assert!((i.duration_s - 62.4).abs() < 1e-6);
        assert!(i.has_audio);
        assert_eq!(i.video_codec, "h264");
        // Apple local time 10:22:33+02:00 wins over creation_time 08:22:40Z
        assert_eq!(i.recorded, parse_iso8601("2025-07-14T08:22:33Z"));
    }

    #[test]
    fn iso8601_variants() {
        let y2k = Some(UNIX_EPOCH + Duration::from_secs(946_684_800));
        assert_eq!(parse_iso8601("2000-01-01T00:00:00Z"), y2k);
        assert_eq!(parse_iso8601("2000-01-01 00:00:00"), y2k);
        assert_eq!(parse_iso8601("2000-01-01T00:00:00.123456Z"), y2k);
        assert_eq!(parse_iso8601("2000-01-01T02:00:00+0200"), y2k);
        assert_eq!(parse_iso8601("2000-01-01T02:30:00+02:30"), y2k);
        assert_eq!(parse_iso8601("1999-12-31T19:00:00-05:00"), y2k);
        // encoder placeholder and garbage → missing
        assert_eq!(parse_iso8601("1970-01-01T00:00:00.000000Z"), None);
        assert_eq!(parse_iso8601("gestern"), None);
    }

    #[test]
    fn date_roundtrip() {
        for s in [
            "2000-01-01 00:00",
            "2024-02-29 23:59",
            "2025-07-14 08:22",
            "1999-12-31 12:00",
        ] {
            let t = parse_iso8601(&format!("{}:00Z", s.replace(' ', "T"))).unwrap();
            assert_eq!(format_date(t), s);
        }
    }

    #[test]
    fn dar_from_sar_when_dar_missing() {
        let i = parse_ffprobe_json(Path::new("b.mpg"), ANAMORPHIC_PAL_NO_AUDIO).unwrap();
        assert!((i.dar - 16.0 / 9.0).abs() < 1e-6, "dar = {}", i.dar);
        assert!(!i.has_audio);
    }

    #[test]
    fn audio_only_is_rejected() {
        let json = r#"{"streams":[{"codec_type":"audio"}],"format":{"duration":"3"}}"#;
        assert!(matches!(
            parse_ffprobe_json(Path::new("x.mp3"), json),
            Err(Error::NotAVideo(_))
        ));
    }

    #[test]
    fn aspect_follows_majority_of_playtime() {
        let mut wide = VideoInfo::assumed(Path::new("w"), 600.0);
        let mut narrow = VideoInfo::assumed(Path::new("n"), 1200.0);
        narrow.dar = 4.0 / 3.0;
        assert_eq!(
            choose_aspect(&[wide.clone(), narrow.clone()]),
            AspectRatio::FourThree
        );
        wide.duration_s = 1300.0;
        assert_eq!(choose_aspect(&[wide, narrow]), AspectRatio::SixteenNine);
    }
}
