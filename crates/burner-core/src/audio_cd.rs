//! Audio CDs (Red Book CD-DA) for normal CD players.
//!
//! Flow:
//! 1. [`analyze`] every input with ffprobe (duration + tags like title/artist).
//! 2. [`decode_commands`]: ffmpeg decodes each track to raw PCM
//!    (44.1 kHz, 16 bit, stereo, little-endian) in the work directory.
//! 3. [`prepare`] lays the tracks out in 2352-byte sectors (pauses between
//!    tracks, gapless joins) and returns a [`PreparedDisc`].
//! 4. Burn it with [`crate::burn::Burner::burn_audio`] (Windows: IMAPI2
//!    disc-at-once with ISRC/MCN/CD-Text) or save it as BIN/CUE
//!    ([`write_bin_cue`]).
//!
//! Metadata a disc can carry and that is maintained here:
//! CD-Text (album + per track: title, performer, songwriter, composer,
//! arranger, message; album: genre, disc id), UPC/EAN (MCN), ISRC per track,
//! pause before each track, digital-copy flag and pre-emphasis flag.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::cdtext::{self, CdTextInfo, TextFields};
use crate::command::PlannedCommand;
use crate::runner::Runner;
use crate::tools::{Tool, Toolbox};
use crate::{Error, Result};

/// Bytes of audio per CD sector (588 stereo samples × 2 channels × 2 bytes).
pub const SECTOR_BYTES: u64 = 2352;
/// Sectors per second.
pub const SECTORS_PER_S: u64 = 75;
/// Red Book: the pause before track 1 is always 2 s.
pub const FIRST_PREGAP: u64 = 150;
/// Red Book: max. 99 tracks, each at least 4 s long.
pub const MAX_TRACKS: usize = 99;
pub const MIN_TRACK_SECTORS: u64 = 4 * SECTORS_PER_S;
/// Longest pause we offer before a track.
pub const MAX_PAUSE_S: f64 = 10.0;

/// File extensions treated as audio when a folder is added.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "m4a", "aac", "ogg", "oga", "opus", "wma", "aif", "aiff", "ape", "wv",
    "mka", "ac3", "mp2", "alac", "caf",
];

pub fn is_audio_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.iter().any(|a| a.eq_ignore_ascii_case(e)))
}

/// CD-R capacities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CdLength {
    /// 74 min / 650 MB.
    Min74,
    /// 80 min / 700 MB (today's standard blank).
    Min80,
}

impl CdLength {
    /// Program-area sectors (incl. the 2 s before track 1).
    pub fn sectors(self) -> u64 {
        match self {
            CdLength::Min74 => 74 * 60 * SECTORS_PER_S,
            CdLength::Min80 => 80 * 60 * SECTORS_PER_S,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CdLength::Min74 => "CD 74 min",
            CdLength::Min80 => "CD 80 min",
        }
    }
}

// ------------------------------------------------------------- analysis

/// What we know about one audio input.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioInfo {
    pub path: PathBuf,
    pub duration_s: f64,
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u32,
    /// Tags (empty if missing).
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub composer: String,
    pub genre: String,
    pub isrc: String,
    pub track_no: Option<u32>,
}

impl AudioInfo {
    /// Placeholder for dry runs without ffprobe / files.
    pub fn assumed(path: &Path, duration_s: f64) -> Self {
        Self {
            path: path.to_path_buf(),
            duration_s,
            codec: "?".into(),
            sample_rate: 44_100,
            channels: 2,
            ..Default::default()
        }
    }

    /// Track title: the tag, else the file name without number prefix
    /// ("01 - Song.mp3" → "Song").
    pub fn display_title(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.trim().to_string();
        }
        title_from_file_name(&self.path)
    }
}

/// "03 - Artist - Song_Name.flac" → "Artist - Song Name".
pub fn title_from_file_name(p: &Path) -> String {
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
        .replace('_', " ");
    let rest = stem.trim_start_matches(|c: char| c.is_ascii_digit());
    let stripped = if rest.len() < stem.len() {
        rest.trim_start_matches([' ', '-', '.', ')'])
    } else {
        stem.as_str()
    };
    let t = stripped.trim();
    if t.is_empty() {
        stem.trim().to_string()
    } else {
        t.to_string()
    }
}

/// Run ffprobe on `input` and parse the result.
pub fn analyze(tools: &Toolbox, input: &Path) -> Result<AudioInfo> {
    if !input.is_file() {
        return Err(Error::InputMissing(input.to_path_buf()));
    }
    let ffprobe = tools.resolve(Tool::Ffprobe, false)?;
    let json = Runner::new(false).capture(&crate::probe::probe_command(&ffprobe, input))?;
    parse_ffprobe_json(input, &json)
}

