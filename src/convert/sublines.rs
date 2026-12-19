//! Books with two levels of moves in lines of their own: the game in bold type and, without it, a long variation told
//! move by move ("12...♕b6 13 0-0 ♘xd4") with comments of its own.

use super::{
    blocks::{Block, Kind},
    notation::{Found, RESULTS, has_square, has_word, letter, moves, only_moves, starts_with_move},
};

/// The text after the letter: "12 ♘f3" in "a) 12 ♘f3".
pub fn without_letter(text: &str) -> &str {
    letter(text).map_or(text, |(_, at)| &text[at..])
}

fn may_be_subline(block: &Block) -> bool {
    let text = without_letter(&block.text);
    block.kind == Kind::Paragraph
        && !block.runs.is_empty()
        && !block.starts_bold()
        && only_moves(text)
        && !moves(text).is_empty()
}

fn bold_moves(block: &Block) -> Vec<Found> {
    if block.starts_bold() { moves(&block.bold_text()) } else { Vec::new() }
}

/// Bold type that OCR saw where there is none: "**19** ♖xe5!", only in the number, or "**Or 10 0-0** dxc4", where the
/// move comes after a word and goes on without bold type.
fn has_stray_bold(block: &Block) -> bool {
    if block.kind != Kind::Paragraph || !block.starts_bold() || block.runs.iter().all(|r| r.bold) {
        return false;
    }
    let bold = block.bold_text();
    let first = block.runs[0].text.trim_start();
    let after_word = first.trim_start_matches(char::is_alphabetic);
    let number = after_word.trim_start();
    let sentence = first[..first.len() - after_word.len()].chars().count() >= 2
        && number.len() < after_word.len()
        && number.starts_with(|c: char| c.is_ascii_digit())
        && starts_with_move(block.runs[1].text.trim_start(), false);
    let means_something = has_square(&bold)
        || has_word(&bold)
        || ["0-0", "O-O", "½", "..."].iter().chain(&RESULTS).any(|s| bold.contains(s));
    sentence || !means_something
}

/// "**20 ♘f5 exf5 21 e5** ♗f8": a line with moves only, where OCR lost the bold type of the last one.
fn loses_bold(block: &Block) -> bool {
    let [first, last] = &block.runs[..] else { return false };
    block.kind == Kind::Paragraph
        && first.bold
        && has_square(&first.text)
        && last.text.split_whitespace().count() == 1
        && starts_with_move(last.text.trim_start(), false)
        && only_moves(&block.text)
}

/// Marks the sublines, if the book has them. A line without bold type that fills exactly the gap between two bold ones
/// belongs to the game; a bold line between two that already follow each other belongs to a subline.
pub fn mark(blocks: &mut [Block]) {
    for block in blocks.iter_mut().filter(|b| has_stray_bold(b)) {
        block.set_bold(false);
    }
    for block in blocks.iter_mut().filter(|b| loses_bold(b)) {
        block.set_bold(true);
    }
    for i in 0..blocks.len() {
        if fills_gap(blocks, i) {
            blocks[i].set_bold(true);
        }
    }
    let bold: Vec<(usize, u32, u32)> = (0..blocks.len())
        .filter_map(|i| {
            let found = bold_moves(&blocks[i]);
            Some((i, found.first()?.turn(), found.last()?.turn()))
        })
        .collect();
    for line in bold.windows(3) {
        let [(_, _, before), (i, first, _), (_, after, _)] = line else { continue };
        if before + 1 == *after && first > after && only_moves(&blocks[*i].text) {
            blocks[*i].kind = Kind::Paragraph;
            blocks[*i].set_bold(false);
        }
    }
    for lines in bold.windows(2) {
        let [(_, _, before), (i, first, _)] = lines else { continue };
        if first == before && ends_a_sentence(blocks, *i) {
            blocks[*i].kind = Kind::Paragraph;
            blocks[*i].set_bold(false);
        }
    }
    let total = blocks.iter().filter(|b| !bold_moves(b).is_empty()).count();
    let sublines: Vec<usize> = (0..blocks.len()).filter(|&i| may_be_subline(&blocks[i])).collect();
    if sublines.len() >= 20 && sublines.len() * 10 >= total {
        for i in sublines {
            blocks[i].is_subline = true;
        }
    }
}

