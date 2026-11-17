//! Bitrate / capacity calculations.

use crate::job::MediaSize;

/// Peak video bitrate (`-maxrate`) for DVD-Video, kbit/s. Together with
/// audio this stays below the 10.08 Mbit/s DVD mux limit.
pub const DVD_MAX_VIDEO_KBPS: u32 = 9_000;
/// Highest *average* video bitrate we ask for. Must stay below the peak,
/// otherwise the encoder has no headroom ("impossible bitrate constraints").
pub const DVD_MAX_AVG_VIDEO_KBPS: u32 = 8_000;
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
        return Some(DVD_MAX_AVG_VIDEO_KBPS);
    }
    let usable_bits = media.capacity_bytes() as f64 * (1.0 - OVERHEAD) * 8.0;
    let total_kbps = usable_bits / total_seconds / 1000.0;
    let video = total_kbps - DVD_AUDIO_KBPS as f64;
    if video < DVD_MIN_VIDEO_KBPS as f64 {
        return None;
    }
    Some((video as u32).min(DVD_MAX_AVG_VIDEO_KBPS))
}

/// Size the content would need at the minimum acceptable bitrate.
pub fn dvd_min_size_bytes(total_seconds: f64) -> u64 {
    let kbps = (DVD_MIN_VIDEO_KBPS + DVD_AUDIO_KBPS) as f64;
    (total_seconds * kbps * 1000.0 / 8.0 / (1.0 - OVERHEAD)) as u64
}

/// Expected picture quality for a DVD video bitrate (German UI text).
pub fn dvd_quality_hint(video_kbps: u32) -> &'static str {
    match video_kbps {
        6_000.. => "very good",
        4_500..=5_999 => "good",
        3_000..=4_499 => "fair – artefacts possible with a lot of motion",
        _ => "poor – DVD-9 or two discs recommended",
    }
}

/// Blu-ray: peak video bitrate (`-maxrate`), kbit/s. Far below the 40 Mbit/s
/// BD limit so that every player keeps up.
pub const BD_MAX_VIDEO_KBPS: u32 = 30_000;
/// Highest average video bitrate for Blu-ray (H.264 1080, visually lossless
/// for camera footage).
pub const BD_MAX_AVG_VIDEO_KBPS: u32 = 18_000;
/// Minimum sensible Blu-ray video bitrate.
pub const BD_MIN_VIDEO_KBPS: u32 = 4_000;
/// AC3 stereo audio bitrate used for Blu-ray, kbit/s.
pub const BD_AUDIO_KBPS: u32 = 320;
/// M2TS packetisation + filesystem overhead is larger than on DVD.
const BD_OVERHEAD: f64 = 0.08;

/// Video bitrate (kbit/s) so that `total_seconds` fit on a Blu-ray `media`.
pub fn bluray_video_bitrate_kbps(total_seconds: f64, media: MediaSize) -> Option<u32> {
    if total_seconds <= 0.0 {
        return Some(BD_MAX_AVG_VIDEO_KBPS);
    }
    let usable_bits = media.capacity_bytes() as f64 * (1.0 - BD_OVERHEAD) * 8.0;
    let video = usable_bits / total_seconds / 1000.0 - BD_AUDIO_KBPS as f64;
    if video < BD_MIN_VIDEO_KBPS as f64 {
        return None;
    }
    Some((video as u32).min(BD_MAX_AVG_VIDEO_KBPS))
}

/// Expected picture quality for a Blu-ray video bitrate (German UI text).
pub fn bluray_quality_hint(video_kbps: u32) -> &'static str {
    match video_kbps {
        14_000.. => "very good",
        9_000..=13_999 => "good",
        6_000..=8_999 => "fair – artefacts possible with a lot of motion",
        _ => "poor – BD-50 or two discs recommended",
    }
}

/// Capacity check for a Blu-ray, analogous to [`dvd_estimate`].
pub fn bluray_estimate(total_s: f64, media: MediaSize) -> DvdEstimate {
    let cap = media.capacity_bytes() as f64;
    let video_kbps = bluray_video_bitrate_kbps(total_s, media);
    let (used_fraction, quality) = match video_kbps {
        Some(v) => {
            let bytes = total_s * (v + BD_AUDIO_KBPS) as f64 * 1000.0 / 8.0 / (1.0 - BD_OVERHEAD);
            (bytes / cap, bluray_quality_hint(v))
        }
        None => {
            let kbps = (BD_MIN_VIDEO_KBPS + BD_AUDIO_KBPS) as f64;
            (
                total_s * kbps * 1000.0 / 8.0 / (1.0 - BD_OVERHEAD) / cap,
                "does not fit",
            )
        }
    };
    DvdEstimate {
        total_s,
        video_kbps,
        used_fraction,
        quality,
    }
}

