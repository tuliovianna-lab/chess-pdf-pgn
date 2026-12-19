//! Converts the booklet in `demo/`, written for this project.

use chess_pdf_pgn::{Conversion, Options, book::Book, convert};

const EXPECTED: &str = include_str!("../demo/demo-book.pgn");

fn options() -> Options {
    Options { title: "Two Games and an Opening".into(), ..Options::default() }
}

fn check(result: &Conversion) {
    assert_eq!(result.pgn(), EXPECTED.replace("\r\n", "\n"));
    assert_eq!(result.games.len(), 4);
    assert!(result.notes.is_empty());
}

#[test]
fn the_booklet_that_was_read_becomes_the_expected_pgn() {
    let book: Book = serde_json::from_str(include_str!("../demo/demo-book.json")).unwrap();
    check(&convert(book, &options()));
}

/// Needs the model, which is downloaded the first time: `cargo test -- --ignored`.
#[cfg(feature = "download")]
#[test]
#[ignore = "downloads 31 MB the first time"]
fn the_scanned_booklet_becomes_the_expected_pgn() {
    use std::ops::ControlFlow;
    let model = chess_pdf_pgn::Model::download(|_, _| ControlFlow::Continue(())).unwrap();
    let mut reader = chess_pdf_pgn::Reader::open(model).unwrap();
    check(&reader.convert(concat!(env!("CARGO_MANIFEST_DIR"), "/demo/demo-book.pdf"), &options()).unwrap());
}
