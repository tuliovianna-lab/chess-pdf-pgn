//! Where the sublines and the letters of a book in two levels come from.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashSet, VecDeque},
};

use super::{
    analysis::analyze,
    blocks::Block,
    notation::{Found, bare, letter, moves},
    prose::{Passage, add},
    skeleton::{Place, play_line, playable},
    sublines::without_letter,
};
use crate::tree::{Game, NodeId};

/// The moves of a subline.
pub fn moves_of(block: &Block) -> Vec<Found> {
    moves(without_letter(&block.text))
}

/// The first moves of a text, as long as the numbers follow and before the first parenthesis.
pub fn first_moves(text: &str) -> Vec<Found> {
    let mut found = moves(text.split(['(', '[']).next().unwrap_or_default());
    let end = (1..found.len()).find(|&i| found[i].turn() != found[i - 1].turn() + 1).unwrap_or(found.len());
    found.truncate(end);
    found
}

/// "14 h5!?" that is a move of Black: the dots are missing.
pub fn other_side(line: &[Found]) -> Vec<Found> {
    match line.first() {
        Some(first) if !first.black => line.iter().map(|f| f.clone().with_turn(f.turn() + 1)).collect(),
        _ => Vec::new(),
    }
}

/// Whether the whole line can be played after a move, with the right numbers.
pub fn follows(game: &Game, node: NodeId, line: &[Found]) -> bool {
    line.first().is_some_and(|f| game.turn(node) + 1 == f.turn()) && playable(game.board(node), line) == line.len()
}

/// The move of the current line that a line comes from: it goes on from there, or is an alternative to a move before.
pub fn ancestor(game: &Game, node: NodeId, line: &[Found]) -> Option<NodeId> {
    let first = line.first()?.turn();
    std::iter::successors(Some(node), |&n| game.parent(n))
        .find(|&n| game.turn(n) < first)
        .filter(|&n| follows(game, n, line))
}

/// Plays a subline after a move. The letter goes before its first move.
pub fn hang_one(game: &mut Game, parent: NodeId, block: &Block) -> Option<Place> {
    let nodes = play_line(game, parent, &moves_of(block));
    let (first, last) = (*nodes.first()?, *nodes.last()?);
    if let Some((letter, _)) = letter(&block.text).filter(|_| game.before(first).is_empty()) {
        *game.before_mut(first) = format!("{letter})");
    }
    Some(Place { first, last })
}

/// Hangs the sublines that come from the game or from another subline. The ones that come from a variation of the text,
/// or from another letter ("b3)"), wait for the assembly, which gets to it.
pub fn hang(game: &mut Game, blocks: &[Block], places: &mut BTreeMap<usize, Place>) {
    let mut at = Game::ROOT;
    for (i, block) in blocks.iter().enumerate() {
        if let Some(place) = places.get(&i) {
            at = place.last;
        } else if block.is_subline && letter(&block.text).is_none_or(|(l, _)| l.len() == 1) {
            let place = ancestor(game, at, &moves_of(block)).and_then(|parent| hang_one(game, parent, block));
            if let Some(place) = place {
                places.insert(i, place);
                at = place.last;
            }
        }
    }
}

/// "16 ♘xc5? ♘xe4!" / "16...♕c7": the book does not go on with a refuted move, already answered with "!". If a sister
/// without "?" takes the line, it comes from her.
pub fn not_refuted(game: &Game, node: NodeId, line: &[Found]) -> NodeId {
    let has = |n: NodeId, nags: &[u8]| game.nags(n).iter().any(|x| nags.contains(x));
    let refuted = has(node, &[2, 4]) && game.children(node).iter().any(|&c| has(c, &[1, 3]));
    let Some(parent) = game.parent(node).filter(|_| refuted) else { return node };
    let sister = game.children(parent).iter().find(|&&n| n != node && !has(n, &[2, 4, 6]) && follows(game, n, line));
    sister.copied().unwrap_or(node)
}

/// Looks in the tree for where a letter or a subline comes from.
pub struct Origin<'a> {
    pub game: &'a Game,
    /// Moves of the book that the text has not reached yet.
    pub to_come: &'a HashSet<NodeId>,
}

