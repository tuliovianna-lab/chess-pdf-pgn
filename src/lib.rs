//! Turns a printed chess book in PDF into PGN, the game format that chess programs open.
//!
//! ```no_run
//! # #[cfg(feature = "download")]
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! use std::ops::ControlFlow;
//! use chess_pdf_pgn::{Language, Model, Options, Reader};
//!
//! // 31 MB from Hugging Face, the first time only
//! let model = Model::download(|_done, _total| ControlFlow::Continue(()))?;
//! let mut reader = Reader::open(model)?;
//! let result = reader.convert("book.pdf", &Options::default())?;
//! std::fs::write("book.pgn", result.pgn())?;
//! // no book comes out perfect: this is what to check by hand
//! std::fs::write("book.review.md", result.review(Language::English))?;
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "download"))]
//! # fn main() {}
//! ```
//!
//! The work has two parts, which can be used alone: `Reader::read` reads the pages into a [`book::Book`], and
//! [`convert()`] turns it into games.
//!
//! # Network
//!
//! Books never leave the computer. Only `Model::download` uses the network, and only when it is called. A program that
//! carries the model gives it to `Model::from_file` or `Model::from_bytes`.
//!
//! # Features
//!
//! Both are on by default:
//!
//! - `pdf`: reads PDF. Without it only the second part is there, and a book comes from its JSON file;
//! - `download`: `Model::download`, and what it needs to use the network.

pub mod book;
mod convert;
#[cfg(feature = "download")]
mod download;
#[cfg(feature = "pdf")]
mod error;
mod markdown;
#[cfg(feature = "pdf")]
mod model;
#[cfg(feature = "pdf")]
mod ocr;
pub mod pgn;
#[cfg(feature = "pdf")]
mod reader;
pub mod review;
pub mod tree;

pub use convert::{Conversion, Options, convert};
#[cfg(feature = "pdf")]
pub use error::Error;
#[cfg(feature = "pdf")]
pub use model::Model;
#[cfg(feature = "pdf")]
pub use ocr::onnx::Device;
#[cfg(feature = "pdf")]
pub use reader::Reader;
pub use review::Language;

/// Version of this library, from `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
