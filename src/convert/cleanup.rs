//! Small repairs to the whole book before it is divided.

use std::{collections::HashSet, sync::LazyLock};

use regex::{Captures, Regex};

use super::{
    blocks::{Block, Book, Kind},
    highlight,
    notation::has_word,
    sublines,
};

/// The blocks of the book, ready to be divided, and the pictures that had been read as text.
pub fn prepare(book: Book) -> (Vec<Block>, Vec<Block>) {
    let (pictures, mut blocks): (Vec<_>, Vec<_>) = book.blocks.into_iter().partition(is_picture);
    sort_columns(&mut blocks);
    drop_page_numbers(&mut blocks);
    join_words(&mut blocks);
    blocks.iter_mut().for_each(restore_first_number);
    blocks.iter_mut().for_each(drop_specks);
    blocks = highlight::split_letters(highlight::unglue(blocks));
    if highlight::uses_bold(&blocks) {
        sublines::mark(&mut blocks);
    } else {
        highlight::mark_lines(&mut blocks);
    }
    (blocks, pictures)
}

/// A diagram at the top of the right column may be recorded before the left one, where it would belong to the game of the
/// page before. It goes to the start of its column.
fn sort_columns(blocks: &mut [Block]) {
    for page in blocks.chunk_by_mut(|a, b| a.page == b.page) {
        let Some(first) = page.iter().position(|b| b.kind != Kind::RunningHead) else { continue };
        let [left, top, ..] = page[first].area;
        let start = page.iter().map(|b| b.area[0]).fold(f64::MAX, f64::min);
        let end = page.iter().map(|b| b.area[2]).fold(0.0, f64::max);
        // a small diagram in the middle of the left column is also to the right of a short line
        if page[first].kind != Kind::Diagram || left < f64::midpoint(start, end) {
            continue;
        }
        let is_left = |b: &Block| b.kind != Kind::RunningHead && b.area[2] <= left;
        let rest = &page[first + 1..];
        let own = rest.iter().position(|b| !is_left(b) && b.area[1] > top).unwrap_or(rest.len());
        if rest[..own].iter().any(is_left) {
            page[first..=first + own].rotate_left(1);
        }
    }
}

/// What a line of chess text is made of: a move with number and signs, a result, "a)", or a very short word.
static CHESS_WORD: LazyLock<Regex> = LazyLock::new(|| {
    let piece = "[KQRBN♔♕♖♗♘]";
    let of_piece = format!("{piece}(?:[a-h][1-8]|[a-h]|[1-8])?x?[a-h][1-8]");
    let of_pawn = format!("(?:[a-h]x)?[a-h][1-8](?:=?{piece})?");
    let castling = "[O0]-[O0](?:-[O0])?";
    let signs = r"[+#†!?]*(?:[±∓⩲⩱=⯹]|\+-|-\+)?[,.;:)\]]*";
    let others = r"(?:\.{2,3}|…)?(?:1-0|0-1|½-½)[.,]?|[a-z]\d{0,5}\)|[A-Z]?[a-z]{1,2}[.,:;!?]*";
    let pattern =
        format!(r"^(?:[(\[]?(?:\d{{1,4}}(?:\.{{1,3}}|…)?)?(?:{of_piece}|{of_pawn}|{castling})?{signs}|{others})$");
    Regex::new(&pattern).expect("valid pattern")
});

/// "⯹ d4 ♘f6 2 c4": the number of the first move of a game, misread.
fn restore_first_number(block: &mut Block) {
    static MISREAD: LazyLock<Regex> = LazyLock::new(|| {
        let piece = "(?:♘[a-h][36]|[a-h][3-6])[!?]*";
        Regex::new(&format!(r"^\s*[^\s\w(♔♕♖♗♘][.]?\s+({piece}\s+{piece}\s+2[.\s])")).expect("valid pattern")
    });
    if let Some(first) = MISREAD.captures(&block.text).and_then(|c| c.get(1)) {
        let end = first.start();
        block.text.replace_range(..end, "1 ");
        if let Some(run) = block.runs.first_mut().filter(|r| r.text.len() > end) {
            run.text.replace_range(..end, "1 ");
        }
    }
}

/// "13 ♗f4 ' d6" and "18 f4¡ ♘d3": a speck of the paper between two moves, read as a sign.
fn drop_specks(block: &mut Block) {
    static SPECK: LazyLock<Regex> = LazyLock::new(|| {
        let next = r"\d|[♔♕♖♗♘]|[a-h](?:x[a-h])?[1-8]";
        Regex::new(&format!(r"([a-h][1-8][+#!?]*)(?: ['‘’`´]| ?[¡·•]) ({next})")).expect("valid pattern")
    });
    if SPECK.is_match(&block.text) {
        block.text = SPECK.replace_all(&block.text, "$1 $2").into_owned();
        for run in &mut block.runs {
            run.text = SPECK.replace_all(&run.text, "$1 $2").into_owned();
        }
    }
}

/// A photo or drawing read as text ("7♖ 3 b2 51 – ⯹ . ½. G3.–a5"): no word, and less than half of it makes sense.
fn is_picture(block: &Block) -> bool {
    if block.kind != Kind::Paragraph || block.text.trim().is_empty() || has_word(&block.text) {
        return false;
    }
    let parts: Vec<&str> = block.text.split_whitespace().collect();
    let sense = parts.iter().filter(|p| p.contains(char::is_alphanumeric) && CHESS_WORD.is_match(p)).count();
    sense * 2 < parts.len()
}

