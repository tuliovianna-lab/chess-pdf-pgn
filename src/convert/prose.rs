//! Running text: pages without any game, what comes before the first move, and how pieces of text are put together.

use std::ops::Range;

use super::{
    blocks::{Block, Kind},
    highlight::plays_move,
    notation::{has_square, has_word, letter, with_letters},
    sections::{Section, SectionKind},
};

/// Marks where a paragraph of the book begins, until [`finished`] writes it as an empty line.
pub const PARAGRAPH: char = '\u{2029}';

/// A piece of the book on its way to a comment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Passage {
    pub page: u32,
    /// Pieces of a diagram, which has no text.
    pub placement: Option<String>,
    /// The text in one line. Starts with [`PARAGRAPH`] unless it goes on with the sentence before it.
    pub text: String,
    /// Moves that the text only mentions: they stay in it.
    pub mentions: Vec<Range<usize>>,
    pub is_title: bool,
}

/// Divides the blocks of a section into the text that opens it and the rest. The diagrams stay in the rest: one of
/// them may be the starting position.
pub fn split(section: Section) -> (Vec<Block>, Vec<Block>) {
    match section.blocks.iter().position(plays_move) {
        // a game without played moves is a fragment that starts from a diagram
        None if section.kind == SectionKind::Game => (Vec::new(), section.blocks),
        None => (section.blocks, Vec::new()),
        Some(first) => {
            let mut opening = section.blocks;
            let rest = opening.split_off(first);
            let (mut diagrams, text): (Vec<_>, Vec<_>) = opening.into_iter().partition(|b| b.kind == Kind::Diagram);
            diagrams.extend(rest);
            (text, diagrams)
        }
    }
}

/// Whether a block goes on with the sentence of the one before it, cut by the page or by a diagram.
fn continues(before: &Block, block: &Block) -> bool {
    let is_title = |b: &Block| b.is_title || b.kind == Kind::Heading;
    if is_title(before) || is_title(block) || plays_move(before) {
        return false;
    }
    let ended = before.text.trim_end().ends_with(['.', '!', '?', ':', '…', ')', ']', '”', '’', '"', '\'']);
    let small = block.text.trim_start().starts_with(char::is_lowercase) && letter(&block.text).is_none();
    !ended && (before.page != block.page || small)
}

/// The blocks as passages, one for each.
pub fn passages(blocks: &[Block]) -> Vec<Passage> {
    let mut before: Option<&Block> = None;
    let mut out = Vec::new();
    for block in blocks {
        let mut text = one_line(&block.text);
        if !text.is_empty() {
            if !plays_move(block) && !before.is_some_and(|b| continues(b, block)) {
                text.insert(0, PARAGRAPH);
            }
            before = Some(block);
        }
        out.push(Passage {
            page: block.page,
            placement: block.placement().map(str::to_owned),
            text,
            mentions: Vec::new(),
            is_title: block.is_title,
        });
    }
    out
}

/// A piece of a drawing read as text ("–1", "[", "♖eT"): no word and no move.
fn is_noise(text: &str) -> bool {
    !has_word(text) && !has_square(text)
}

/// The passages as one text. Returns the noise apart, with its page.
pub fn join(passages: &[Passage]) -> (String, Vec<(u32, String)>) {
    let mut text = String::new();
    let mut noise = Vec::new();
    for passage in passages.iter().filter(|p| !p.text.is_empty()) {
        if is_noise(&passage.text) {
            noise.push((passage.page, passage.text.trim().to_owned()));
            continue;
        }
        let mut part = passage.text.clone();
        if passage.is_title && !part.ends_with(['.', ':', '!', '?', '…']) {
            part.push(':');
        }
        let cut = text.strip_suffix('-').is_some_and(|t| t.ends_with(char::is_lowercase));
        if cut && part.trim_start().starts_with(char::is_lowercase) {
            // "il-" at the end of a page and "lustrative" in the next one
            text.pop();
            text += part.trim_start();
        } else {
            text = add(&text, &part);
        }
    }
    (text, noise)
}

/// Passages cut in the middle, put together again: the sentence goes on ("20 ♗e3" / "♖hd8+ 21 ♔e1"), or a parenthesis
/// that opens in one closes in the next.
pub fn mended(passages: Vec<Passage>) -> Vec<Passage> {
    let mut out: Vec<Passage> = Vec::new();
    for passage in passages {
        let Some(last) = out.last_mut().filter(|l| !l.text.is_empty() && !passage.text.is_empty()) else {
            out.push(passage);
            continue;
        };
        // "25 ♖xa6⩲" / "Although White won": after a move, a word with a capital begins another sentence
        let is_new = last.text.ends_with(|c: char| !c.is_alphabetic() && c != ',' && c != '-')
            && passage.text.starts_with(char::is_uppercase);
        let goes_on = !is_new && !passage.text.starts_with(PARAGRAPH) && !last.is_title && !passage.is_title;
        if !goes_on && !(depth(&last.text).1 > 0 && depth(&passage.text).0 > 0) {
            out.push(passage);
            continue;
        }
        let space = if last.text.ends_with(char::is_whitespace) { "" } else { " " };
        let shift = last.text.len() + space.len();
        last.mentions.extend(passage.mentions.iter().map(|m| m.start + shift..m.end + shift));
        last.text = format!("{}{space}{}", last.text, passage.text);
    }
    out
}

