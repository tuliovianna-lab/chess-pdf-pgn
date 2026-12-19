//! What can go wrong.

use std::{fmt, io, path::PathBuf};

/// Why a book could not be read. The text of each one is in English: match on the variant to say it in other words.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A file cannot be read or written.
    File {
        /// The file.
        path: PathBuf,
        /// What the system answered.
        source: io::Error,
    },
    /// The PDF has a password.
    Password,
    /// The PDF is damaged, or is not a PDF.
    Pdf(String),
    /// A page that was asked for is not in the PDF.
    NoSuchPage {
        /// The page, from 1.
        page: u32,
        /// Pages in the PDF.
        count: u32,
    },
    /// A page cannot be drawn.
    Page {
        /// The page, from 1.
        page: u32,
        /// What went wrong.
        reason: String,
    },
    /// The model is not the right one, or the chosen device cannot run it.
    Engine(String),
    /// The model could not be downloaded, or came damaged.
    Download(String),
    /// The progress function asked to stop.
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Password => f.write_str("the PDF has a password"),
            Self::Pdf(reason) => write!(f, "the PDF cannot be opened: {reason}"),
            Self::NoSuchPage { page, count } => write!(f, "there is no page {page}: the book has {count}"),
            Self::Page { page, reason } => write!(f, "page {page}: {reason}"),
            Self::Engine(reason) => f.write_str(reason),
            Self::Download(reason) => write!(f, "the model could not be downloaded: {reason}"),
            Self::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::File { source, .. } => Some(source),
            _ => None,
        }
    }
}
