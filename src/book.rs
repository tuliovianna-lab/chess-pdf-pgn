//! What was read from the pages of a book, before it is turned into games.
//!
//! It can be kept as JSON, with the pages and the blocks of text and diagrams in reading order.

use std::fmt;

use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

use crate::markdown::to_markdown;

/// The version of the layout that this library reads and writes.
pub const FORMAT: u32 = 1;

/// A book, or some of its pages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Book {
    format: u32,
    /// Name and version of the program that read the book.
    #[serde(default)]
    pub generator: String,
    /// Name of the file that was read.
    #[serde(default)]
    pub source: String,
    /// The pages that were read.
    #[serde(default)]
    pub pages: Vec<PageSize>,
    /// Everything on the pages, in reading order.
    pub blocks: Vec<Block>,
}

/// Size of a page, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageSize {
    /// Page of the PDF, from 1.
    pub page: u32,
    /// Width of the image in which the page was read.
    pub width: u32,
    /// Height of that image.
    pub height: u32,
}

/// What a block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Ordinary text.
    Paragraph,
    /// A title; its lines are separated by `\n`.
    Heading,
    /// A page number or a title repeated at the edge of the pages.
    RunningHead,
    /// A position.
    Diagram,
}

/// The side to move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    /// White.
    #[serde(rename = "w")]
    White,
    /// Black.
    #[serde(rename = "b")]
    Black,
}

/// A piece of text in one weight.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// The text, with its spaces.
    pub text: String,
    /// Whether it is in bold type.
    pub bold: bool,
}

/// A paragraph, a heading, a running head or a diagram.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Block {
    /// What it is.
    pub kind: Kind,
    /// Page of the PDF, from 1. A paragraph may go on in the next one.
    pub page: u32,
    /// Left, top, right and bottom of its first line, or of the diagram, in pixels.
    #[serde(rename = "box")]
    pub area: [i32; 4],
    /// From 0 to 1: the one of the worst character or square.
    #[serde(default = "certain")]
    pub confidence: f64,
    /// The text. Empty for a diagram.
    #[serde(default)]
    pub text: String,
    /// The same text, cut where the weight changes.
    #[serde(default)]
    pub runs: Vec<Run>,
    /// Level of a heading, from 1, the largest.
    #[serde(default)]
    pub level: Option<u32>,
    /// Position of a diagram. Only the pieces come from the page.
    #[serde(default)]
    pub fen: Option<String>,
    /// The side to move, when it is printed beside the diagram.
    #[serde(default)]
    pub to_move: Option<Side>,
    /// What makes the position impossible in a game: a hint that the diagram was misread.
    #[serde(default)]
    pub warnings: Vec<String>,
}

fn certain() -> f64 {
    1.0
}

impl Serialize for Block {
    /// Writes only the fields that its kind has.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let fields = if matches!(self.kind, Kind::Heading | Kind::Diagram) { 7 } else { 6 };
        let mut out = serializer.serialize_struct("Block", fields)?;
        out.serialize_field("kind", &self.kind)?;
        out.serialize_field("page", &self.page)?;
        out.serialize_field("box", &self.area)?;
        out.serialize_field("confidence", &self.confidence)?;
        if self.kind == Kind::Diagram {
            out.serialize_field("fen", self.fen.as_deref().unwrap_or_default())?;
            out.serialize_field("to_move", &self.to_move)?;
            out.serialize_field("warnings", &self.warnings)?;
        } else {
            out.serialize_field("text", &self.text)?;
            out.serialize_field("runs", &self.runs)?;
            if self.kind == Kind::Heading {
                out.serialize_field("level", &self.level.unwrap_or(1))?;
            }
        }
        out.end()
    }
}

/// Why a file could not be read.
#[derive(Debug)]
#[non_exhaustive]
pub enum BookError {
    /// It is not JSON, or not a book.
    Json(serde_json::Error),
    /// It is a book in another version of the format.
    Format(u32),
}

impl fmt::Display for BookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(e) => write!(f, "this is not a book kept by this program: {e}"),
            Self::Format(n) => write!(f, "the book is in format {n}, and this version reads format {FORMAT}"),
        }
    }
}

impl std::error::Error for BookError {}

impl Book {
    /// A book in the current format.
    pub fn new(generator: String, source: String, pages: Vec<PageSize>, blocks: Vec<Block>) -> Self {
        Self { format: FORMAT, generator, source, pages, blocks }
    }

    /// Reads the contents of a file.
    pub fn from_json(json: &str) -> Result<Self, BookError> {
        #[derive(Deserialize)]
        struct Version {
            format: u32,
        }
        // first the version: another one may have other fields
        let version: Version = serde_json::from_str(json).map_err(BookError::Json)?;
        if version.format != FORMAT {
            return Err(BookError::Format(version.format));
        }
        serde_json::from_str(json).map_err(BookError::Json)
    }

    /// The text for people to read, as Markdown. The JSON has everything.
    pub fn to_markdown(&self) -> String {
        to_markdown(&self.blocks)
    }

    /// The contents of the file, with one value per line.
    pub fn to_json(&self) -> String {
        let mut out = Vec::new();
        let layout = serde_json::ser::PrettyFormatter::with_indent(b" ");
        let mut writer = serde_json::Serializer::with_formatter(&mut out, layout);
        self.serialize(&mut writer).expect("writing to memory does not fail");
        String::from_utf8(out).expect("JSON is UTF-8")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
 "format": 1,
 "generator": "x 1",
 "source": "book.pdf",
 "pages": [
  {
   "page": 2,
   "width": 10,
   "height": 20
  }
 ],
 "blocks": [
  {
   "kind": "heading",
   "page": 2,
   "box": [
    1,
    2,
    3,
    4
   ],
   "confidence": 1.0,
   "text": "1 ♘f3",
   "runs": [
    {
     "text": "1 ♘f3",
     "bold": true
    }
   ],
   "level": 2
  },
  {
   "kind": "diagram",
   "page": 2,
   "box": [
    1,
    2,
    3,
    4
   ],
   "confidence": 0.734,
   "fen": "8/8/8/8/8/8/8/8 w - - 0 1",
   "to_move": null,
   "warnings": []
  }
 ]
}"#;

    #[test]
    fn a_file_is_written_as_it_was_read() {
        assert_eq!(Book::from_json(FILE).unwrap().to_json(), FILE);
    }

    #[test]
    fn other_files_are_refused() {
        assert!(matches!(Book::from_json("{}"), Err(BookError::Json(_))));
        assert!(matches!(Book::from_json(r#"{"format": 2, "other": []}"#), Err(BookError::Format(2))));
    }
}