/// Parse ffprobe JSON output of an audio file (video files with sound work too).
pub fn parse_ffprobe_json(path: &Path, json: &str) -> Result<AudioInfo> {
    let v: Value = serde_json::from_str(json).map_err(|e| {
        Error::ProbeFailed(format!("{}: invalid ffprobe output: {e}", path.display()))
    })?;
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let audio = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .ok_or_else(|| Error::NotAudio(path.to_path_buf()))?;
    let duration_s = num(&v["format"]["duration"])
        .or_else(|| num(&audio["duration"]))
        .ok_or_else(|| Error::ProbeFailed(format!("{}: unknown duration", path.display())))?;
    // Tags: container first (MP3/FLAC/M4A), then stream (OGG/Opus).
    let tag = |keys: &[&str]| -> String {
        for tags in [&v["format"]["tags"], &audio["tags"]] {
            if let Some(obj) = tags.as_object() {
                for k in keys {
                    if let Some((_, val)) =
                        obj.iter().find(|(name, _)| name.eq_ignore_ascii_case(k))
                    {
                        if let Some(s) = val.as_str().filter(|s| !s.trim().is_empty()) {
                            return s.trim().to_string();
                        }
                    }
                }
            }
        }
        String::new()
    };
    let track_no = tag(&["track", "tracknumber"])
        .split('/')
        .next()
        .and_then(|n| n.trim().parse().ok());
    Ok(AudioInfo {
        path: path.to_path_buf(),
        duration_s,
        codec: audio["codec_name"].as_str().unwrap_or("?").to_string(),
        sample_rate: num(&audio["sample_rate"]).unwrap_or(0.0) as u32,
        channels: audio["channels"].as_u64().unwrap_or(0) as u32,
        title: tag(&["title"]),
        artist: tag(&["artist", "performer"]),
        album: tag(&["album"]),
        album_artist: tag(&["album_artist", "albumartist", "album artist"]),
        composer: tag(&["composer"]),
        genre: tag(&["genre"]),
        isrc: tag(&["isrc", "tsrc"]),
        track_no,
    })
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .filter(|x: &f64| x.is_finite())
}

// ----------------------------------------------------------- job model

/// Album-wide settings and texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumMeta {
    /// Title, performer, songwriter, composer, arranger, message.
    pub text: TextFields,
    /// Free genre text; mapped to a CD-Text genre code.
    pub genre: String,
    /// Catalogue number of the publisher (CD-Text disc id).
    pub disc_id: String,
    /// UPC/EAN, 13 digits (Media Catalog Number); empty = none.
    pub upc_ean: String,
    /// Write CD-Text (when the drive can).
    pub cd_text: bool,
    /// Digital copies allowed (copy-permitted bit in every track).
    pub copy_permitted: bool,
}

impl Default for AlbumMeta {
    fn default() -> Self {
        Self {
            text: TextFields::default(),
            genre: String::new(),
            disc_id: String::new(),
            upc_ean: String::new(),
            cd_text: true,
            copy_permitted: true,
        }
    }
}

/// One track and its metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackMeta {
    pub path: PathBuf,
    pub duration_s: f64,
    pub text: TextFields,
    /// International Standard Recording Code, e.g. `CHABC2500001`.
    pub isrc: String,
    /// Pause (silence) before this track in seconds; ignored for track 1
    /// (always 2 s).
    pub pause_s: f64,
    /// The audio is recorded with pre-emphasis (50/15 µs). Only for old
    /// pre-emphasised masters – normal files must not set it.
    pub pre_emphasis: bool,
}

/// A complete audio CD job.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioCdJob {
    pub album: AlbumMeta,
    pub tracks: Vec<TrackMeta>,
    pub length: CdLength,
    /// Working directory for the decoded PCM files.
    pub work_dir: PathBuf,
}

/// Normalises an ISRC (`CH-ABC-25-00001` → `CHABC2500001`); `None` if invalid.
pub fn normalize_isrc(s: &str) -> Option<String> {
    let c: String = s
        .chars()
        .filter(|c| !matches!(c, '-' | ' '))
        .collect::<String>()
        .to_ascii_uppercase();
    let b = c.as_bytes();
    let ok = b.len() == 12
        && b[..2].iter().all(u8::is_ascii_alphabetic)
        && b[2..5].iter().all(u8::is_ascii_alphanumeric)
        && b[5..].iter().all(u8::is_ascii_digit);
    ok.then_some(c)
}

/// UPC (12 digits) / EAN (13 digits) with valid check digit → 13 digits.
pub fn normalize_upc(s: &str) -> Option<String> {
    let d: String = s.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    if !d.bytes().all(|b| b.is_ascii_digit()) || !(d.len() == 12 || d.len() == 13) {
        return None;
    }
    let ean = if d.len() == 12 { format!("0{d}") } else { d };
    let digits: Vec<u32> = ean.bytes().map(|b| (b - b'0') as u32).collect();
    let sum: u32 = digits[..12]
        .iter()
        .enumerate()
        .map(|(i, &x)| if i % 2 == 0 { x } else { x * 3 })
        .sum();
    ((10 - sum % 10) % 10 == digits[12]).then_some(ean)
}

