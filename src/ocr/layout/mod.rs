//! From a page to its text lines: erase the diagrams, deskew, split the columns and find the lines.
//!
//! All distances are fractions of the resolution, in dots per inch.

mod clean;
mod columns;
mod lines;
mod skew;

use crate::ocr::boards::{Board, erase_boards, find_boards};
use crate::ocr::imaging::{Components, Gray, rotate};
use crate::ocr::page::{Area, Side};

pub use clean::{clean, flatten, ink_threshold};
pub use columns::regions;
pub use lines::{keep_sign_bars, lines_in};
pub use skew::skew_angle;

/// The resolution in which the pages are read.
pub const DPI: f64 = 300.0;

/// Where everything is on a page.
#[derive(Clone, Debug)]
pub struct PageLayout {
    /// The page as printed, deskewed.
    pub raw: Gray,
    /// Only the text, on white paper.
    pub clean: Gray,
    /// The lines of text, in reading order.
    pub lines: Vec<Area>,
    /// The diagrams.
    pub boards: Vec<Board>,
    /// The side to move printed beside each diagram.
    pub to_move: Vec<Option<Side>>,
}

/// Finds the diagrams and the text lines of a page.
pub fn analyse(page: Gray, dpi: f64) -> PageLayout {
    let mut raw = page;
    let mut flat = flatten(&raw, dpi);
    let angle = skew_angle(&clean(&flat, dpi));
    if angle != 0.0 {
        raw = rotate(&raw, angle);
        flat = flatten(&raw, dpi);
    }
    let boards = find_boards(&raw, dpi);
    let to_move = erase_boards(&mut flat, &boards);
    let clean = clean(&flat, dpi);

    let marks = Components::of(&clean, ink_threshold(&clean));
    let speck = 0.008 * dpi;
    let ink = columns::Ink::of(&clean, &marks, speck);
    let mut lines = Vec::new();
    for region in regions(&ink, dpi) {
        lines.extend(lines_in(&ink, region, dpi));
    }
    let lines = keep_sign_bars(lines, &marks, dpi);
    PageLayout { raw, clean, lines, boards, to_move }
}
