//! Single-line progress bar for the terminal.

use std::io::{IsTerminal, Write};
use std::time::Instant;

const WIDTH: usize = 30;

pub struct Bar {
    start: Instant,
    open: bool,
    last: Option<(u32, String)>,
    color: bool,
}

impl Bar {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            open: false,
            last: None,
            color: std::io::stdout().is_terminal(),
        }
    }

    /// End the current bar (if any) and start timing a new one.
    pub fn restart(&mut self) {
        self.finish();
        self.start = Instant::now();
        self.last = None;
    }

    /// Draw `fraction` (0–1) with an optional suffix. Redraws only on change.
    pub fn draw(&mut self, fraction: f64, suffix: &str) {
        let fraction = fraction.clamp(0.0, 1.0);
        let pct = (fraction * 100.0).floor() as u32;
        // In a terminal redraw on any change; when redirected (logs) only
        // every 10 % so the file does not fill up with carriage returns.
        let unchanged = self.last.as_ref().is_some_and(|(p, s)| {
            if self.color {
                *p == pct && s == suffix
            } else {
                *p / 10 == pct / 10 && pct != 100
            }
        });
        if unchanged {
            return;
        }
        self.last = Some((pct, suffix.to_string()));
        let filled = (fraction * WIDTH as f64).round() as usize;
        let (on, off) = ("█".repeat(filled), "░".repeat(WIDTH - filled));
        let bar = if self.color {
            // hot pink → dim violet, the synthwave palette of the GUI
            format!("\x1b[38;2;255;46;151m{on}\x1b[38;2;74;48;109m{off}\x1b[0m")
        } else {
            format!("{on}{off}")
        };
        let clear = if self.color { "\x1b[K" } else { "" };
        print!("\r      {bar} {pct:3} %  {suffix}{clear}");
        let _ = std::io::stdout().flush();
        self.open = true;
    }

    /// Remaining time estimated from elapsed time and progress.
    pub fn eta(&self, fraction: f64) -> String {
        if fraction < 0.02 {
            return String::new();
        }
        let elapsed = self.start.elapsed().as_secs_f64();
        let rest = elapsed / fraction * (1.0 - fraction);
        format!("noch {}", mmss(rest as u64))
    }

    pub fn finish(&mut self) {
        if self.open {
            println!();
            self.open = false;
        }
    }
}

pub fn mmss(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}