/// A problem that blocks the job.
pub fn validate(job: &AudioCdJob) -> Result<()> {
    if job.tracks.is_empty() {
        return Err(Error::NoInput);
    }
    let bad = |msg: String| Err(Error::InvalidInput(msg));
    if job.tracks.len() > MAX_TRACKS {
        return bad(format!(
            "an audio CD holds at most {MAX_TRACKS} tracks ({} given)",
            job.tracks.len()
        ));
    }
    for (i, t) in job.tracks.iter().enumerate() {
        if t.duration_s * (SECTORS_PER_S as f64) < MIN_TRACK_SECTORS as f64 - 0.5 {
            return bad(format!(
                "track {} is shorter than 4 seconds (minimum for audio CDs)",
                i + 1
            ));
        }
        if !t.isrc.trim().is_empty() && normalize_isrc(&t.isrc).is_none() {
            return bad(format!(
                "track {}: ISRC \"{}\" is invalid (format CC-XXX-YY-NNNNN)",
                i + 1,
                t.isrc.trim()
            ));
        }
        if !(0.0..=MAX_PAUSE_S).contains(&t.pause_s) {
            return bad(format!("track {}: pause must be 0–10 s", i + 1));
        }
    }
    if !job.album.upc_ean.trim().is_empty() && normalize_upc(&job.album.upc_ean).is_none() {
        return bad(format!(
            "UPC/EAN \"{}\" is invalid (12 or 13 digits with check digit)",
            job.album.upc_ean.trim()
        ));
    }
    if job.album.cd_text {
        if let Err(e) = cdtext::encode(&cd_text_info(job)) {
            return bad(format!(
                "too much CD-Text ({} packs, max. {}) – shorten titles or texts",
                e.packs,
                cdtext::MAX_PACKS
            ));
        }
    }
    let needed = layout_estimate(job).total_sectors;
    if needed > job.length.sectors() {
        return Err(Error::DoesNotFitTime {
            needed_s: needed / SECTORS_PER_S,
            capacity_s: job.length.sectors() / SECTORS_PER_S,
        });
    }
    Ok(())
}

/// CD-Text of the job (also the source for the cue sheet).
pub fn cd_text_info(job: &AudioCdJob) -> CdTextInfo {
    let genre = job.album.genre.trim();
    CdTextInfo {
        album: job.album.text.clone(),
        tracks: job.tracks.iter().map(|t| t.text.clone()).collect(),
        genre: (!genre.is_empty()).then(|| {
            let code = cdtext::genre_code(genre);
            // The supplementary text only if the code does not say it all.
            let extra = if cdtext::GENRES[code as usize].eq_ignore_ascii_case(genre) {
                String::new()
            } else {
                genre.to_string()
            };
            (code, extra)
        }),
        disc_id: job.album.disc_id.clone(),
        upc_ean: normalize_upc(&job.album.upc_ean).unwrap_or_default(),
        isrc: job
            .tracks
            .iter()
            .map(|t| normalize_isrc(&t.isrc).unwrap_or_default())
            .collect(),
        first_track: 1,
    }
}

/// Track metadata prefilled from the file's tags.
pub fn track_from_info(info: &AudioInfo, pause_s: f64) -> TrackMeta {
    TrackMeta {
        path: info.path.clone(),
        duration_s: info.duration_s,
        text: TextFields {
            title: info.display_title(),
            performer: info.artist.clone(),
            composer: info.composer.clone(),
            ..Default::default()
        },
        isrc: normalize_isrc(&info.isrc).unwrap_or_default(),
        pause_s,
        pre_emphasis: false,
    }
}

/// The value all non-empty entries share, if they agree.
fn common<'a>(values: impl Iterator<Item = &'a str>) -> String {
    let mut found: Option<&str> = None;
    for v in values.map(str::trim).filter(|v| !v.is_empty()) {
        match found {
            None => found = Some(v),
            Some(f) if f.eq_ignore_ascii_case(v) => {}
            Some(_) => return String::new(),
        }
    }
    found.unwrap_or_default().to_string()
}

/// Album texts suggested from the tags: album title, album artist (or the
/// artist of all tracks, else "Various Artists"), common genre.
pub fn album_from_infos(infos: &[AudioInfo]) -> AlbumMeta {
    let title = common(infos.iter().map(|i| i.album.as_str()));
    let mut performer = common(infos.iter().map(|i| i.album_artist.as_str()));
    if performer.is_empty() {
        performer = common(infos.iter().map(|i| i.artist.as_str()));
        if performer.is_empty() && infos.iter().any(|i| !i.artist.trim().is_empty()) {
            performer = "Various Artists".into();
        }
    }
    AlbumMeta {
        text: TextFields {
            title,
            performer,
            composer: common(infos.iter().map(|i| i.composer.as_str())),
            ..Default::default()
        },
        genre: common(infos.iter().map(|i| i.genre.as_str())),
        ..Default::default()
    }
}

// ---------------------------------------------------------------- layout

/// How pauses are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapMode {
    /// Every track 2..n has the standard 2 s pause (true index-0 pregaps).
    Standard,
    /// Tracks follow each other directly; other pauses are recorded as
    /// silence at the end of the previous track.
    Gapless,
}

/// Sector layout of the disc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub gap_mode: GapMode,
    /// Per track: (silence sectors before it inside the data, audio sectors).
    pub tracks: Vec<(u64, u64)>,
    /// Program area incl. the 2 s before track 1 and all pauses.
    pub total_sectors: u64,
}

/// Pause before track `i` in sectors.
fn pause_sectors(t: &TrackMeta) -> u64 {
    (t.pause_s.clamp(0.0, MAX_PAUSE_S) * SECTORS_PER_S as f64).round() as u64
}

/// Standard if every pause is exactly 2 s, else gapless with silence.
pub fn gap_mode(tracks: &[TrackMeta]) -> GapMode {
    if tracks.iter().skip(1).all(|t| pause_sectors(t) == 150) {
        GapMode::Standard
    } else {
        GapMode::Gapless
    }
}

