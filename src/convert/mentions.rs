//! Moves that a sentence only mentions stay in the text; only analysis becomes a variation.
//!
//! "This part is about the simple 6 dxe6, White's usual choice" ... "**6 dxe6**": the first one is a mention
//! of a move that is still to be played.

use std::{collections::HashSet, ops::Range};

use super::{
    blocks::{Block, Kind},
    highlight::{is_main, main_text},
    notation::{Found, label, letter, moves, only_moves, written},
};

/// How many half moves back a move can be and still have a variation here. Beyond this, the text only cites it.
pub const FAR: u32 = 3;

type Move = (u32, String);

fn key(found: &Found) -> Move {
    (found.turn(), found.san.clone())
}

/// Moves one after the other, without words between them: "9 gxh7+ ♔xh7 8 ♗e3".
struct Line {
    range: Range<usize>,
    moves: Vec<Move>,
}

impl Line {
    fn first(&self) -> &Move {
        &self.moves[0]
    }

    fn turn_after(&self) -> u32 {
        self.moves[self.moves.len() - 1].0 + 1
    }
}

fn lines(text: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for found in written(text) {
        if text[..found.range.start].ends_with('.') {
            continue;
        }
        let last = out
            .last_mut()
            .filter(|l| text[l.range.end..found.range.start].chars().all(|c| c.is_whitespace() || c == ','));
        let turn = match (&found.number, &last) {
            (Some((number, black)), _) => u32::from(*number) * 2 + u32::from(*black),
            (None, Some(last)) => last.turn_after(),
            (None, None) => continue,
        };
        match last {
            Some(last) => {
                last.range.end = found.range.end;
                last.moves.push((turn, found.san));
            }
            None => out.push(Line { range: found.range, moves: vec![(turn, found.san)] }),
        }
    }
    out
}

/// Whether the move opens the sentence: "16 ♖xd4 wins", "Instead, 8 a4? ...".
fn opens_sentence(before: &str) -> bool {
    let start = [". ", "; ", ": "].iter().filter_map(|s| before.rfind(s)).max().map_or(0, |i| i + 1);
    before[start..].trim().chars().count() <= 25 && !before.trim_end().ends_with('(')
}

/// The moves of the next block that plays some, and their sisters: before "A1: ...", A2 and A3 are still to come too.
fn moves_to_come(blocks: &[Block], next: usize) -> HashSet<Move> {
    let mut out: HashSet<Move> = moves(&main_text(&blocks[next])).iter().map(key).collect();
    let Some((first, _)) = label(&blocks[next].text) else { return out };
    for block in blocks[next + 1..].iter().filter(|b| is_main(b)) {
        let Some((other, at)) = label(&block.text) else { continue };
        if other.len() < first.len() {
            break;
        }
        if other.len() == first.len() && other[..other.len() - 1] == first[..first.len() - 1] {
            out.extend(moves(&block.text[at..]).first().map(key));
        }
    }
    out
}

