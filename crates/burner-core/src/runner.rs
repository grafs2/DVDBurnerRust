use std::process::{Command, Stdio};

use crate::command::PlannedCommand;
use crate::{Error, Result};

/// Executes planned commands (or only reports them in dry-run mode).
pub struct Runner {
    pub dry_run: bool,
}

impl Runner {
    pub fn new(dry_run: bool) -> Self {
        Self { dry_run }
    }

    /// Run one command, inheriting stdout/stderr. No-op in dry-run mode.
    pub fn run(&self, step: &PlannedCommand) -> Result<()> {
        if self.dry_run {
            return Ok(());
        }
        // TODO(roadmap 6): parse progress (ffmpeg `-progress pipe:1`).
        let status = Command::new(&step.program)
            .args(&step.args)
            .envs(step.env.iter().map(|(k, v)| (k, v)))
            .status()?;
        if !status.success() {
            return Err(Error::CommandFailed {
                program: step.program.display().to_string(),
                code: status.code(),
            });
        }
        Ok(())
    }

    /// Run a read-only command (e.g. ffprobe) and return its stdout.
    /// Executed even in dry-run mode, since it changes nothing.
    pub fn capture(&self, step: &PlannedCommand) -> Result<String> {
        let out = Command::new(&step.program)
            .args(&step.args)
            .stdin(Stdio::null())
            .output()?;
        if !out.status.success() {
            return Err(Error::CommandFailed {
                program: format!(
                    "{} ({})",
                    step.program.display(),
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
                code: out.status.code(),
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}
