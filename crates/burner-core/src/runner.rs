use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};

use crate::command::PlannedCommand;
use crate::{Error, Result};

/// How many trailing output lines are kept for error messages.
const TAIL_LINES: usize = 25;

/// Executes planned commands (or only reports them in dry-run mode).
///
/// Tool output is captured, not shown: on success it is discarded, on
/// failure its last lines become part of the error.
pub struct Runner {
    pub dry_run: bool,
}

impl Runner {
    pub fn new(dry_run: bool) -> Self {
        Self { dry_run }
    }

    /// Run one command. `on_progress(fraction)` is called for commands that
    /// report ffmpeg progress. No-op in dry-run mode.
    pub fn run(&self, step: &PlannedCommand, on_progress: &mut dyn FnMut(f64)) -> Result<()> {
        if self.dry_run {
            return Ok(());
        }
        let mut child = Command::new(&step.program)
            .args(&step.args)
            .envs(step.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        // stderr is drained on its own thread so neither pipe can block.
        let stderr = child.stderr.take().expect("piped stderr");
        let err_thread = std::thread::spawn(move || tail_of(stderr));

        let stdout = child.stdout.take().expect("piped stdout");
        let mut out_tail = VecDeque::new();
        for line in BufReader::new(stdout).lines() {
            let line = line?;
            if let Some(total) = step.progress_duration_s {
                if let Some(f) = parse_ffmpeg_progress(&line, total) {
                    on_progress(f);
                    continue;
                }
                if line.contains('=') {
                    continue; // other -progress keys
                }
            }
            push_tail(&mut out_tail, line);
        }
        let status = child.wait()?;
        let err_tail = err_thread.join().unwrap_or_default();

        if !status.success() {
            let mut output: Vec<String> = out_tail.into_iter().collect();
            output.extend(err_tail);
            return Err(Error::CommandFailed {
                program: program_name(step),
                code: status.code(),
                output: output.join("\n"),
            });
        }
        if step.progress_duration_s.is_some() {
            on_progress(1.0);
        }
        Ok(())
    }

    /// Run a read-only command (e.g. ffprobe) and return its stdout.
    /// Executed even in dry-run mode, since it changes nothing.
    pub fn capture(&self, step: &PlannedCommand) -> Result<String> {
        let out = self.capture_bytes(step)?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// Run a command and return its raw stdout (e.g. an image from ffmpeg).
    pub fn capture_bytes(&self, step: &PlannedCommand) -> Result<Vec<u8>> {
        let mut cmd = Command::new(&step.program);
        cmd.args(&step.args)
            .envs(step.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null());
        #[cfg(windows)]
        {
            // No console window flashing up when called from the GUI.
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = cmd.output()?;
        if !out.status.success() {
            return Err(Error::CommandFailed {
                program: program_name(step),
                code: out.status.code(),
                output: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            });
        }
        Ok(out.stdout)
    }
}

/// `out_time_us=12345678` → fraction of `total_s`. ffmpeg also writes
/// `out_time_ms` (which, despite its name, is in microseconds as well).
pub fn parse_ffmpeg_progress(line: &str, total_s: f64) -> Option<f64> {
    let (key, value) = line.split_once('=')?;
    match key.trim() {
        "out_time_us" | "out_time_ms" => {
            let us: f64 = value.trim().parse().ok()?;
            if total_s <= 0.0 || us < 0.0 {
                return Some(0.0);
            }
            Some((us / 1e6 / total_s).clamp(0.0, 1.0))
        }
        "progress" if value.trim() == "end" => Some(1.0),
        _ => None,
    }
}

fn program_name(step: &PlannedCommand) -> String {
    step.program
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| step.program.display().to_string())
}

fn tail_of(r: impl Read) -> Vec<String> {
    let mut tail = VecDeque::new();
    for line in BufReader::new(r).lines().map_while(std::result::Result::ok) {
        push_tail(&mut tail, line);
    }
    tail.into_iter().collect()
}

fn push_tail(tail: &mut VecDeque<String>, line: String) {
    // dvdauthor prints a STAT line per VOBU – useless in an error report.
    if line.trim().is_empty() || line.starts_with("STAT:") {
        return;
    }
    if tail.len() == TAIL_LINES {
        tail.pop_front();
    }
    tail.push_back(line);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffmpeg_progress_lines() {
        assert_eq!(
            parse_ffmpeg_progress("out_time_us=30000000", 60.0),
            Some(0.5)
        );
        assert_eq!(
            parse_ffmpeg_progress("out_time_ms=90000000", 60.0),
            Some(1.0)
        );
        assert_eq!(parse_ffmpeg_progress("out_time_us=N/A", 60.0), None);
        assert_eq!(parse_ffmpeg_progress("progress=end", 60.0), Some(1.0));
        assert_eq!(parse_ffmpeg_progress("progress=continue", 60.0), None);
        assert_eq!(parse_ffmpeg_progress("frame=12", 60.0), None);
        assert_eq!(parse_ffmpeg_progress("out_time_us=-5", 60.0), Some(0.0));
    }
}