/// Layout from the exact sample counts of the decoded tracks.
///
/// In gapless mode track boundaries are rounded to the nearest sector so no
/// silence is added between tracks (the samples are moved, not padded).
pub fn layout(tracks: &[TrackMeta], samples: &[u64]) -> Layout {
    let mode = gap_mode(tracks);
    let mut out = Vec::with_capacity(tracks.len());
    let mut total = FIRST_PREGAP;
    match mode {
        GapMode::Standard => {
            for (i, &s) in samples.iter().enumerate() {
                let sectors = s.div_ceil(588).max(1);
                let pause = if i == 0 { 0 } else { 150 };
                out.push((0, sectors));
                total += pause + sectors;
            }
        }
        GapMode::Gapless => {
            // Running sample position of every track end, rounded.
            // The pause before track i+1 is silence at the end of track i,
            // so skipping to a track starts the music right away.
            let mut pos: u64 = 0; // samples incl. silence
            let mut prev_end_sector = 0u64;
            for (i, (t, &s)) in tracks.iter().zip(samples).enumerate() {
                pos += s;
                if let Some(next) = tracks.get(i + 1) {
                    pos += pause_sectors(next) * 588;
                }
                let end = if i + 1 == samples.len() {
                    pos.div_ceil(588)
                } else {
                    (pos + 294) / 588
                };
                let sectors = end.saturating_sub(prev_end_sector).max(1);
                out.push((if i == 0 { 0 } else { pause_sectors(t) }, sectors));
                prev_end_sector += sectors;
                total += sectors;
            }
        }
    }
    Layout {
        gap_mode: mode,
        tracks: out,
        total_sectors: total,
    }
}

/// Layout from the analysed durations (before decoding).
pub fn layout_estimate(job: &AudioCdJob) -> Layout {
    let samples: Vec<u64> = job
        .tracks
        .iter()
        .map(|t| (t.duration_s.max(0.0) * 44_100.0).round() as u64)
        .collect();
    layout(&job.tracks, &samples)
}

// ------------------------------------------------------------- decoding

/// Decoded PCM file of track `i` (0-based).
pub fn decoded_path(work_dir: &Path, i: usize) -> PathBuf {
    work_dir.join(format!("decoded{:02}.pcm", i + 1))
}

/// Final, sector-aligned PCM file of track `i` (0-based).
pub fn track_path(work_dir: &Path, i: usize) -> PathBuf {
    work_dir.join(format!("track{:02}.pcm", i + 1))
}

/// ffmpeg: first audio stream → 44.1 kHz / 16 bit / stereo raw PCM.
pub fn decode_command(
    ffmpeg: &Path,
    track: &TrackMeta,
    out: &Path,
    number: usize,
) -> PlannedCommand {
    PlannedCommand::new(
        format!(
            "Decode track {number} {} to CD audio (44.1 kHz, 16 bit)",
            track
                .path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default()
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
    .arg(track.path.to_string_lossy())
    .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1"])
    // High-quality resampling; dither when reducing bit depth.
    .args([
        "-af",
        "aresample=44100:filter_size=64:phase_shift=12:cutoff=0.97:dither_method=triangular",
    ])
    .args([
        "-ac",
        "2",
        "-ar",
        "44100",
        "-c:a",
        "pcm_s16le",
        "-f",
        "s16le",
    ])
    .arg(out.to_string_lossy())
    .with_progress(track.duration_s)
}

/// Can the app's web view (Chromium) play this file directly for a preview?
/// Otherwise [`preview_command`] converts it to WAV first.
pub fn preview_playable(info: &AudioInfo) -> bool {
    let ext = info
        .path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let codec = info.codec.as_str();
    match ext.as_str() {
        "mp3" => codec == "mp3",
        "m4a" | "aac" => codec == "aac",
        "flac" => codec == "flac",
        "ogg" | "oga" | "opus" => matches!(codec, "vorbis" | "opus" | "flac"),
        "wav" => matches!(
            codec,
            "pcm_u8" | "pcm_s16le" | "pcm_s24le" | "pcm_s32le" | "pcm_f32le"
        ),
        _ => false,
    }
}

/// ffmpeg: first audio stream → 16-bit WAV the web view can play (preview only).
pub fn preview_command(ffmpeg: &Path, input: &Path, out: &Path) -> PlannedCommand {
    PlannedCommand::new("Convert track for preview", ffmpeg)
        .args(["-y", "-hide_banner", "-nostdin", "-loglevel", "error", "-i"])
        .arg(input.to_string_lossy())
        .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1"])
        .args(["-ac", "2", "-c:a", "pcm_s16le", "-f", "wav"])
        .arg(out.to_string_lossy())
}

/// One ffmpeg call per track.
pub fn decode_commands(
    tools: &Toolbox,
    job: &AudioCdJob,
    dry_run: bool,
) -> Result<Vec<PlannedCommand>> {
    let ffmpeg = tools.resolve(Tool::Ffmpeg, dry_run)?;
    Ok(job
        .tracks
        .iter()
        .enumerate()
        .map(|(i, t)| decode_command(&ffmpeg, t, &decoded_path(&job.work_dir, i), i + 1))
        .collect())
}

// ---------------------------------------------------------- preparation

/// A track ready for burning.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedTrack {
    /// Raw PCM, 16-bit little-endian stereo, a multiple of 2352 bytes.
    pub pcm: PathBuf,
    pub sectors: u64,
    /// Pause before the track. Gapless mode: silence at the end of the
    /// previous track's data (index 0 in cue sheets). Standard mode: 150,
    /// a real pregap that is not part of the data.
    pub pause_sectors: u64,
    pub isrc: Option<String>,
    pub pre_emphasis: bool,
    pub copy_permitted: bool,
}

/// Everything the burner needs.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedDisc {
    pub tracks: Vec<PreparedTrack>,
    pub gap_mode: GapMode,
    /// Media Catalog Number (13 digits).
    pub mcn: Option<String>,
    /// CD-Text packs (empty = no CD-Text).
    pub cd_text: Vec<cdtext::Pack>,
    pub total_sectors: u64,
}

