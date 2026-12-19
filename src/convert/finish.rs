//! The last touches on a game: labels of the variations, diagrams and paragraphs.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::{
    blocks::{Block, Kind},
    notation::{bare, label, moves, with_letters},
    prose::{finished, tidy},
    skeleton::Place,
};
use crate::{
    review::{Note, Topic},
    tree::{Game, NodeId},
};

/// How `ChessBase` marks a diagram in a comment.
const DIAGRAM: &str = "[#]";

/// Writes each label ("A1:") before the first move of its variation. Returns the ones without a place.
pub fn add_labels(game: &mut Game, blocks: &[Block], places: &BTreeMap<usize, Place>) -> Vec<Note> {
    let mut found: HashMap<String, NodeId> = HashMap::new();
    let mut notes = Vec::new();
    for (i, block) in blocks.iter().enumerate().filter(|(_, b)| b.kind != Kind::Diagram) {
        let Some((name, at)) = label(&block.text) else { continue };
        let known = places.get(&i).map(|p| p.first);
        if found.contains_key(name) || (known.is_none() && block.kind == Kind::Paragraph && !block.starts_bold()) {
            continue;
        }
        let Some(node) = known.or_else(|| find_labelled(game, &found, name, &block.text[at..])) else {
            let text = with_letters(&block.text).chars().take(60).collect();
            notes.push(Note { page: block.page, topic: Topic::LabelUnplaced, text });
            continue;
        };
        found.insert(name.to_owned(), node);
        let label = format!("{name}:");
        let before = game.before_mut(node);
        if !before.split_whitespace().any(|w| w == label) {
            *before = tidy(format!("{before} {label}").trim());
        }
    }
    notes
}

/// The move that a label names, inside the variation of the label above it: A before A1. Only when there is one.
fn find_labelled(game: &Game, found: &HashMap<String, NodeId>, name: &str, text: &str) -> Option<NodeId> {
    let first = moves(text).into_iter().next()?;
    let above = (1..name.len()).rev().find_map(|n| found.get(&name[..n]));
    let mut nodes: Vec<NodeId> = game
        .in_order()
        .into_iter()
        .filter(|&n| game.move_number(n) == Some((first.number, first.black)) && bare(game.san(n)) == bare(&first.san))
        .filter(|&n| above.is_none_or(|a| n == *a || game.path(n).contains(a)))
        .collect();
    let deviations = |&node: &NodeId| game.path(node).into_iter().filter(|&n| game.is_alternative(n)).count();
    let least = nodes.iter().map(deviations).min()?;
    nodes.retain(|n| deviations(n) == least);
    if nodes.len() == 1 { nodes.pop() } else { None }
}

/// Writes the comments as they go to the PGN and marks the diagrams in them. Returns the diagrams without a place.
pub fn finish(game: &mut Game, blocks: &[Block]) -> Vec<Note> {
    for node in game.nodes() {
        let (before, after) = (finished(game.before(node)), finished(game.after(node)));
        *game.before_mut(node) = before;
        *game.after_mut(node) = after;
    }
    mark_diagrams(game, blocks)
}

/// Marks the move after which the book prints each diagram. Only the exact position counts: an almost equal one may be
/// a mistake of the diagram or a missing move, and there is no way to know which.
fn mark_diagrams(game: &mut Game, blocks: &[Block]) -> Vec<Note> {
    let order = game.in_order();
    let mut positions: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, &node) in order.iter().enumerate() {
        positions.entry(game.placement(node)).or_default().push(i);
    }
    let mut notes = Vec::new();
    let mut last = 0;
    for block in blocks {
        let Some(placement) = block.placement() else { continue };
        let Some(places) = positions.get(placement) else {
            notes.push(Note { page: block.page, topic: Topic::DiagramUnplaced, text: placement.to_owned() });
            continue;
        };
        // a repeated position: the one nearest to the diagram before it
        let place = *places.iter().min_by_key(|i| i.abs_diff(last)).expect("a known position has a place");
        last = place;
        let node = order[place];
        let siblings = game.parent(node).map_or(&[][..], |p| game.children(p));
        // ChessBase shows what comes after the mark only after the alternatives to the move: with them, it ends the
        // comment
        let at_end = siblings.len() > 1 && siblings[0] == node;
        let comment = game.after_mut(node);
        if !comment.contains(DIAGRAM) {
            let text = if at_end { format!("{comment} {DIAGRAM}") } else { format!("{DIAGRAM} {comment}") };
            text.trim().clone_into(comment);
        }
    }
    notes
}

/// How many of the diagrams are positions of the game.
pub fn count_diagrams(game: &Game, blocks: &[Block]) -> usize {
    let positions: HashSet<String> = game.nodes().map(|n| game.placement(n)).collect();
    blocks.iter().filter_map(Block::placement).filter(|p| positions.contains(*p)).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        convert::blocks::testing::{diagram, paragraph},
        pgn,
    };

    fn game(line: &str) -> Game {
        pgn::read(line).unwrap().remove(0)
    }

    #[test]
    fn diagrams_go_before_or_after_the_comment() {
        let mut g = game("1. e4 {Others are weaker:} (1. d4) 1... e5 {Solid.} *");
        let line: Vec<NodeId> = g.main_line().into_iter().filter(|n| *n != Game::ROOT).collect();
        let blocks: Vec<Block> = line.iter().map(|&n| diagram(&format!("{} w - - 0 1", g.placement(n)))).collect();
        assert_eq!(count_diagrams(&g, &blocks), 2);
        assert!(finish(&mut g, &blocks).is_empty());
        assert_eq!((g.after(line[0]), g.after(line[1])), ("Others are weaker: [#]", "[#] Solid."));
        assert_eq!(finish(&mut g, &[diagram("8/8/8/8/8/8/8/8 w - - 0 1")]).len(), 1);
    }

    #[test]
    fn labels_by_move() {
        let mut g = game("1. e4 e5 2. Nf3 (2. f4 exf4 3. Nf3) 2... Nc6 3. Bb5 *");
        let blocks = ["**A: 2 f4**", "**A1: 3 ♘f3**", "**B: 2 ♘f3**", "**C: 2 d4**"].map(paragraph);
        let notes = add_labels(&mut g, &blocks, &BTreeMap::new());
        assert_eq!(notes.len(), 1);
        let text = pgn::write(&g);
        assert!(text.contains("{B:} 2. Nf3 ({A:} 2. f4 exf4 {A1:} 3. Nf3)"), "{text}");
    }
}