/// The mentions in the text of each block.
pub fn find(blocks: &[Block]) -> Vec<Vec<Range<usize>>> {
    let mut played: HashSet<Move> = HashSet::new();
    let mut seen: HashSet<Move> = HashSet::new();
    let mut now = 0;
    let mut out = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        if is_main(block) {
            let line = moves(&main_text(block));
            // a new branch (A2 after A1) undoes the moves of the one before it
            if let Some(first) = line.first() {
                played.retain(|m| m.0 < first.turn());
            }
            played.extend(line.iter().map(key));
            seen.extend(line.iter().map(key));
            now = line.last().map_or(now, Found::turn);
            out.push(Vec::new());
            continue;
        }
        if block.kind == Kind::Diagram {
            out.push(Vec::new());
            continue;
        }
        let next = (i + 1..blocks.len()).find(|&k| is_main(&blocks[k]) && !moves(&main_text(&blocks[k])).is_empty());
        // "After 18 gxf7 White is better:" / "b1) 18...♘xf7": the next line goes on from a move that only the text has
        let missing =
            next.and_then(|n| moves(&main_text(&blocks[n])).first().map(Found::turn)).filter(|t| *t != now + 1);
        let to_come = next.map_or_else(HashSet::new, |n| moves_to_come(blocks, n));
        let here = lines(&block.text);
        // the analysis may go on in the next paragraph: "Black had chosen 9...♕b8." / "For instance: 10 ♘bd2 ..."
        let later = blocks[i + 1..next.unwrap_or(blocks.len())].iter().map(|b| lines(&b.text)).find(|l| !l.is_empty());
        let mut mentions = Vec::new();
        for (x, line) in here.iter().enumerate() {
            let first = line.first();
            let before = &block.text[..line.range.start];
            let is_to_come = to_come.contains(first);
            // "10 ♕d2 is natural, when 10...♘b4 ...": with an answer it is analysis, and the move must be played
            let answers = |answer: &Line| {
                let first = answer.first();
                // "8...e5 (8...♖e8 is worse) 9 d5 ♘a5": the book will play 9 d5 too, but not what follows
                let only_to_come = is_to_come && answer.moves.iter().all(|m| to_come.contains(m));
                first.0 == line.turn_after() && !played.contains(first) && !only_to_come
            };
            let answered = here[x + 1..].iter().any(answers)
                || (!is_to_come && later.as_ref().is_some_and(|l| answers(&l[0])))
                || (!is_to_come && missing == Some(line.turn_after()) && !played.contains(first));
            let known = |m: &Move| played.contains(m) || (seen.contains(m) && m.0 + FAR < now);
            if !answered && line.moves.iter().all(known) {
                mentions.push(line.range.clone());
                continue;
            }
            // a paragraph with nothing but the move is a line of analysis
            let alone = here.len() == 1 && only_moves(&block.text);
            // "And Black is safe after 18...g6!!." and the diagram of it
            let shown = !is_to_come
                && blocks.get(i + 1).is_some_and(|b| b.kind == Kind::Diagram)
                && !block.text[line.range.end..].contains(char::is_alphanumeric);
            // a paragraph that begins with the move goes on with the analysis before it
            if answered || alone || shown || line.moves.len() > 1 || (!is_to_come && before.trim().is_empty()) {
                break;
            }
            // an alternative to the move just played, opening the sentence: a true variation
            let only_letter = letter(before).is_some_and(|(_, at)| at == before.len());
            if !is_to_come && (first.0 == now || only_letter) && opens_sentence(before) {
                break;
            }
            mentions.push(line.range.clone());
        }
        out.push(mentions);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::blocks::testing::{diagram, paragraph};

    fn mentions(marked: &[&str]) -> Vec<String> {
        let blocks: Vec<Block> = marked.iter().map(|m| paragraph(m)).collect();
        let found = find(&blocks);
        blocks.iter().zip(found).flat_map(|(b, ms)| ms.into_iter().map(|m| b.text[m].to_owned())).collect()
    }

    #[test]
    fn a_move_still_to_be_played() {
        let text = "This part is about the simple 6 dxe6, White’s usual choice.";
        assert_eq!(mentions(&["**5...e6!**", text, "**6 dxe6 ♘c6!**"]), ["6 dxe6"]);
    }

    #[test]
    fn analysis_is_not_a_mention() {
        for text in [
            "Now 6 dxe6 ♘c6 7 ♗e3 is good.",
            "The natural 6 dxe6 allows a strong reply, when 6...♘c6 is fine.",
            "6 g4 ♘xg4 and 7 ♗e3 wins.",
            "6 dxe6",
        ] {
            assert!(mentions(&["**5...e6!**", text, "**6 dxe6**"]).is_empty(), "{text}");
        }
    }

    #[test]
    fn what_the_game_will_play_is_no_answer() {
        let text = "Black could also hope for 6...♘c6 (others are worse) 7 ♗e3";
        let next = |line| mentions(&["**6 dxe6**", text, line]);
        assert_eq!(next("**6...♘c6 7 ♗e3 a6**").len(), 2);
        assert!(next("**6...♘c6 7 a3**").is_empty());
    }

    #[test]
    fn a_move_with_its_diagram_is_analysis() {
        let text = "Here everybody would expect Black to choose 6...♗e6.";
        let mut blocks = vec![paragraph("**6 dxe6**"), paragraph(text), paragraph("**6...fxe6**")];
        assert_eq!(find(&blocks)[1].len(), 1);
        blocks.insert(2, diagram("8/8/8/8/8/8/8/8 w - - 0 1"));
        assert!(find(&blocks)[1].is_empty());
    }

    #[test]
    fn the_next_line_may_go_on_from_the_text() {
        let blocks = ["**17...♘e5**", "After 18 gxf7 White is better:", "**b1) 18...♘xf7**"];
        assert!(mentions(&blocks).is_empty());
    }

    #[test]
    fn sisters_of_the_next_label() {
        let blocks = [
            "**7...♔xf7**",
            "Just one move, 8 ♘e2!, keeps White safe.",
            "**A1: 8 d5?**",
            "**A2: 8 ♗e3?**",
            "**A3: 8 ♘e2!**",
        ];
        assert_eq!(mentions(&blocks), ["8 ♘e2!"]);
    }
}
