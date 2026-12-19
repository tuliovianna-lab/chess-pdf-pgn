//! Pages made of lines whose words are drawn with strokes of 4 pixels, or 6 when they are bold.

use crate::book::{Block, Kind};

use super::build;
use super::paragraphs::without_margin_dirt;
use super::style::Style;
use crate::markdown::to_markdown;
use crate::ocr::page::{Diagram, Item, Line, Page, Side, Word};
use crate::ocr::reading_order::place_diagrams;

/// A line that takes the whole width.
fn wide(text: &str, y: i32, x: i32, bold: bool, size: f64, width: i32) -> Line {
    let letter = f64::from(width) / (text.chars().count() + 1) as f64;
    drawn(text, y, x, bold, size, width, letter)
}

fn drawn(text: &str, y: i32, x: i32, bold: bool, size: f64, width: i32, letter: f64) -> Line {
    let mut at = f64::from(x);
    let mut words = Vec::new();
    for w in text.split_whitespace() {
        let n = w.chars().count() as f64;
        let (x0, x1) = (at as i32, (at + letter * n) as i32);
        words.push(Word { text: w.to_owned(), x0, x1, ink: 100.0 * n, edge: 200.0 * n / if bold { 6.0 } else { 4.0 } });
        at += letter * (n + 1.0);
    }
    Line { text: text.to_owned(), confidence: 1.0, area: [x, y, x + width, y + (size * 1.3) as i32], words, size }
}

fn line(text: &str, y: i32) -> Line {
    wide(text, y, 100, false, 24.0, 800)
}

fn read(lines: Vec<Line>) -> Vec<Block> {
    let items = lines.into_iter().map(Item::Line).collect();
    build(&[Page { number: 7, width: 1000, height: 1400, items }])
}

fn texts(blocks: &[Block]) -> Vec<&str> {
    blocks.iter().map(|b| b.text.as_str()).collect()
}

fn ordinary_lines() -> Vec<Line> {
    (0..8).map(|i| line("the remaining pieces of Black, as the reader can easily see", 600 + 40 * i)).collect()
}

#[test]
fn headings_paragraphs_and_diagrams() {
    let lines = vec![
        wide("The Main Line", 100, 300, true, 34.0, 400),
        wide("13 Rxd4 Nxe5 14 Bg3", 200, 100, true, 24.0, 300),
        wide("This wins by force, since the black pieces are unco-", 240, 130, false, 24.0, 770),
        line("ordinated and White has an extra pawn: 14...Re7 15 Qb3", 280),
        wide("is enough.", 320, 100, false, 24.0, 150),
        wide("Black resigned in view of the many threats along the line", 360, 130, false, 24.0, 770),
        line("and the weak king, which cannot be defended any longer by", 400),
        line("the remaining pieces of Black, as the reader can easily see", 440),
        wide("B", 600, 740, false, 24.0, 20),
        wide("for himself in the diagram above.", 940, 100, false, 24.0, 500),
    ];
    let diagram = Diagram {
        placement: "4k3/8/8/8/8/8/8/4K3".to_owned(),
        to_move: None,
        confidence: 0.9,
        area: [300, 500, 700, 900],
        warnings: Vec::new(),
    };
    let page = Page { number: 7, width: 1000, height: 1400, items: place_diagrams(lines, vec![diagram]) };
    let blocks = build(&[page]);
    let kinds: Vec<Kind> = blocks.iter().map(|b| b.kind).collect();
    assert_eq!(kinds, [Kind::Heading, Kind::Paragraph, Kind::Paragraph, Kind::Paragraph, Kind::Diagram]);
    assert!(blocks[1].runs.len() == 1 && blocks[1].runs[0].bold && blocks[1].text == "13 Rxd4 Nxe5 14 Bg3");
    assert!(blocks[2].text.contains("uncoordinated and White") && blocks[2].runs.iter().all(|r| !r.bold));
    // the diagram does not cut the paragraph
    assert!(blocks[3].text.ends_with("see for himself in the diagram above."));
    assert_eq!(blocks[4].fen.as_deref(), Some("4k3/8/8/8/8/8/8/4K3 b - - 0 1"));
    assert_eq!(blocks[4].to_move, Some(Side::Black));
    let text = to_markdown(&blocks);
    assert!(text.contains("# The Main Line") && text.contains("**13 Rxd4 Nxe5 14 Bg3**"));
}

