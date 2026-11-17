//! Core library for DVDBurnie.
//!
//! The library never spawns processes directly from business logic. Pipelines
//! produce [`command::PlannedCommand`]s which a [`runner::Runner`] executes (or
//! prints, in dry-run mode).

pub mod audio_cd;
pub mod bluray;
pub mod burn;
pub mod capacity;
pub mod cdtext;
pub mod command;
pub mod disk;
pub mod error;
pub mod image;
#[cfg(windows)]
mod imapi2;
pub mod inputs;
pub mod job;
pub mod menu;
pub mod menu_theme;
pub mod pipeline;
pub mod probe;
pub mod runner;
pub mod tools;

pub use error::{Error, Result};
