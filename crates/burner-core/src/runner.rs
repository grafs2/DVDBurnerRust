use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
    /// Set to `true` (e.g. from a GUI "cancel" button) to stop the running
    /// command; [`Runner::run`] then returns [`Error::Cancelled`].
    pub cancel: Option<Arc<AtomicBool>>,
}

impl Runner {
    pub fn new(dry_run: bool) -> Self {
        Self {
            dry_run,
            cancel: None,
        }
    }

    pub fn with_cancel(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancel = Some(flag);
        self
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::Relaxed))
    }

    /// `Err(Cancelled)` if cancellation was requested.
    pub fn check_cancel(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Run one command. `on_progress(fraction)` is called for commands that
    /// report ffmpeg progress. No-op in dry-run mode.
    pub fn run(&self, step: &PlannedCommand, on_progress: &mut dyn FnMut(f64)) -> Result<()> {
        if self.dry_run {
            return Ok(());
        }
        self.check_cancel()?;
        let mut cmd = command(step);
        if let Some(input) = &step.stdin_file {
            cmd.stdin(std::fs::File::open(input)?);
        }
        let stdout_target = match &step.stdout_file {
            Some(out) => Stdio::from(std::fs::File::create(out)?),
            None => Stdio::piped(),
        };
        let mut child = cmd.stdout(stdout_target).stderr(Stdio::piped()).spawn()?;

        // stderr is drained on its own thread so neither pipe can block.
        let stderr = child.stderr.take().expect("piped stderr");
        let err_thread = std::thread::spawn(move || tail_of(stderr));

        let stdout = child.stdout.take();
        let child = Arc::new(Mutex::new(child));
        let watcher = self
            .cancel
            .clone()
            .map(|flag| spawn_killer(flag, Arc::clone(&child)));
        let mut out_tail = VecDeque::new();
        for line in stdout.into_iter().flat_map(lossy_lines) {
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
            if step.percent_progress {
                if let Some(f) = parse_percent_progress(&line) {
                    on_progress(f);
                    continue;
                }
            }
            push_tail(&mut out_tail, line);
        }
        let status = lock(&child).wait()?;
        if let Some(w) = watcher {
            let _ = w.join();
        }
        let err_tail = err_thread.join().unwrap_or_default();
        self.check_cancel()?;

        if !status.success() {
            let mut output: Vec<String> = out_tail.into_iter().collect();
            output.extend(err_tail);
            return Err(Error::CommandFailed {
                program: program_name(step),
                code: status.code(),
                output: output.join("\n"),
            });
        }
        if step.progress_duration_s.is_some() || step.percent_progress {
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
        let out = command(step).output()?;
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

/// `Muxing 12.3% complete` → 0.123 (tsMuxeR style).
pub fn parse_percent_progress(line: &str) -> Option<f64> {
    let idx = line.find("% complete")?;
    let num = line[..idx].rsplit(|c: char| c.is_whitespace()).next()?;
    let pct: f64 = num.trim().parse().ok()?;
    Some((pct / 100.0).clamp(0.0, 1.0))
}

fn command(step: &PlannedCommand) -> Command {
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
    cmd
}

fn lock(child: &Mutex<Child>) -> std::sync::MutexGuard<'_, Child> {
    child.lock().unwrap_or_else(|e| e.into_inner())
}

/// Kills `child` as soon as `flag` is set; ends when the child has exited.
fn spawn_killer(flag: Arc<AtomicBool>, child: Arc<Mutex<Child>>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || loop {
        {
            let mut c = lock(&child);
            if !matches!(c.try_wait(), Ok(None)) {
                return; // exited (or cannot be queried)
            }
            if flag.load(Ordering::Relaxed) {
                let _ = c.kill();
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    })
}

fn program_name(step: &PlannedCommand) -> String {
    step.program
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| step.program.display().to_string())
}

/// Lines of a tool's output. Tools may print in the console code page
/// (e.g. CP850 on German Windows), so invalid UTF-8 is replaced, not fatal.
fn lossy_lines(r: impl Read) -> impl Iterator<Item = std::io::Result<String>> {
    let mut reader = BufReader::new(r);
    std::iter::from_fn(move || {
        let mut buf = Vec::new();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) => None,
            Ok(_) => {
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                Some(Ok(String::from_utf8_lossy(&buf).into_owned()))
            }
            Err(e) => Some(Err(e)),
        }
    })
}

fn tail_of(r: impl Read) -> Vec<String> {
    let mut tail = VecDeque::new();
    for line in lossy_lines(r).map_while(std::result::Result::ok) {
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
    fn percent_progress_lines() {
        assert_eq!(parse_percent_progress("12.5% complete"), Some(0.125));
        assert_eq!(parse_percent_progress("Muxing: 100.0% complete"), Some(1.0));
        assert_eq!(parse_percent_progress("Processed 120 video frames"), None);
    }

    #[test]
    fn cancel_kills_running_command() {
        let step = if cfg!(windows) {
            PlannedCommand::new("wait", "ping").args(["-n", "30", "127.0.0.1"])
        } else {
            PlannedCommand::new("wait", "sleep").arg("30")
        };
        let flag = Arc::new(AtomicBool::new(false));
        let runner = Runner::new(false).with_cancel(Arc::clone(&flag));
        let f = Arc::clone(&flag);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            f.store(true, Ordering::Relaxed);
        });
        let start = std::time::Instant::now();
        let r = runner.run(&step, &mut |_| {});
        assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
        assert!(start.elapsed() < Duration::from_secs(10));
        // A cancelled runner refuses to start further commands.
        assert!(matches!(
            runner.run(&step, &mut |_| {}),
            Err(Error::Cancelled)
        ));
    }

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