#[test]
fn indented_lines_in_a_row() {
    // two short paragraphs, then one that goes on at the margin
    let mut lines = vec![
        wide("14...h5!? deserves attention.", 200, 130, false, 24.0, 720),
        wide("15 Nf4 g6?! 16 h4! exf4 17", 240, 130, false, 24.0, 770),
        wide("gxf4", 280, 100, false, 24.0, 80),
    ];
    lines.extend(ordinary_lines());
    assert_eq!(texts(&read(lines))[..2], ["14...h5!? deserves attention.", "15 Nf4 g6?! 16 h4! exf4 17 gxf4"]);
    // an indented quotation stays together
    let mut lines = vec![
        wide("A file without any pawns, that neither", 200, 130, false, 24.0, 745),
        wide("player (so far) has taken, but which is", 240, 130, false, 24.0, 740),
        wide("important.", 280, 130, false, 24.0, 150),
    ];
    lines.extend(ordinary_lines());
    let whole = "A file without any pawns, that neither player (so far) has taken, but which is important.";
    assert_eq!(texts(&read(lines))[0], whole);
}

#[test]
fn a_speck_beyond_the_end_of_a_line() {
    // its box reaches the margin, its words do not
    let mut lines = vec![
        drawn("8 h4?!", 200, 100, false, 24.0, 800, 15.0),
        wide("White has three plans:", 240, 100, false, 24.0, 350),
    ];
    lines.extend(ordinary_lines());
    assert_eq!(texts(&read(lines))[..2], ["8 h4?!", "White has three plans:"]);
}

#[test]
fn a_speck_glued_to_the_last_word() {
    let style = Style { stroke: 4.0, size: 40.0, leading: 60.0, width: 600.0 };
    let right = |line: &Line| without_margin_dirt(&Item::Line(line.clone()), &style).area()[2];
    let plain = wide("is advantageous for", 440, 100, false, 40.0, 600); // each letter 30 pixels wide, in type of 40
    let x0 = plain.words[2].x0;
    let mut glued = plain.clone();
    glued.area[2] = x0 + 200;
    glued.words[2].x1 = x0 + 200;
    assert!(right(&glued) < x0 + 130); // "for" cannot be 200 pixels wide
    glued.size = 60.0;
    assert_eq!(right(&glued), x0 + 200); // a title is left as it is
    let mut display = plain.clone();
    for w in &mut display.words {
        w.x1 = w.x0 + 100; // "is" 100 pixels wide
    }
    assert_eq!(right(&display), plain.area[2]);
}

#[test]
fn specks_after_a_move_number() {
    let first = |a: &str, b: &str| read(vec![line(a, 200), line(b, 240)])[0].text.clone();
    assert!(first("and after 19...♘b6? 20 c5+ ♔g8 21 ⩱", "♖d1! wins").contains("21 ♖d1! wins"));
    assert!(first("stronger after 19...♕e7 20⁴", "c5+ ♔g8").contains("20 c5+ ♔g8"));
    assert!(first("and now 20 ♕xc3 ♘b6 ⩱", "and so on").contains("♘b6 ⩱ and"));
    assert!(first("After 22 ♔g2? ♗xc1 23 ♕xc1 ♗h3- +) 22...♖b2", "wins").contains("♗h3-+) 22"));
}

#[test]
fn titles_of_several_lines() {
    let long = "White has an extra pawn but every black piece is active now";
    let mut lines: Vec<Line> = (0..4).map(|k| line(long, 100 + 40 * k)).collect();
    lines.push(wide("Game 2", 400, 460, false, 24.0, 80));
    lines.push(wide("A.White-B.Black", 440, 400, true, 24.0, 200));
    lines.push(wide("Lisbon 1997", 480, 410, false, 24.0, 180));
    lines.extend((0..4).map(|k| line(long, 600 + 40 * k)));
    lines.push(wide("B21: 9 Ne2", 760, 100, true, 24.0, 120));
    lines.push(wide("B22: 9 gxh7+ 47", 800, 100, true, 24.0, 160));
    let blocks = read(lines);
    let headings: Vec<&str> = blocks.iter().filter(|b| b.kind == Kind::Heading).map(|b| b.text.as_str()).collect();
    assert_eq!(headings, ["Game 2\nA.White-B.Black\nLisbon 1997", "B21: 9 Ne2"]);
}

#[test]
fn a_paragraph_that_almost_fills_its_last_line() {
    let column =
        |x: i32| (0..8).map(move |i| wide("pieces of Black, as the reader sees", 100 + 40 * i, x, false, 24.0, 400));
    let last = |text: &str, width: i32| {
        let mut lines: Vec<Line> = column(100).collect();
        lines.push(wide(text, 420, 100, false, 24.0, width));
        lines.push(wide("Nc6 is the quiet answer.", 100, 550, false, 24.0, 300));
        lines.extend(column(550).map(|mut l| {
            l.area[1] += 80;
            l.area[3] += 80;
            l
        }));
        read(lines).iter().filter(|b| b.text.contains("Nc6 is")).map(|b| b.text.clone()).collect::<Vec<_>>()
    };
    // short of the margin at the end of a sentence, and then in the middle of one
    assert!(last("a king that has not castled.", 355)[0].starts_with("Nc6 is"));
    assert!(last("a king that has not castled,", 355)[0].contains("castled, Nc6 is"));
    assert!(last("a king that has not castled.", 400)[0].contains("castled. Nc6 is"));
}
