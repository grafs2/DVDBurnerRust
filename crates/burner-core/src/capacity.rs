//! Bitrate / capacity calculations.

use crate::job::MediaSize;

/// Maximum total mux rate for DVD-Video (video + audio), kbit/s.
pub const DVD_MAX_VIDEO_KBPS: u32 = 9_000;
/// Minimum sensible DVD video bitrate before quality becomes unacceptable.
pub const DVD_MIN_VIDEO_KBPS: u32 = 2_000;
/// AC3 stereo audio bitrate used for DVD, kbit/s.
pub const DVD_AUDIO_KBPS: u32 = 192;
/// Reserve for filesystem, IFO/BUP files and mux overhead (fraction).
const OVERHEAD: f64 = 0.04;

/// Video bitrate (kbit/s) so that `total_seconds` of content fits on `media`.
///
/// Returns `None` if even the minimum bitrate would not fit.
pub fn dvd_video_bitrate_kbps(total_seconds: f64, media: MediaSize) -> Option<u32> {
    if total_seconds <= 0.0 {
        return Some(DVD_MAX_VIDEO_KBPS);
    }
    let usable_bits = media.capacity_bytes() as f64 * (1.0 - OVERHEAD) * 8.0;
    let total_kbps = usable_bits / total_seconds / 1000.0;
    let video = total_kbps - DVD_AUDIO_KBPS as f64;
    if video < DVD_MIN_VIDEO_KBPS as f64 {
        return None;
    }
    Some((video as u32).min(DVD_MAX_VIDEO_KBPS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_video_gets_max_bitrate() {
        assert_eq!(
            dvd_video_bitrate_kbps(30.0 * 60.0, MediaSize::Dvd5),
            Some(DVD_MAX_VIDEO_KBPS)
        );
    }

    #[test]
    fn two_hours_on_dvd5_is_reduced() {
        let kbps = dvd_video_bitrate_kbps(2.0 * 3600.0, MediaSize::Dvd5).unwrap();
        assert!(kbps > 4_000 && kbps < 5_000, "got {kbps}");
    }

    #[test]
    fn eight_hours_does_not_fit() {
        assert_eq!(dvd_video_bitrate_kbps(8.0 * 3600.0, MediaSize::Dvd5), None);
    }
}
