//! What is read on one page.

pub use crate::book::Side;
use serde::{Deserialize, Serialize};

/// Left, top, right and bottom, in pixels.
pub type Area = [i32; 4];

/// A word of a line and the thickness of its strokes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    /// The word as printed.
    pub text: String,
    /// Left edge.
    pub x0: i32,
    /// Right edge.
    pub x1: i32,
    /// Ink of its letters and digits.
    pub ink: f64,
    /// Length of their outline.
    pub edge: f64,
}

impl Word {
    /// Average thickness of the strokes, in pixels.
    pub fn stroke(&self) -> f64 {
        if self.edge == 0.0 { 0.0 } else { 2.0 * self.ink / self.edge }
    }
}

/// A line of text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// The text as printed.
    pub text: String,
    /// The one of the worst character, from 0 to 1.
    pub confidence: f64,
    /// Where it is on the page.
    pub area: Area,
    /// Its words.
    pub words: Vec<Word>,
    /// Height of capitals and digits, in pixels.
    pub size: f64,
}

/// A position printed on the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Diagram {
    /// The pieces, as in the first field of a FEN.
    pub placement: String,
    /// The side to move, when it is printed.
    pub to_move: Option<Side>,
    /// The one of the worst square, from 0 to 1.
    pub confidence: f64,
    /// Where the board is on the page.
    pub area: Area,
    /// What makes the position impossible in a game.
    pub warnings: Vec<String>,
}

/// A line or a diagram.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Item {
    /// A line of text.
    Line(Line),
    /// A position.
    Diagram(Diagram),
}

impl Item {
    /// Where it is on the page.
    pub fn area(&self) -> Area {
        match self {
            Self::Line(line) => line.area,
            Self::Diagram(diagram) => diagram.area,
        }
    }

    /// The line, if it is one.
    pub fn line(&self) -> Option<&Line> {
        match self {
            Self::Line(line) => Some(line),
            Self::Diagram(_) => None,
        }
    }
}

/// Everything on a page, in reading order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    /// Page of the PDF, from 1.
    pub number: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Lines and diagrams.
    pub items: Vec<Item>,
}

impl Page {
    /// The lines of the page.
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.items.iter().filter_map(Item::line)
    }
}