impl Origin<'_> {
    fn is_open(&self, node: NodeId) -> bool {
        !self.to_come.contains(&node)
    }

    /// The last move with the position of a diagram.
    pub fn at_diagram(&self, placement: &str, line: &[Found]) -> Option<NodeId> {
        let here =
            |n: &NodeId| self.is_open(*n) && follows(self.game, *n, line) && self.game.placement(*n) == placement;
        self.game.in_order().into_iter().rev().find(here)
    }

    /// The place where the line leads to the position of a diagram printed right after it: the strongest proof.
    pub fn leads_to(&self, placement: &str, line: &[Found]) -> Option<NodeId> {
        let leads = |n: &NodeId| {
            if !follows(self.game, *n, line) {
                return false;
            }
            let mut trial = self.game.clone();
            let end = line.iter().try_fold(*n, |at, f| trial.play(at, &f.san));
            end.is_some_and(|n| trial.placement(n) == placement)
        };
        self.game.in_order().into_iter().rev().find(leads)
    }

    /// From `base` on, the move of the last diagram, or the newest variation where the line fits, as close to its main
    /// line as possible: "c) 10...♘fd7 11 exd6 (11 0-0 ...)" goes on with 11 exd6, and not with the parenthesis.
    pub fn after_base(&self, base: NodeId, line: &[Found], diagram: Option<&str>) -> Option<NodeId> {
        let game = self.game;
        let rank = |n: NodeId| {
            let mut path = game.path(n);
            if base != Game::ROOT {
                let start = path.iter().position(|&x| x == base)?;
                path.drain(..=start);
            }
            let top = path.first().copied().unwrap_or(n);
            let deviations = path.iter().skip(1).filter(|&&x| game.is_alternative(x)).count();
            let printed = diagram.is_some_and(|d| game.placement(n) == d);
            Some((printed, top, Reverse(deviations), n))
        };
        let fits = |n: &NodeId| (self.is_open(*n) || *n == base) && follows(game, *n, line);
        game.nodes().filter(fits).filter_map(rank).max().map(|r| r.3)
    }

    /// "a2) Most games go 15 ♗c3 ♖d7!" / "16 ♔g1!": a subline without a letter goes on with the last one.
    /// Looks in the variation that the letter opened, its main line first.
    pub fn after_letter(&self, place: NodeId, first: &Found, line: &[Found]) -> Option<NodeId> {
        let start = self.game.children(place).iter().find(|&&c| bare(self.game.san(c)) == bare(&first.san))?;
        let mut queue = VecDeque::from([*start]);
        while let Some(node) = queue.pop_front() {
            if self.is_open(node) && follows(self.game, node, line) {
                return Some(node);
            }
            if self.game.turn(node) + 1 < line[0].turn() {
                queue.extend(self.game.children(node));
            }
        }
        None
    }

    /// Among the moves after which the first one of a letter is possible, the one that leaves fewer moves in the text.
    /// The preferred ones come first, and then the newest ones after `base`.
    pub fn of_letter(
        &self,
        preferred: &[Option<NodeId>],
        base: NodeId,
        first: &[Found],
        left: impl Fn(NodeId) -> usize,
    ) -> Option<NodeId> {
        let fits = |n: &NodeId| follows(self.game, *n, first);
        let mut nodes: Vec<NodeId> = Vec::new();
        let newer = self.game.in_order().into_iter().rev().filter(|&n| n > base && self.is_open(n));
        for node in preferred.iter().copied().flatten().chain(newer).filter(fits) {
            if !nodes.contains(&node) {
                nodes.push(node);
            }
        }
        let mut best = None;
        for node in nodes.into_iter().take(16) {
            let count = left(node);
            if best.is_none_or(|(least, _)| count < least) {
                best = Some((count, node));
            }
            if count == 0 {
                break;
            }
        }
        best.map(|b| b.1)
    }
}

/// "Instead, the quiet 17 ♔g1 is better for White:" / "c1) 17...♗e6 ...": the letter comes from a move that
/// the text only mentioned. When the passage fits whole after it, the move becomes a variation.
pub fn from_mention(
    game: &mut Game,
    text_before: &str,
    first: &Found,
    to_come: &HashSet<NodeId>,
    passage: &Passage,
) -> Option<(NodeId, Found)> {
    for mention in moves(text_before).into_iter().rev().filter(|m| m.turn() + 1 == first.turn()) {
        let mut nodes = game.in_order();
        nodes.retain(|n| !to_come.contains(n) && game.turn(*n) + 1 == mention.turn());
        for node in nodes.into_iter().rev() {
            let Some(mv) = game.legal(node, &mention.san) else { continue };
            let mut path = game.moves_to(node);
            path.push(mv);
            if analyze(game, &path, None, std::slice::from_ref(passage)).missing == 0 {
                let node = *play_line(game, node, std::slice::from_ref(&mention)).first()?;
                return Some((node, mention));
            }
        }
    }
    None
}

