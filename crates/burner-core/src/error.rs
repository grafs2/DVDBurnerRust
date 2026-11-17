use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("required tool not found: {0} (run `burner doctor`)")]
    ToolMissing(&'static str),

    #[error("input file not found: {0}")]
    InputMissing(PathBuf),

    #[error("not a video file (no video stream): {0}")]
    NotAVideo(PathBuf),

    #[error("not an audio file (no audio stream): {0}")]
    NotAudio(PathBuf),

    #[error("{0}")]
    InvalidInput(String),

    #[error(
        "content does not fit: needs {}:{:02} min, disc holds {}:{:02} min",
        needed_s / 60, needed_s % 60, capacity_s / 60, capacity_s % 60
    )]
    DoesNotFitTime { needed_s: u64, capacity_s: u64 },

    #[error("video analysis failed: {0}")]
    ProbeFailed(String),

    #[error("no files match {0}")]
    NoMatch(String),

    #[error("no input given")]
    NoInput,

    #[error("content does not fit: needs {needed_mb} MB, medium holds {capacity_mb} MB")]
    DoesNotFit { needed_mb: u64, capacity_mb: u64 },

    #[error(
        "{program} failed (exit code {})\n{output}",
        code.map_or_else(|| "?".to_string(), |c| c.to_string())
    )]
    CommandFailed {
        program: String,
        code: Option<i32>,
        /// Last lines the tool printed.
        output: String,
    },

    #[error("burning backend not implemented yet: {0}")]
    NotImplemented(&'static str),

    #[error("drive not found: {0} (run `burner drives`)")]
    DriveNotFound(String),

    #[error("no medium in drive")]
    NoMedia,

    #[error("medium cannot be written: {0}")]
    MediaNotWritable(String),

    #[error("medium is not blank ({0}); erase it first with `burner erase`")]
    MediaNotBlank(String),

    /// Error from an operating system API (e.g. IMAPI2 HRESULT).
    #[error("{0}")]
    Platform(String),

    #[error("not enough disk space on {path}: needs {needed_mb} MB, {free_mb} MB free")]
    NoSpace {
        path: String,
        needed_mb: u64,
        free_mb: u64,
    },

    #[error("cancelled")]
    Cancelled,

    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
