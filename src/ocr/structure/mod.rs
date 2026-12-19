//! From the lines of the pages to the structure of the book: headings, paragraphs, bold runs and diagrams.
//!
//! Everything is relative to the book itself (its usual letter size and stroke weight), so the pages are read first and
//! structured together afterwards.

mod headings;
mod paragraphs;
mod spacing;
mod style;
#[cfg(test)]
mod tests;
mod vocabulary;

pub use paragraphs::build;
pub(crate) use style::median;
