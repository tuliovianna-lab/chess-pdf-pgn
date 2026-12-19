//! The book, with what is found out about each block on the way to the games.

use crate::book as format;
pub use crate::book::{Kind, Run};

#[derive(Clone, Debug)]
pub struct Book {
    /// Everything on the pages, in reading order.
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub kind: Kind,
    /// Page of the PDF, from 1.
    pub page: u32,
    /// Left, top, right and bottom, in pixels.
    pub area: [f64; 4],
    /// Empty for a diagram.
    pub text: String,
    /// The same text, cut where the type changes between bold and normal.
    pub runs: Vec<Run>,
    /// Level of a heading, from 1.
    pub level: Option<u32>,
    /// Position of a diagram.
    pub fen: Option<String>,
    /// A title that is part of the text of its section.
    pub is_title: bool,
    /// A long variation, printed in lines of its own without bold type.
    pub is_subline: bool,
}

impl Block {
    /// Pieces of the diagram, the first field of its FEN.
    pub fn placement(&self) -> Option<&str> {
        self.fen.as_deref()?.split(' ').next()
    }

    pub fn starts_bold(&self) -> bool {
        self.runs.first().is_some_and(|r| r.bold)
    }

    /// The bold part of the text.
    pub fn bold_text(&self) -> String {
        self.runs.iter().filter(|r| r.bold).map(|r| r.text.as_str()).collect()
    }

    pub fn set_bold(&mut self, bold: bool) {
        for run in &mut self.runs {
            run.bold = bold;
        }
    }
}

impl From<format::Block> for Block {
    fn from(block: format::Block) -> Self {
        Self {
            kind: block.kind,
            page: block.page,
            area: block.area.map(f64::from),
            text: block.text,
            runs: block.runs,
            level: block.level,
            fen: block.fen,
            is_title: false,
            is_subline: false,
        }
    }
}

impl From<format::Book> for Book {
    fn from(book: format::Book) -> Self {
        Self { blocks: book.blocks.into_iter().map(Block::from).collect() }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::{Block, Book, Kind, Run};

    pub fn book(blocks: Vec<Block>) -> Book {
        Book { blocks }
    }

    /// A block for tests, with `**bold**` parts marked in the text.
    pub fn block(kind: Kind, page: u32, marked: &str) -> Block {
        let runs: Vec<Run> = marked
            .split("**")
            .enumerate()
            .filter(|(_, t)| !t.is_empty())
            .map(|(i, t)| Run { text: t.to_owned(), bold: i % 2 == 1 })
            .collect();
        Block {
            kind,
            page,
            area: [100.0, 100.0, 900.0, 130.0],
            text: runs.iter().map(|r| r.text.as_str()).collect(),
            runs,
            level: (kind == Kind::Heading).then_some(6),
            fen: None,
            is_title: false,
            is_subline: false,
        }
    }

    pub fn paragraph(marked: &str) -> Block {
        block(Kind::Paragraph, 9, marked)
    }

    pub fn diagram(fen: &str) -> Block {
        Block { fen: Some(fen.to_owned()), ..block(Kind::Diagram, 9, "") }
    }
}
