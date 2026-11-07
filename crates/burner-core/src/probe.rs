//! Input analysis via `ffprobe -print_format json`.

use std::path::{Path, PathBuf};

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
}

impl VideoInfo {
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
    })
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
      "format": {"duration":"62.400000"}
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
    fn portrait_phone_video_is_rotated() {
        let i = parse_ffprobe_json(Path::new("a.mp4"), PHONE_PORTRAIT).unwrap();
        assert_eq!((i.width, i.height), (1080, 1920));
        assert!((i.dar - 9.0 / 16.0).abs() < 1e-6);
        assert!((i.fps - 29.97).abs() < 0.01);
        assert!((i.duration_s - 62.4).abs() < 1e-6);
        assert!(i.has_audio);
        assert_eq!(i.video_codec, "h264");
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