impl PreparedDisc {
    pub fn duration_s(&self) -> f64 {
        self.total_sectors as f64 / SECTORS_PER_S as f64
    }
}

/// Lay the decoded tracks out in sectors and write the final track files.
/// In gapless mode pauses become silence at the end of the previous track
/// and samples are moved across track boundaries instead of padded.
pub fn prepare(job: &AudioCdJob, on_progress: &mut dyn FnMut(f64)) -> Result<PreparedDisc> {
    validate(job)?;
    let n = job.tracks.len();
    let mut samples = Vec::with_capacity(n);
    for i in 0..n {
        let len = std::fs::metadata(decoded_path(&job.work_dir, i))?.len();
        samples.push(len / 4);
    }
    let lay = layout(&job.tracks, &samples);
    let total_bytes: u64 = lay.tracks.iter().map(|t| t.1).sum::<u64>() * SECTOR_BYTES;
    let mut done = 0u64;

    let mut buf = vec![0u8; 1 << 20];
    let mut tracks = Vec::with_capacity(n);
    match lay.gap_mode {
        GapMode::Standard => {
            for i in 0..n {
                let src = decoded_path(&job.work_dir, i);
                let dst = track_path(&job.work_dir, i);
                let target = lay.tracks[i].1 * SECTOR_BYTES;
                let mut w = std::io::BufWriter::new(std::fs::File::create(&dst)?);
                let mut r = std::fs::File::open(&src)?;
                let mut written = 0u64;
                loop {
                    let k = r.read(&mut buf)?;
                    if k == 0 {
                        break;
                    }
                    let k = (k as u64).min(target - written) as usize;
                    w.write_all(&buf[..k])?;
                    written += k as u64;
                    done += k as u64;
                    on_progress(done as f64 / total_bytes.max(1) as f64);
                }
                write_zeros(&mut w, target - written)?;
                w.flush()?;
                let _ = std::fs::remove_file(&src);
                tracks.push((dst, lay.tracks[i].1, if i == 0 { 0 } else { 150 }));
            }
        }
        GapMode::Gapless => {
            // One continuous stream: [track1][silence][track2]… cut at the
            // layout's sector boundaries.
            let mut sources: Vec<(Option<PathBuf>, u64)> = Vec::new();
            for (i, (&count, &(pause, _))) in samples.iter().zip(&lay.tracks).enumerate() {
                if i > 0 {
                    sources.push((None, pause * SECTOR_BYTES));
                }
                sources.push((Some(decoded_path(&job.work_dir, i)), count * 4));
            }
            let mut stream = ConcatReader::new(sources);
            for i in 0..n {
                let dst = track_path(&job.work_dir, i);
                let target = lay.tracks[i].1 * SECTOR_BYTES;
                let mut w = std::io::BufWriter::new(std::fs::File::create(&dst)?);
                let mut written = 0u64;
                while written < target {
                    let want = ((target - written) as usize).min(buf.len());
                    let k = stream.read(&mut buf[..want])?;
                    if k == 0 {
                        break;
                    }
                    w.write_all(&buf[..k])?;
                    written += k as u64;
                    done += k as u64;
                    on_progress(done as f64 / total_bytes.max(1) as f64);
                }
                write_zeros(&mut w, target - written)?;
                w.flush()?;
                tracks.push((dst, lay.tracks[i].1, lay.tracks[i].0));
            }
            drop(stream);
            for i in 0..n {
                let _ = std::fs::remove_file(decoded_path(&job.work_dir, i));
            }
        }
    }
    on_progress(1.0);

    let cd_text = if job.album.cd_text {
        cdtext::encode(&cd_text_info(job))
            .map_err(|e| Error::InvalidInput(format!("too much CD-Text ({} packs)", e.packs)))?
    } else {
        Vec::new()
    };
    Ok(PreparedDisc {
        tracks: tracks
            .into_iter()
            .zip(&job.tracks)
            .map(|((pcm, sectors, pause), t)| PreparedTrack {
                pcm,
                sectors,
                pause_sectors: pause,
                isrc: normalize_isrc(&t.isrc),
                pre_emphasis: t.pre_emphasis,
                copy_permitted: job.album.copy_permitted,
            })
            .collect(),
        gap_mode: lay.gap_mode,
        mcn: normalize_upc(&job.album.upc_ean),
        cd_text,
        total_sectors: lay.total_sectors,
    })
}

fn write_zeros(w: &mut impl Write, mut n: u64) -> std::io::Result<()> {
    let zeros = [0u8; 4096];
    while n > 0 {
        let k = n.min(zeros.len() as u64) as usize;
        w.write_all(&zeros[..k])?;
        n -= k as u64;
    }
    Ok(())
}

/// Reads files (or runs of silence) one after another.
struct ConcatReader {
    parts: std::collections::VecDeque<(Option<PathBuf>, u64)>,
    current: Option<(Option<std::fs::File>, u64)>,
}

impl ConcatReader {
    fn new(parts: Vec<(Option<PathBuf>, u64)>) -> Self {
        Self {
            parts: parts.into(),
            current: None,
        }
    }
}