/// Removes the page number read as a letter and glued to the paragraph at the bottom of the page ("K these ideas").
fn drop_page_numbers(blocks: &mut Vec<Block>) {
    let is_number = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let mut tops: Vec<f64> =
        blocks.iter().filter(|b| b.kind == Kind::RunningHead && is_number(b.text.trim())).map(|b| b.area[1]).collect();
    if tops.len() < 10 {
        return;
    }
    tops.sort_by(f64::total_cmp);
    let usual = tops[tops.len() / 2];
    blocks.retain_mut(|block| {
        // the area of a block is the one of its first line: here it has the number only
        let in_place = block.area[2] - block.area[0] <= 90.0 && (block.area[1] - usual).abs() <= 15.0;
        let number = block.text.split(char::is_whitespace).next().unwrap_or_default().to_owned();
        if block.kind != Kind::Paragraph || !in_place || !(1..=3).contains(&number.chars().count()) {
            return true;
        }
        let Some(first) = block.runs.first_mut().filter(|r| r.text.starts_with(&number)) else { return true };
        first.text = first.text[number.len()..].trim_start().to_owned();
        block.runs.retain(|r| !r.text.is_empty());
        block.text = block.text[number.len()..].trim_start().to_owned();
        !block.text.is_empty()
    });
}

/// "il- lustrative" becomes "illustrative", only when the book itself has the whole word somewhere.
fn join_words(blocks: &mut [Block]) {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{L}+(?:-\p{L}+)*").expect("valid pattern"));
    static CUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\p{L}+)-\s(\p{Ll}+)").expect("valid pattern"));
    let known: HashSet<String> =
        blocks.iter().flat_map(|b| WORD.find_iter(&b.text)).map(|w| w.as_str().to_lowercase()).collect();
    let join = |text: &str| {
        CUT.replace_all(text, |c: &Captures<'_>| {
            let spellings = [format!("{}{}", &c[1], &c[2]), format!("{}-{}", &c[1], &c[2])];
            spellings.into_iter().find(|w| known.contains(&w.to_lowercase())).unwrap_or_else(|| c[0].to_owned())
        })
        .into_owned()
    };
    for block in blocks.iter_mut().filter(|b| CUT.is_match(&b.text)) {
        block.text = join(&block.text);
        for run in &mut block.runs {
            run.text = join(&run.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::blocks::testing::{block, diagram, paragraph};

    #[test]
    fn specks_between_moves() {
        for (read, expected) in [
            ("13 ♗f4 ' d6 14 ♗g3", "13 ♗f4 d6 14 ♗g3"),
            ("18 f4¡ ♘d3", "18 f4 ♘d3"),
            ("the 'line with ♗g5' 14 times", "the 'line with ♗g5' 14 times"),
        ] {
            let mut block = paragraph(read);
            drop_specks(&mut block);
            assert_eq!((block.text.as_str(), block.runs[0].text.as_str()), (expected, expected));
        }
    }

    #[test]
    fn the_first_number_is_restored() {
        let mut block = crate::convert::blocks::testing::paragraph("**⯹ d4 ♘f6 2 c4 g6**");
        restore_first_number(&mut block);
        assert_eq!((block.text.as_str(), block.bold_text().as_str()), ("1 d4 ♘f6 2 c4 g6", "1 d4 ♘f6 2 c4 g6"));
    }

    #[test]
    fn a_diagram_opens_its_own_column() {
        let at = |mut b: Block, area| {
            b.area = area;
            b
        };
        let page = || {
            vec![
                at(block(Kind::RunningHead, 1, "Chapter 2"), [1000.0, 50.0, 1500.0, 70.0]),
                at(diagram("8/8/8/8/8/8/8/8 w - - 0 1"), [1000.0, 100.0, 1500.0, 600.0]),
                at(paragraph("left"), [100.0, 100.0, 800.0, 120.0]),
                at(paragraph("right"), [1000.0, 700.0, 1800.0, 720.0]),
            ]
        };
        let mut blocks = page();
        sort_columns(&mut blocks);
        let kinds: Vec<&str> = blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!((kinds[1], blocks[2].kind, kinds[3]), ("left", Kind::Diagram, "right"));
        let mut blocks = page();
        blocks[1].area = [300.0, 80.0, 600.0, 90.0];
        blocks[2].area[2] = 200.0;
        sort_columns(&mut blocks);
        assert_eq!(blocks[1].kind, Kind::Diagram);
    }

    #[test]
    fn words_cut_by_the_line() {
        let mut blocks = vec![
            paragraph("An illustrative high-calibre game."),
            paragraph("This il- lustrative, high- calibre and un- known case"),
        ];
        join_words(&mut blocks);
        assert_eq!(blocks[1].text, "This illustrative, high-calibre and un- known case");
        assert_eq!(blocks[1].runs[0].text, blocks[1].text);
    }

    #[test]
    fn pictures_are_not_text() {
        assert!(is_picture(&paragraph("7♖ 3 b2 51 – ⯹ . ½. G3.–a5")));
        for text in ["12 ♗e3 ♖d7", "1-0", "a) 12 ♗e3", "Some words 4♗ – –"] {
            assert!(!is_picture(&paragraph(text)), "{text}");
        }
    }

    #[test]
    fn the_page_number_read_as_a_letter() {
        let mut blocks: Vec<Block> = (1..12).map(|p| block(Kind::RunningHead, p, &p.to_string())).collect();
        for b in &mut blocks {
            b.area = [400.0, 1900.0, 430.0, 1920.0];
        }
        let mut glued = paragraph("K these ideas");
        glued.area = [400.0, 1905.0, 430.0, 1925.0];
        blocks.extend([glued, paragraph("K is a letter")]);
        drop_page_numbers(&mut blocks);
        assert_eq!(blocks[11].text, "these ideas");
        assert_eq!(blocks[12].text, "K is a letter");
    }
}