/// "After", and then "8 h4?!" in a line of its own: the move is part of what the text says.
fn ends_a_sentence(blocks: &[Block], i: usize) -> bool {
    let before = blocks[..i].iter().rev().find(|b| b.kind != Kind::Diagram);
    let Some(before) = before.filter(|b| b.kind == Kind::Paragraph && !b.starts_bold()) else { return false };
    let last = before.text.split_whitespace().last().unwrap_or_default().to_lowercase();
    only_moves(&blocks[i].text)
        && ["after", "and", "by", "if", "instead", "or", "then", "to", "when", "with"].contains(&last.as_str())
}

fn fills_gap(blocks: &[Block], i: usize) -> bool {
    if !may_be_subline(&blocks[i]) || letter(&blocks[i].text).is_some() {
        return false;
    }
    let here = moves(&blocks[i].text);
    let before = blocks[..i].iter().rev().find_map(|b| bold_moves(b).pop());
    let after = blocks[i + 1..].iter().find_map(|b| bold_moves(b).into_iter().next());
    before.zip(after).is_some_and(|(before, after)| {
        before.turn() + 1 == here[0].turn() && here[here.len() - 1].turn() + 1 == after.turn()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::blocks::testing::paragraph;

    #[test]
    fn stray_bold_type() {
        for stray in ["**19** ♖xe5!", "**Or 10 0-0** dxc4 11 ♗xc4"] {
            assert!(has_stray_bold(&paragraph(stray)), "{stray}");
        }
        for fine in ["**19 ♖xe5!**", "**19 ♖xe5!** wins", "**A nice idea** is 10 0-0", "**1-0** A great game"] {
            assert!(!has_stray_bold(&paragraph(fine)), "{fine}");
        }
    }

    #[test]
    fn bold_type_lost_at_the_end_of_a_line() {
        let cases = [("**20 ♘f5 exf5 21 e5** ♗f8", true), ("**20 ♘f5** exf5 21 e5", false), ("**20 ♘f5** wins", false)];
        for (text, expected) in cases {
            assert_eq!(loses_bold(&paragraph(text)), expected, "{text}");
        }
    }

    #[test]
    fn a_line_that_fills_the_gap_is_of_the_game() {
        let mut blocks = vec![paragraph("**12 ♘f3**"), paragraph("12...♕b6 13 0-0"), paragraph("**13...♘xd4**")];
        mark(&mut blocks);
        assert!(blocks[1].starts_bold());
    }

    #[test]
    fn a_bold_line_that_jumps_ahead_is_not_of_the_game() {
        let mut blocks = ["**12 ♘f3**", "**15 ♗e3**", "**12...♕b6**", "**13 0-0**"].map(paragraph);
        mark(&mut blocks);
        assert_eq!(blocks.map(|b| b.starts_bold()), [true, false, true, true]);
    }

    #[test]
    fn a_bold_line_that_ends_a_sentence_is_not_of_the_game() {
        for (text, bold) in [("The safest. After", false), ("The safest.", true), ("The Corner", true)] {
            let mut blocks = ["**8 cxd5**", text, "**8 h4?!**", "Two plans:", "**8...c6**"].map(paragraph);
            mark(&mut blocks);
            assert_eq!(blocks[2].starts_bold(), bold, "{text}");
        }
    }

    #[test]
    fn sublines_need_to_be_usual_in_the_book() {
        let book = |n: usize| {
            let mut blocks = vec![paragraph("**1 e4**"), paragraph("**1...e5**")];
            blocks.extend((0..n).map(|_| paragraph("a) 20 ♘f3 ♕a5")));
            mark(&mut blocks);
            blocks.iter().filter(|b| b.is_subline).count()
        };
        assert_eq!((book(19), book(20)), (0, 20));
    }
}