/// Capacity check for a video DVD, for live display while titles are added.
#[derive(Debug, Clone, PartialEq)]
pub struct DvdEstimate {
    pub total_s: f64,
    /// Average video bitrate that will be used, `None` if it does not fit.
    pub video_kbps: Option<u32>,
    /// Estimated share of the medium used (> 1.0 if it does not fit, then
    /// computed at the minimum bitrate).
    pub used_fraction: f64,
    pub quality: &'static str,
}

impl DvdEstimate {
    pub fn fits(&self) -> bool {
        self.video_kbps.is_some()
    }
}

pub fn dvd_estimate(total_s: f64, media: MediaSize) -> DvdEstimate {
    let cap = media.capacity_bytes() as f64;
    let video_kbps = dvd_video_bitrate_kbps(total_s, media);
    let (used_fraction, quality) = match video_kbps {
        Some(v) => {
            let bytes = total_s * (v + DVD_AUDIO_KBPS) as f64 * 1000.0 / 8.0 / (1.0 - OVERHEAD);
            (bytes / cap, dvd_quality_hint(v))
        }
        None => (dvd_min_size_bytes(total_s) as f64 / cap, "does not fit"),
    };
    DvdEstimate {
        total_s,
        video_kbps,
        used_fraction,
        quality,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_size_matches_rejection_limit() {
        // Whatever needs more than the medium at minimum rate is rejected.
        let secs = 4.0 * 3600.0;
        let fits = dvd_video_bitrate_kbps(secs, MediaSize::Dvd5).is_some();
        assert_eq!(
            fits,
            dvd_min_size_bytes(secs) <= MediaSize::Dvd5.capacity_bytes()
        );
    }

    #[test]
    fn short_video_gets_max_bitrate() {
        assert_eq!(
            dvd_video_bitrate_kbps(30.0 * 60.0, MediaSize::Dvd5),
            Some(DVD_MAX_AVG_VIDEO_KBPS)
        );
    }

    #[test]
    fn two_hours_on_dvd5_is_reduced() {
        let kbps = dvd_video_bitrate_kbps(2.0 * 3600.0, MediaSize::Dvd5).unwrap();
        assert!(kbps > 4_000 && kbps < 5_000, "got {kbps}");
    }

    #[test]
    fn estimate_fills_dvd_for_long_content() {
        let e = dvd_estimate(2.0 * 3600.0, MediaSize::Dvd5);
        assert!(e.fits());
        assert!(e.used_fraction > 0.95 && e.used_fraction <= 1.0, "{e:?}");
        let short = dvd_estimate(600.0, MediaSize::Dvd5);
        assert!(short.used_fraction < 0.2);
        assert_eq!(short.quality, "very good");
        let long = dvd_estimate(8.0 * 3600.0, MediaSize::Dvd5);
        assert!(!long.fits() && long.used_fraction > 1.0);
    }

    #[test]
    fn bluray_bitrates() {
        // Two hours on BD-25: well above DVD quality.
        let kbps = bluray_video_bitrate_kbps(2.0 * 3600.0, MediaSize::Bd25).unwrap();
        assert!(kbps > 20_000 || kbps == BD_MAX_AVG_VIDEO_KBPS, "{kbps}");
        let six = bluray_video_bitrate_kbps(6.0 * 3600.0, MediaSize::Bd25).unwrap();
        assert!((7_000..10_000).contains(&six), "{six}");
        assert_eq!(
            bluray_video_bitrate_kbps(20.0 * 3600.0, MediaSize::Bd25),
            None
        );
        let e = bluray_estimate(6.0 * 3600.0, MediaSize::Bd25);
        assert!(
            e.fits() && e.used_fraction > 0.95 && e.used_fraction <= 1.0,
            "{e:?}"
        );
    }

    #[test]
    fn eight_hours_does_not_fit() {
        assert_eq!(dvd_video_bitrate_kbps(8.0 * 3600.0, MediaSize::Dvd5), None);
    }
}