impl Read for ConcatReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.current.is_none() {
                let Some((path, len)) = self.parts.pop_front() else {
                    return Ok(0);
                };
                let file = match path {
                    Some(p) => Some(std::fs::File::open(p)?),
                    None => None,
                };
                self.current = Some((file, len));
            }
            let (file, left) = self.current.as_mut().expect("set above");
            if *left == 0 {
                self.current = None;
                continue;
            }
            let want = (*left).min(buf.len() as u64) as usize;
            let k = match file {
                Some(f) => f.read(&mut buf[..want])?,
                None => {
                    buf[..want].fill(0);
                    want
                }
            };
            if k == 0 {
                // File shorter than announced: treat the rest as silence.
                *file = None;
                continue;
            }
            *left -= k as u64;
            return Ok(k);
        }
    }
}

// --------------------------------------------------------------- BIN/CUE

/// `mm:ss:ff` (75 frames per second).
pub fn msf(sectors: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        sectors / (60 * SECTORS_PER_S),
        sectors / SECTORS_PER_S % 60,
        sectors % SECTORS_PER_S
    )
}

fn cue_quote(s: &str) -> String {
    s.trim().replace('"', "'")
}

/// Cue sheet for one BIN file that contains all tracks one after another.
/// `cdt_name`: binary CD-Text file next to it (`CDTEXTFILE`), if written.
pub fn cue_sheet(
    job: &AudioCdJob,
    disc: &PreparedDisc,
    bin_name: &str,
    cdt_name: Option<&str>,
) -> String {
    let mut c = String::new();
    let line = |c: &mut String, s: String| {
        c.push_str(&s);
        c.push_str("\r\n");
    };
    let a = &job.album;
    if !a.genre.trim().is_empty() {
        line(&mut c, format!("REM GENRE \"{}\"", cue_quote(&a.genre)));
    }
    if !a.disc_id.trim().is_empty() {
        line(&mut c, format!("REM DISCID \"{}\"", cue_quote(&a.disc_id)));
    }
    line(&mut c, "REM COMMENT \"DVDBurnie\"".into());
    if let Some(mcn) = &disc.mcn {
        line(&mut c, format!("CATALOG {mcn}"));
    }
    if let Some(cdt) = cdt_name {
        line(&mut c, format!("CDTEXTFILE \"{cdt}\""));
    }
    text_lines(&mut c, &a.text, "");
    line(&mut c, format!("FILE \"{bin_name}\" BINARY"));
    let mut pos = 0u64;
    for (i, (t, meta)) in disc.tracks.iter().zip(&job.tracks).enumerate() {
        line(&mut c, format!("  TRACK {:02} AUDIO", i + 1));
        let mut flags = Vec::new();
        if t.copy_permitted {
            flags.push("DCP");
        }
        if t.pre_emphasis {
            flags.push("PRE");
        }
        if !flags.is_empty() {
            line(&mut c, format!("    FLAGS {}", flags.join(" ")));
        }
        text_lines(&mut c, &meta.text, "    ");
        if let Some(isrc) = &t.isrc {
            line(&mut c, format!("    ISRC {isrc}"));
        }
        if i == 0 || disc.gap_mode == GapMode::Standard {
            // Not part of the BIN data.
            line(&mut c, "    PREGAP 00:02:00".into());
        } else if t.pause_sectors > 0 {
            // Silence at the end of the previous track's data.
            line(
                &mut c,
                format!("    INDEX 00 {}", msf(pos.saturating_sub(t.pause_sectors))),
            );
        }
        line(&mut c, format!("    INDEX 01 {}", msf(pos)));
        pos += t.sectors;
    }
    c
}

fn text_lines(c: &mut String, t: &TextFields, indent: &str) {
    for (key, val, rem) in [
        ("TITLE", &t.title, false),
        ("PERFORMER", &t.performer, false),
        ("SONGWRITER", &t.songwriter, false),
        ("COMPOSER", &t.composer, true),
        ("ARRANGER", &t.arranger, true),
        ("MESSAGE", &t.message, true),
    ] {
        if !val.trim().is_empty() {
            let rem = if rem { "REM " } else { "" };
            c.push_str(&format!("{indent}{rem}{key} \"{}\"\r\n", cue_quote(val)));
        }
    }
}

