//! Prints the pages of a PDF on Windows with exact measures.
//!
//! [`plan`] decides where each page goes on the paper, and both the preview and the printer use
//! its answer, so what is seen is what comes out. Text and lines are sent as such, not as images.

mod layout;
#[cfg(windows)]
mod win;

pub use layout::{Layout, Orientation, Place, Sheet, Sizing, plan};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Printer {
    pub name: String,
    pub is_default: bool,
}

/// Sizes in millimeters, upright.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Paper {
    pub id: i16,
    pub name: String,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sides {
    #[default]
    One,
    LongEdge,
    ShortEdge,
}

/// What a printer can do and how it is set up now.
#[derive(Debug, Clone, Serialize)]
pub struct PrinterSetup {
    pub papers: Vec<Paper>,
    pub paper: i16,
    pub has_color: bool,
    pub color: bool,
    pub has_two_sides: bool,
    pub sides: Sides,
    pub copies: u32,
    pub max_copies: u32,
    /// Strips where the printer cannot print, in millimeters: left, top, right and bottom.
    pub margins: [f32; 4],
    /// Settings of the printer itself (tray, quality…), to give back in [`Job`].
    pub settings: Vec<u8>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Job {
    pub printer: String,
    pub paper: i16,
    pub color: bool,
    pub sides: Sides,
    pub copies: u32,
    #[serde(default)]
    pub settings: Vec<u8>,
    /// Name shown in the queue of the printer
    pub title: String,
}

#[cfg(windows)]
pub use win::{page_sizes, print, print_to_file, printer_setup, printers, settings_dialog};

#[cfg(not(windows))]
mod other {
    use super::*;
    use std::path::Path;

    const ONLY_WINDOWS: &str = "Printing needs Windows";

    pub fn printers() -> Result<Vec<Printer>, String> {
        Err(ONLY_WINDOWS.into())
    }
    pub fn printer_setup(_: &str, _: Option<i16>, _: &[u8]) -> Result<PrinterSetup, String> {
        Err(ONLY_WINDOWS.into())
    }
    pub fn settings_dialog(_: &str, _: &[u8], _: isize) -> Result<Option<Vec<u8>>, String> {
        Err(ONLY_WINDOWS.into())
    }
    pub fn page_sizes(_: &Path) -> Result<Vec<(f32, f32)>, String> {
        Err(ONLY_WINDOWS.into())
    }
    pub fn print(_: &Path, _: &[Sheet], _: &Job) -> Result<(), String> {
        Err(ONLY_WINDOWS.into())
    }
}
#[cfg(not(windows))]
pub use other::{page_sizes, print, printer_setup, printers, settings_dialog};