/// How many parentheses a text closes without opening, and opens without closing.
fn depth(text: &str) -> (usize, usize) {
    text.chars().fold((0, 0), |(closed, open), c| match c {
        '(' | '[' => (closed, open + 1),
        ')' | ']' if open > 0 => (closed, open - 1),
        ')' | ']' => (closed + 1, open),
        _ => (closed, open),
    })
}

/// The lines of a block as one.
pub fn one_line(text: &str) -> String {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Without spaces at the ends. The mark of a paragraph stays.
pub fn trimmed(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() && c != PARAGRAPH)
}

/// Two texts with a space between them.
pub fn add(a: &str, b: &str) -> String {
    match (trimmed(a), trimmed(b)) {
        (a, b) if b.trim().is_empty() => a.to_owned(),
        (a, b) if a.trim().is_empty() && !b.starts_with(PARAGRAPH) => format!("{a}{b}"),
        (a, b) if a.trim().is_empty() => b.to_owned(),
        (a, b) => format!("{a} {b}"),
    }
}

/// Without the spaces that moves leave behind when they go out of a sentence: "( wins , easily )".
pub fn tidy(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let is_space = |c: char| c.is_whitespace() && c != PARAGRAPH;
        if !is_space(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        while i < chars.len() && is_space(chars[i]) {
            i += 1;
        }
        let closes = match chars.get(i) {
            Some(',' | ';' | ':' | ')') => true,
            Some('.') => chars.get(i + 1) != Some(&'.'),
            _ => false,
        };
        if !closes && !out.ends_with(['(', '[']) {
            out.push(' ');
        }
    }
    out
}

/// The text as it goes to the PGN: letters for the pieces and an empty line between paragraphs.
pub fn finished(text: &str) -> String {
    let parts: Vec<&str> = text.split(PARAGRAPH).map(str::trim).filter(|p| !p.is_empty()).collect();
    with_letters(&parts.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::blocks::testing::{block, paragraph};

    #[test]
    fn paragraphs_and_sentences_cut_by_the_page() {
        let title = Block { is_title: true, ..paragraph("The plan") };
        let next = |text: &str| block(Kind::Paragraph, 10, text);
        let blocks = [
            title,
            paragraph("First."),
            paragraph("The ♘ is"),
            next("strong and il-"),
            next("lustrative."),
            next("–1"),
        ];
        let (text, noise) = join(&passages(&blocks));
        assert_eq!(finished(&text), "The plan:\n\nFirst.\n\nThe N is strong and illustrative.");
        assert_eq!(noise, [(10, "–1".to_owned())]);
    }

    #[test]
    fn passages_cut_in_the_middle() {
        let mend = |texts: &[&str]| -> Vec<String> {
            let passage = |t: &&str| Passage { page: 1, text: (*t).to_owned(), ..Passage::default() };
            mended(texts.iter().map(passage).collect()).into_iter().map(|p| p.text).collect()
        };
        assert_eq!(mend(&["20 ♗e3", "♖hd8+ 21 ♔e1"]), ["20 ♗e3 ♖hd8+ 21 ♔e1"]);
        assert_eq!(mend(&["25 ♖xa6⩲", "Although White won"]).len(), 2);
        let opened = format!("{PARAGRAPH}and 4 a3) wins");
        assert_eq!(mend(&["2 ♘f3 (not 2 a3", &opened]).len(), 1);
        assert_eq!(mend(&["2 ♘f3 wins", &opened]).len(), 2);
    }

    #[test]
    fn letters_open_paragraphs() {
        let blocks = [paragraph("Three considerations"), paragraph("a) 6 g4 is bad."), paragraph("b) 6 ♘f3")];
        assert_eq!(finished(&join(&passages(&blocks)).0), "Three considerations\n\na) 6 g4 is bad.\n\nb) 6 Nf3");
    }

    #[test]
    fn spaces_left_by_moves() {
        assert_eq!(tidy("( wins , easily ) and ...d5 .  Then ..."), "(wins, easily) and ...d5. Then ...");
        assert_eq!(add(" one ", " two"), "one two");
        assert_eq!(add("", " two "), "two");
    }
}
