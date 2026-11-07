use std::fmt;
use std::path::PathBuf;

/// A single external process invocation, planned but not yet executed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCommand {
    /// Human readable step description (shown in progress UI / dry run).
    pub description: String,
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl PlannedCommand {
    pub fn new(description: impl Into<String>, program: impl Into<PathBuf>) -> Self {
        Self {
            description: description.into(),
            program: program.into(),
            args: Vec::new(),
        }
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
}

impl fmt::Display for PlannedCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.program.display())?;
        for a in &self.args {
            if a.contains(' ') {
                write!(f, " \"{a}\"")?;
            } else {
                write!(f, " {a}")?;
            }
        }
        Ok(())
    }
}
