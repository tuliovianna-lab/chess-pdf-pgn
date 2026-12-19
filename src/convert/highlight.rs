//! How the book sets apart the moves that were played. Bold type is the most common way, but almost every book also
//! gives them a line of their own.

use super::{
    blocks::{Block, Kind, Run},
    notation::{has_word, letter, moves, only_moves, starts_with_move},
};

/// Whether the block is set apart as the moves of the game, or of a long variation.
pub fn is_main(block: &Block) -> bool {
    block.kind != Kind::Diagram && !block.runs.is_empty() && (block.starts_bold() || block.is_subline)
}

/// The moves of a block that [`is_main`].
pub fn main_text(block: &Block) -> String {
    if block.starts_bold() { block.bold_text() } else { block.text.clone() }
}

/// Whether the block plays a move of the game. "Surprise! – 3 ♗b5+" is a title that only mentions one.
pub fn plays_move(block: &Block) -> bool {
    if !is_main(block) {
        return false;
    }
    let text = main_text(block);
    moves(&text).first().is_some_and(|m| !has_word(&text[..m.range.start]))
}

/// Whether bold type marks the moves in this book. With less than a third of the lines of moves in bold, it does not.
pub fn uses_bold(blocks: &[Block]) -> bool {
    let lines: Vec<&Block> = blocks.iter().filter(|b| b.kind == Kind::Paragraph && only_moves(&b.text)).collect();
    lines.iter().filter(|b| b.starts_bold()).count() * 3 >= lines.len()
}

/// In a book without bold moves, a line with moves only takes the place of the bold type.
pub fn mark_lines(blocks: &mut [Block]) {
    for block in blocks.iter_mut().filter(|b| b.kind == Kind::Paragraph) {
        let bold = only_moves(&block.text);
        block.set_bold(bold);
    }
}

/// Bold moves glued to the end of a text ("... now roughly equal. **12 ♗e3 ♖d7**") become a block again.
pub fn unglue(blocks: Vec<Block>) -> Vec<Block> {
    blocks
        .into_iter()
        .flat_map(|mut block| match glued_moves(&block) {
            None => vec![block],
            Some(moves) => {
                block.runs.pop();
                block.text = block.runs.iter().map(|r| r.text.as_str()).collect::<String>().trim().to_owned();
                let runs = vec![Run { text: moves.clone(), bold: true }];
                let end = Block { text: moves, runs, ..block.clone() };
                vec![block, end]
            }
        })
        .collect()
}

fn glued_moves(block: &Block) -> Option<String> {
    let (last, before) = block.runs.split_last()?;
    let text: String = before.iter().map(|r| r.text.as_str()).collect();
    let moves = last.text.trim();
    (block.kind == Kind::Paragraph
        && last.bold
        && !before.first().is_some_and(|r| r.bold && starts_with_move(r.text.trim_start(), true))
        && text.trim_end().ends_with(['.', '!', '?', ')', '’', '”', '\'', '"'])
        && moves.starts_with(|c: char| c.is_ascii_digit())
        && only_moves(moves))
    .then(|| moves.to_owned())
}

/// "d) 8 dxc6 ... for White. e) 8 ♗e3 ...": each letter opens a paragraph.
pub fn split_letters(blocks: Vec<Block>) -> Vec<Block> {
    blocks
        .into_iter()
        .flat_map(|block| {
            let whole = block.runs.iter().map(|r| r.text.as_str()).collect::<String>() == block.text;
            let mut cuts = letters_inside(&block.text);
            if block.kind != Kind::Paragraph || block.starts_bold() || !whole || cuts.is_empty() {
                return vec![block];
            }
            cuts.insert(0, 0);
            cuts.push(block.text.len());
            cuts.windows(2).map(|c| part(&block, c[0], c[1])).collect()
        })
        .collect()
}

/// Where a sentence has ended and "e) 8 ♗e3" follows.
fn letters_inside(text: &str) -> Vec<usize> {
    let places = text.char_indices().filter(|&(i, c)| {
        let before = text[..i].strip_suffix(char::is_whitespace);
        ('a'..='h').contains(&c)
            && before.is_some_and(|b| b.ends_with(['.', '!', '?', ')']))
            && letter(&text[i..]).is_some_and(|(l, at)| {
                l.len() <= 2 && text[..i + at].ends_with(char::is_whitespace) && starts_with_move(&text[i + at..], true)
            })
    });
    places.map(|(i, _)| i).collect()
}

/// The block cut to a range of its text, with the type of each piece.
fn part(block: &Block, from: usize, to: usize) -> Block {
    let mut runs = Vec::new();
    let mut start = 0;
    for run in &block.runs {
        let end = start + run.text.len();
        let (a, b) = (from.max(start), to.min(end));
        if a < b {
            runs.push(Run { text: run.text[a - start..b - start].to_owned(), bold: run.bold });
        }
        start = end;
    }
    Block { text: block.text[from..to].to_owned(), runs, ..block.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::blocks::testing::{block, paragraph};

    fn texts(blocks: &[Block]) -> Vec<&str> {
        blocks.iter().map(|b| b.text.as_str()).collect()
    }

    #[test]
    fn the_played_move() {
        assert!(plays_move(&paragraph("**12 ♗e3 ♖d7** with a good game")));
        assert!(plays_move(&block(Kind::Heading, 9, "**A: 9 gxh7+**")));
        assert!(!plays_move(&paragraph("12 ♗e3 ♖d7")));
        assert!(!plays_move(&paragraph("**Surprise! – 3 ♗b5+**")));
        assert!(!plays_move(&paragraph("**Introduction**")));
    }

    #[test]
    fn a_book_without_bold_moves() {
        let mut blocks =
            vec![paragraph("12 ♗e3 ♖d7"), paragraph("It is **important** to play 13 ♘f3."), paragraph("13 ♘f3")];
        assert!(!uses_bold(&blocks));
        mark_lines(&mut blocks);
        assert_eq!(blocks.iter().map(plays_move).collect::<Vec<_>>(), [true, false, true]);
    }

    #[test]
    fn moves_glued_to_the_text() {
        let blocks = unglue(vec![paragraph("The position is equal. **12 ♗e3 ♖d7**"), paragraph("After **12 ♗e3**")]);
        assert_eq!(texts(&blocks), ["The position is equal.", "12 ♗e3 ♖d7", "After 12 ♗e3"]);
        assert!(plays_move(&blocks[1]) && !plays_move(&blocks[0]));
    }

    #[test]
    fn letters_in_the_middle_of_a_paragraph() {
        let blocks = split_letters(vec![paragraph("d) 8 dxc6 wins. e) 8 ♗e3 is **slow**. f) is nothing.")]);
        assert_eq!(texts(&blocks), ["d) 8 dxc6 wins. ", "e) 8 ♗e3 is slow. f) is nothing."]);
        assert_eq!(blocks[1].runs.len(), 3);
    }
}