/// Write `<stem>.bin` + `<stem>.cue` (+ `<stem>.cdt` with CD-Text) at `cue`.
/// Returns the size of the BIN file.
pub fn write_bin_cue(
    job: &AudioCdJob,
    disc: &PreparedDisc,
    cue: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<u64> {
    if let Some(dir) = cue.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let bin = cue.with_extension("bin");
    let bin_name = bin
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| "audio.bin".into());
    let total: u64 = disc.tracks.iter().map(|t| t.sectors * SECTOR_BYTES).sum();
    let mut w = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&bin)?);
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    on_progress(0, total);
    for t in &disc.tracks {
        let mut r = std::fs::File::open(&t.pcm)?;
        loop {
            let k = r.read(&mut buf)?;
            if k == 0 {
                break;
            }
            w.write_all(&buf[..k])?;
            done += k as u64;
            on_progress(done, total);
        }
    }
    w.flush()?;
    let cdt_name = if disc.cd_text.is_empty() {
        None
    } else {
        let cdt = cue.with_extension("cdt");
        std::fs::write(&cdt, cdtext::to_cdt_file(&disc.cd_text))?;
        cdt.file_name().map(|f| f.to_string_lossy().into_owned())
    };
    // UTF-8 with BOM: Windows tools (ImgBurn, foobar2000) read umlauts right.
    let mut text = "\u{FEFF}".to_string();
    text.push_str(&cue_sheet(job, disc, &bin_name, cdt_name.as_deref()));
    std::fs::write(cue, text)?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(dur: f64, pause: f64) -> TrackMeta {
        TrackMeta {
            path: PathBuf::from(format!("{dur}.mp3")),
            duration_s: dur,
            text: TextFields {
                title: format!("Song {dur}"),
                ..Default::default()
            },
            isrc: String::new(),
            pause_s: pause,
            pre_emphasis: false,
        }
    }

    fn job(tracks: Vec<TrackMeta>) -> AudioCdJob {
        AudioCdJob {
            album: AlbumMeta::default(),
            tracks,
            length: CdLength::Min80,
            work_dir: PathBuf::from("work"),
        }
    }

    const MP3: &str = r#"{
      "streams": [
        {"codec_name":"mp3","codec_type":"audio","sample_rate":"48000","channels":2},
        {"codec_name":"mjpeg","codec_type":"video","disposition":{"attached_pic":1}}
      ],
      "format": {"duration":"215.5", "tags": {
        "title":"Blue Sky","artist":"The Band","album":"Summer","album_artist":"Various",
        "TSRC":"CH-ABC-25-00001","track":"3/12","genre":"Pop","composer":"A. Writer"}}
    }"#;

    #[test]
    fn parses_tags_case_insensitively() {
        let a = parse_ffprobe_json(Path::new("x.mp3"), MP3).unwrap();
        assert_eq!(a.title, "Blue Sky");
        assert_eq!(a.artist, "The Band");
        assert_eq!(a.album_artist, "Various");
        assert_eq!(a.isrc, "CH-ABC-25-00001");
        assert_eq!(a.track_no, Some(3));
        assert_eq!(a.sample_rate, 48_000);
        assert_eq!(a.composer, "A. Writer");
        assert!((a.duration_s - 215.5).abs() < 1e-9);
    }

    #[test]
    fn video_without_audio_is_rejected() {
        let json = r#"{"streams":[{"codec_type":"video"}],"format":{"duration":"3"}}"#;
        assert!(matches!(
            parse_ffprobe_json(Path::new("x.mp4"), json),
            Err(Error::NotAudio(_))
        ));
    }

    #[test]
    fn title_from_file_names() {
        assert_eq!(
            title_from_file_name(Path::new("03 - Blue Sky.mp3")),
            "Blue Sky"
        );
        assert_eq!(
            title_from_file_name(Path::new("12. My_Song.flac")),
            "My Song"
        );
        assert_eq!(title_from_file_name(Path::new("1999.mp3")), "1999");
        assert_eq!(title_from_file_name(Path::new("Song.wav")), "Song");
    }

    #[test]
    fn isrc_and_upc_validation() {
        assert_eq!(
            normalize_isrc("ch-abc-25-00001").as_deref(),
            Some("CHABC2500001")
        );
        assert_eq!(normalize_isrc("CHABC250001"), None);
        assert_eq!(normalize_isrc("12ABC2500001"), None);
        // EAN-13 with valid check digit, UPC-A gets a leading zero.
        assert_eq!(
            normalize_upc("4006381333931").as_deref(),
            Some("4006381333931")
        );
        assert_eq!(
            normalize_upc("036000291452").as_deref(),
            Some("0036000291452")
        );
        assert_eq!(normalize_upc("4006381333932"), None);
    }

    #[test]
    fn standard_layout_has_two_second_pauses() {
        let tracks = vec![track(10.0, 2.0), track(20.0, 2.0)];
        let l = layout(&tracks, &[441_000, 882_001]);
        assert_eq!(l.gap_mode, GapMode::Standard);
        assert_eq!(l.tracks, vec![(0, 750), (0, 1501)]);
        assert_eq!(l.total_sectors, 150 + 750 + 150 + 1501);
    }

    #[test]
    fn gapless_layout_moves_samples_instead_of_padding() {
        let tracks = vec![track(10.0, 0.0), track(10.0, 0.0), track(10.0, 0.0)];
        // 1000 samples more than 750 sectors each → no padding in between
        let s = 750 * 588 + 1000;
        let l = layout(&tracks, &[s, s, s]);
        assert_eq!(l.gap_mode, GapMode::Gapless);
        let total: u64 = l.tracks.iter().map(|t| t.1).sum();
        assert_eq!(total, (3 * s).div_ceil(588));
        assert_eq!(l.tracks[0].1, 752); // 441_000+1000 → 751.7 → 752
    }

    #[test]
    fn custom_pause_is_silence_in_gapless_mode() {
        let tracks = vec![track(10.0, 2.0), track(10.0, 4.0)];
        let l = layout(&tracks, &[441_000, 441_000]);
        assert_eq!(l.gap_mode, GapMode::Gapless);
        assert_eq!(l.tracks[1].0, 300);
        // the pause is part of track 1
        assert_eq!(l.tracks[0].1, 1050);
        assert_eq!(l.total_sectors, 150 + 750 + 300 + 750);
    }

    #[test]
    fn validation_catches_red_book_limits() {
        assert!(validate(&job(vec![track(3.0, 2.0)])).is_err());
        let mut j = job(vec![track(60.0, 2.0)]);
        j.tracks[0].isrc = "nope".into();
        assert!(matches!(validate(&j), Err(Error::InvalidInput(_))));
        let long = job((0..9).map(|_| track(600.0, 2.0)).collect());
        assert!(matches!(validate(&long), Err(Error::DoesNotFitTime { .. })));
        assert!(validate(&job(vec![track(60.0, 2.0), track(5.0, 0.0)])).is_ok());
        let many = job((0..100).map(|_| track(5.0, 0.0)).collect());
        assert!(validate(&many).is_err());
    }

    #[test]
    fn decode_command_makes_cd_pcm() {
        let c = decode_command(
            Path::new("ffmpeg"),
            &track(60.0, 2.0),
            Path::new("o.pcm"),
            1,
        );
        let a = c.args.join(" ");
        assert!(a.contains("-map 0:a:0"), "{a}");
        assert!(
            a.contains("-ac 2 -ar 44100 -c:a pcm_s16le -f s16le o.pcm"),
            "{a}"
        );
        assert_eq!(c.progress_duration_s, Some(60.0));
    }

    #[test]
    fn preview_needs_conversion_only_for_unplayable_formats() {
        let info = |file: &str, codec: &str| AudioInfo {
            path: PathBuf::from(file),
            codec: codec.into(),
            ..AudioInfo::assumed(Path::new(file), 60.0)
        };
        assert!(preview_playable(&info("a.mp3", "mp3")));
        assert!(preview_playable(&info("a.FLAC", "flac")));
        assert!(preview_playable(&info("a.m4a", "aac")));
        assert!(preview_playable(&info("a.wav", "pcm_s16le")));
        assert!(!preview_playable(&info("a.m4a", "alac")));
        assert!(!preview_playable(&info("a.wma", "wmav2")));
        assert!(!preview_playable(&info("a.aiff", "pcm_s16be")));
        assert!(!preview_playable(&info("a.ape", "ape")));
        let c = preview_command(Path::new("ffmpeg"), Path::new("a.wma"), Path::new("p.wav"));
        let a = c.args.join(" ");
        assert!(a.contains("-i a.wma -map 0:a:0"), "{a}");
        assert!(a.ends_with("-c:a pcm_s16le -f wav p.wav"), "{a}");
    }

    #[test]
    fn prepare_and_cue_roundtrip() {
        let dir = std::env::temp_dir().join(format!("dvdburnie-audio-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut j = job(vec![track(5.0, 2.0), track(5.0, 0.0)]);
        j.work_dir = dir.clone();
        j.album.text.title = "Album \"X\"".into();
        j.album.upc_ean = "4006381333931".into();
        j.tracks[0].isrc = "CHABC2500001".into();
        // 5 s + 100 samples, 5 s exactly
        std::fs::write(decoded_path(&dir, 0), vec![1u8; (220_500 + 100) * 4]).unwrap();
        std::fs::write(decoded_path(&dir, 1), vec![2u8; 220_500 * 4]).unwrap();
        let disc = prepare(&j, &mut |_| {}).unwrap();
        assert_eq!(disc.gap_mode, GapMode::Gapless);
        let sizes: Vec<u64> = disc
            .tracks
            .iter()
            .map(|t| std::fs::metadata(&t.pcm).unwrap().len())
            .collect();
        assert_eq!(sizes.iter().sum::<u64>() % SECTOR_BYTES, 0);
        assert_eq!(sizes[0], 375 * SECTOR_BYTES); // 100 samples moved, not padded
                                                  // the moved samples start track 2
        let t2 = std::fs::read(&disc.tracks[1].pcm).unwrap();
        assert_eq!(&t2[..4], &[1, 1, 1, 1]);
        assert_eq!(t2[400], 2);
        assert!(!disc.cd_text.is_empty());

        let cue = dir.join("album.cue");
        let bytes = write_bin_cue(&j, &disc, &cue, &mut |_, _| {}).unwrap();
        assert_eq!(bytes, sizes.iter().sum::<u64>());
        let text = std::fs::read_to_string(&cue).unwrap();
        assert!(text.contains("CATALOG 4006381333931"), "{text}");
        assert!(text.contains("TITLE \"Album 'X'\""), "{text}");
        assert!(text.contains("CDTEXTFILE \"album.cdt\""), "{text}");
        assert!(text.contains("TRACK 02 AUDIO"), "{text}");
        assert!(text.contains("ISRC CHABC2500001"), "{text}");
        assert!(text.contains("INDEX 01 00:05:00"), "{text}");
        assert!(text.contains("FLAGS DCP"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn album_defaults_from_tags() {
        let mut a = AudioInfo::assumed(Path::new("01 - One.mp3"), 100.0);
        a.album = "Summer".into();
        a.artist = "Band A".into();
        let mut b = a.clone();
        b.artist = "Band B".into();
        b.album = "summer".into();
        let al = album_from_infos(&[a.clone(), b]);
        assert_eq!(al.text.title, "Summer");
        assert_eq!(al.text.performer, "Various Artists");
        assert_eq!(album_from_infos(&[a.clone()]).text.performer, "Band A");
        let t = track_from_info(&a, 2.0);
        assert_eq!(t.text.title, "One");
        assert_eq!(t.text.performer, "Band A");
    }

    #[test]
    fn msf_format() {
        assert_eq!(msf(0), "00:00:00");
        assert_eq!(msf(75 * 61 + 3), "01:01:03");
    }
}
