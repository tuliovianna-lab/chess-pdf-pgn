//! Guards against lost text: compares the words and the moves of the book with what came out.

use std::collections::{HashMap, HashSet};

use super::{analysis::Analysis, notation::written, prose::Passage};
use crate::tree::Game;

/// How many times each word of three letters or more, and each move, is in the texts. A move is named by its piece and
/// the square where it goes, because books and PGN write the rest in different ways.
#[derive(Default)]
struct Count(HashMap<String, usize>);

impl Count {
    fn add(&mut self, text: &str) {
        let mut at = 0;
        for found in written(text) {
            self.words(&text[at..found.range.start]);
            *self.0.entry(destination(&found.san)).or_default() += 1;
            at = found.range.end;
        }
        self.words(&text[at..]);
    }

    fn words(&mut self, text: &str) {
        for word in text.split(|c: char| !c.is_alphabetic()).filter(|w| w.chars().count() >= 3) {
            // "♕xf3 mate" comes out as Qxf3#
            let word = word.to_lowercase();
            if word != "mate" {
                *self.0.entry(word).or_default() += 1;
            }
        }
    }
}

/// "Nf6" for "Nbxf6+". The space keeps it apart from the words.
fn destination(san: &str) -> String {
    let san = san.trim_end_matches(['+', '#']);
    let body = san.split('=').next().unwrap_or(san);
    let piece = san.chars().next().filter(char::is_ascii_uppercase);
    match piece {
        Some('O') => format!(" {san}"),
        _ => format!(" {}{}", piece.map(String::from).unwrap_or_default(), &body[body.len().saturating_sub(2)..]),
    }
}

/// The passages with some word or move that did not come out, with what is missing.
pub fn lost(passages: &[Passage], read: &Analysis) -> Vec<(u32, String)> {
    let game = &read.game;
    let mut out = Count::default();
    for node in game.nodes() {
        out.add(game.before(node));
        out.add(game.after(node));
        if node != Game::ROOT {
            *out.0.entry(destination(game.san(node))).or_default() += 1;
        }
    }
    read.loose.iter().for_each(|(_, text)| out.add(text));
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut lost = Vec::new();
    for passage in passages {
        let mut count = Count::default();
        count.add(&passage.text);
        let mut missing: HashSet<String> = HashSet::new();
        for (word, n) in count.0 {
            let there = out.0.get(&word).copied().unwrap_or(0);
            // a move written twice may come out once, because the tree joins the two
            if word.starts_with(' ') && there > 0 {
                continue;
            }
            let used = used.entry(word.clone()).or_default();
            *used += n;
            if there < *used {
                missing.insert(word.trim().to_owned());
            }
        }
        if !missing.is_empty() {
            let mut missing: Vec<String> = missing.into_iter().collect();
            missing.sort();
            lost.push((passage.page, missing.join(", ")));
        }
    }
    lost
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::analysis::analyze;

    #[test]
    fn missing_words_and_moves() {
        let passage = |text: &str| Passage { page: 7, text: text.to_owned(), ..Passage::default() };
        let read = analyze(&Game::new(), &[], None, &[passage("1 e4 e5 is solid, and 1...c5 is sharp.")]);
        assert!(lost(&[passage("1 e4 e5 is solid, and 1...c5 is sharp.")], &read).is_empty());
        assert_eq!(lost(&[passage("1 e4 c5 is very sharp, sharp 2 ♘f3")], &read), [(7, "Nf3, sharp, very".to_owned())]);
    }
}