/// The sentence that mentions the move, when it ends the comment where it is, goes before the move.
pub fn move_sentence(game: &mut Game, node: NodeId, mention: &Found) {
    for other in game.in_order().into_iter().filter(|n| *n != node) {
        let comment = game.after(other).to_owned();
        let is_it = |m: &Found| m.numbered && m.turn() == mention.turn() && m.san == mention.san;
        let Some(found) = moves(&comment).into_iter().find(is_it) else { continue };
        let start = sentence_start(&comment[..found.range.start]);
        let sentence = comment[start..].trim();
        // a sentence that ends and is followed by another does not end the comment
        let goes_on = |part: &str| {
            part.char_indices().any(|(i, c)| {
                let after = &part[i + c.len_utf8()..];
                ".!?".contains(c) && after.starts_with(char::is_whitespace) && !after.trim().is_empty()
            })
        };
        let rest = format!("{}{}", &comment[start..found.range.start], &comment[found.range.end..]);
        if goes_on(&rest.replace("...", "")) || sentence.chars().count() > 160 {
            continue;
        }
        comment[..start].trim().clone_into(game.after_mut(other));
        let before = add(sentence, game.before(node));
        *game.before_mut(node) = before;
        return;
    }
}

/// Where the last sentence of a text begins.
fn sentence_start(text: &str) -> usize {
    let mut start = 0;
    for (i, _) in text.char_indices().filter(|(_, c)| ".!?:;".contains(*c)) {
        let after = &text[i + 1..];
        let after = after.strip_prefix(['"', '\'', '”', '’', ')']).unwrap_or(after);
        if after.starts_with(char::is_whitespace) {
            start = text.len() - after.trim_start().len();
        }
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::blocks::testing::paragraph;

    fn game(line: &str) -> (Game, NodeId) {
        let mut game = Game::new();
        let at = line.split(' ').fold(Game::ROOT, |at, m| game.play(at, m).unwrap());
        (game, at)
    }

    #[test]
    fn sublines_hang_from_the_game_and_nested_letters_wait() {
        let (mut g, at) = game("e4 e5");
        let first = g.path(at)[0];
        let blocks = ["**1 e4 e5**", "b3) 2 ♘f3 ♘c6", "a) 2 ♘c3 ♘c6", "3 ♗c4"]
            .map(|t| Block { is_subline: !t.starts_with('*'), ..paragraph(t) });
        let mut places = BTreeMap::from([(0, Place { first, last: at })]);
        hang(&mut g, &blocks, &mut places);
        assert_eq!(places.keys().copied().collect::<Vec<_>>(), [0, 2, 3]);
        assert_eq!((g.before(places[&2].first), g.turn(places[&3].last)), ("a)", 6));
    }

    #[test]
    fn a_subline_does_not_go_on_with_a_refuted_move() {
        let (mut g, e5) = game("e4 e5");
        let good = g.play(e5, "Nf3").unwrap();
        let bad = g.play(e5, "Qh5").unwrap();
        let answer = g.play(bad, "Nc6").unwrap();
        g.nags_mut(bad).push(2);
        g.nags_mut(answer).push(1);
        let line = moves("2...♘c6");
        assert_eq!((not_refuted(&g, bad, &line), not_refuted(&g, good, &line)), (good, good));
    }

    #[test]
    fn a_letter_goes_where_more_of_it_fits() {
        let (mut g, e5) = game("e4 e5");
        let f4 = g.play(e5, "f4").unwrap();
        let nf3 = g.play(e5, "Nf3").unwrap();
        let passage = Passage { text: "a) 2...♘c6 3 ♗b5 a6 4 ♗a4 ♘f6 5 0-0".to_owned(), ..Passage::default() };
        let origin = Origin { game: &g, to_come: &HashSet::new() };
        let left = |n| analyze(&g, &g.moves_to(n), None, std::slice::from_ref(&passage)).missing;
        assert_eq!(origin.of_letter(&[Some(f4)], Game::ROOT, &moves("2...♘c6"), left), Some(nf3));
    }

    #[test]
    fn a_subline_goes_on_with_the_last_letter() {
        let (mut g, e5) = game("e4 e5");
        for line in [["Nf3", "Nc6"], ["Nc3", "Nc6"]] {
            line.iter().fold(e5, |at, m| g.play(at, m).unwrap());
        }
        let origin = Origin { game: &g, to_come: &HashSet::new() };
        let place = origin.after_letter(e5, &moves("2 ♘c3")[0], &moves("3 ♗c4")).unwrap();
        assert_eq!(g.san(g.parent(place).unwrap()), "Nc3");
    }

    #[test]
    fn a_letter_may_come_from_a_mentioned_move() {
        let (mut g, at) = game("e4 e5 Nf3");
        let text = "Solid. Instead, the simple 2 ♗c4 is good:";
        text.clone_into(g.after_mut(at));
        let passage = Passage { text: "a) 2...♘f6 3 ♗xf7+ ♔xf7".to_owned(), ..Passage::default() };
        let (node, mention) = from_mention(&mut g, text, &moves("2...♘f6")[0], &HashSet::new(), &passage).unwrap();
        move_sentence(&mut g, node, &mention);
        assert_eq!(g.san(node), "Bc4");
        assert_eq!((g.after(at), g.before(node)), ("Solid.", "Instead, the simple 2 ♗c4 is good:"));
    }
}
