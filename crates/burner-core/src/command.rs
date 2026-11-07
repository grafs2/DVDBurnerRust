use std::fmt;
use std::path::PathBuf;

/// A single external process invocation, planned but not yet executed.
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedCommand {
    /// Human readable step description (shown in progress UI / dry run).
    pub description: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Extra environment variables for this process.
    pub env: Vec<(String, String)>,
    /// Expected media duration if the command reports ffmpeg-style progress
    /// (`-progress pipe:1`) on stdout.
    pub progress_duration_s: Option<f64>,
    /// The command prints `NN.N% complete` lines (tsMuxeR).
    pub percent_progress: bool,
    /// Feed this file to stdin (e.g. spumux reads the MPEG from stdin).
    pub stdin_file: Option<PathBuf>,
    /// Write stdout to this file instead of capturing it.
    pub stdout_file: Option<PathBuf>,
}

impl PlannedCommand {
    pub fn new(description: impl Into<String>, program: impl Into<PathBuf>) -> Self {
        Self {
            description: description.into(),
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
            progress_duration_s: None,
            percent_progress: false,
            stdin_file: None,
            stdout_file: None,
        }
    }

    /// Redirect stdin from `input` and stdout to `output`.
    pub fn with_redirect(mut self, input: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        self.stdin_file = Some(input.into());
        self.stdout_file = Some(output.into());
        self
    }

    /// Mark this command as printing `NN.N% complete` progress lines.
    pub fn with_percent_progress(mut self) -> Self {
        self.percent_progress = true;
        self
    }

    /// Mark this command as reporting ffmpeg progress for `duration_s` seconds.
    pub fn with_progress(mut self, duration_s: f64) -> Self {
        self.progress_duration_s = Some(duration_s);
        self
    }

    pub fn arg(mut self, a: impl Into<String>) -> Self {
        self.args.push(a.into());
        self
    }

    pub fn args<I, S>(mut self, it: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(it.into_iter().map(Into::into));
        self
    }

    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }
}

impl fmt::Display for PlannedCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (k, v) in &self.env {
            write!(f, "{k}={v} ")?;
        }
        write!(f, "{}", self.program.display())?;
        for a in &self.args {
            if a.contains(' ') {
                write!(f, " \"{a}\"")?;
            } else {
                write!(f, " {a}")?;
            }
        }
        if let Some(p) = &self.stdin_file {
            write!(f, " < \"{}\"", p.display())?;
        }
        if let Some(p) = &self.stdout_file {
            write!(f, " > \"{}\"", p.display())?;
        }
        Ok(())
    }
}
