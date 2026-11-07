use std::path::PathBuf;

/// Physical medium the job targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaSize {
    Cd700,
    Dvd5,
    Dvd9,
    Bd25,
    Bd50,
}

impl MediaSize {
    /// Usable capacity in bytes (approximate, conservative).
    pub fn capacity_bytes(self) -> u64 {
        match self {
            MediaSize::Cd700 => 703_000_000,
            MediaSize::Dvd5 => 4_700_000_000,
            MediaSize::Dvd9 => 8_540_000_000,
            MediaSize::Bd25 => 25_025_000_000,
            MediaSize::Bd50 => 50_050_000_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectRatio {
    FourThree,
    SixteenNine,
}

impl AspectRatio {
    pub fn as_ffmpeg(self) -> &'static str {
        match self {
            AspectRatio::FourThree => "4:3",
            AspectRatio::SixteenNine => "16:9",
        }
    }

    /// Display aspect ratio as a number.
    pub fn value(self) -> f64 {
        match self {
            AspectRatio::FourThree => 4.0 / 3.0,
            AspectRatio::SixteenNine => 16.0 / 9.0,
        }
    }

    /// Pixel aspect ratio of a 720×576 PAL frame with this DAR.
    pub fn pal_sar(self) -> &'static str {
        match self {
            AspectRatio::FourThree => "16/15",
            AspectRatio::SixteenNine => "64/45",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscKind {
    /// Plain data disc (ISO 9660 + Joliet / UDF).
    Data { label: String },
    /// DVD-Video (PAL) for TV players: autoplay, or a simple menu.
    DvdVideo {
        title: String,
        aspect: AspectRatio,
        /// Chapter interval in minutes (0 = no chapters).
        chapter_minutes: u32,
        /// `None`: no menu, the disc starts playing all titles.
        menu: Option<DvdMenu>,
    },
    /// Blu-ray (BDMV) for standalone BD players, no menu, autoplay.
    BluRay {
        title: String,
        /// Chapter interval in minutes (0 = chapters only at title starts).
        chapter_minutes: u32,
    },
}

/// Simple DVD menu (see [`crate::menu`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DvdMenu {
    /// Background image (any format ffmpeg reads); `None` = built-in gradient.
    pub background: Option<PathBuf>,
    /// Button texts per title; missing entries use the file name.
    pub names: Vec<String>,
    /// Design id (see [`crate::menu_theme::THEMES`]); unknown = classic.
    pub theme: String,
}

/// A complete burn job: what to make, from which inputs, where to.
#[derive(Debug, Clone)]
pub struct DiscJob {
    pub kind: DiscKind,
    pub media: MediaSize,
    pub inputs: Vec<PathBuf>,
    /// Working directory for intermediate files.
    pub work_dir: PathBuf,
    /// Resulting image file.
    pub image: PathBuf,
}
