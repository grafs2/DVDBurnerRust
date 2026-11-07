use std::process::Command;

use crate::command::PlannedCommand;
use crate::{Error, Result};

/// Executes planned commands sequentially.
pub struct Runner {
    pub dry_run: bool,
}

impl Runner {
    pub fn new(dry_run: bool) -> Self {
        Self { dry_run }
    }

    /// Run all steps; `on_step(index, total, step)` is called before each step.
    pub fn run_all(
        &self,
        steps: &[PlannedCommand],
        mut on_step: impl FnMut(usize, usize, &PlannedCommand),
    ) -> Result<()> {
        for (i, step) in steps.iter().enumerate() {
            on_step(i + 1, steps.len(), step);
            if self.dry_run {
                continue;
            }
            // TODO(roadmap 6): capture stderr and parse progress (ffmpeg `-progress pipe:1`).
            let status = Command::new(&step.program).args(&step.args).status()?;
            if !status.success() {
                return Err(Error::CommandFailed {
                    program: step.program.display().to_string(),
                    code: status.code(),
                });
            }
        }
        Ok(())
    }
}
