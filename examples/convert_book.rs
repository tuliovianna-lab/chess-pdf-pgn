//! Converts a book, showing how far it is: `cargo run --release --example convert_book book.pdf`.

use std::{error::Error, ops::ControlFlow, path::PathBuf};

use chess_pdf_pgn::{Language, Model, Options, Reader};

fn main() -> Result<(), Box<dyn Error>> {
    let pdf = PathBuf::from(std::env::args().nth(1).ok_or("usage: convert_book book.pdf")?);
    let model = Model::download(|done, total| {
        eprint!("\rdownloading the model: {} %  ", 100 * done / total);
        ControlFlow::Continue(())
    })?;
    let mut reader = Reader::open(model)?;
    let options = Options { author: "Unknown".to_owned(), ..Options::default() };
    let result = reader.convert_with(&pdf, &options, |done, total| {
        eprint!("\r{done} of {total} pages  ");
        // a program with a window returns ControlFlow::Break(()) here when the person gives up
        ControlFlow::Continue(())
    })?;
    std::fs::write(pdf.with_extension("pgn"), result.pgn())?;
    std::fs::write(pdf.with_extension("review.md"), result.review(Language::English))?;
    println!("\n{} games, {} moves", result.games.len(), result.count_moves());
    Ok(())
}
