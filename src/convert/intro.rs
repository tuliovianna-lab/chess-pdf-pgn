//! Introductions: running text with diagrams and the line that leads to them written in a sentence ("This position can
//! be reached with the move order 1 d4 ♘f6 2 c4 g6"). When the line reaches the diagram, it becomes the moves of the
//! game, and the text stays around each diagram.

use std::collections::BTreeMap;

use super::{
    blocks::{Block, Kind},
    notation::{Found, moves},
    prose::{self, Passage, add},
};
use crate::{
    review::{Note, Topic},
    tree::{Game, NodeId},
};

/// The stretches of moves with numbers in order.
fn lines(blocks: &[Block]) -> Vec<Vec<Found>> {
    let mut out: Vec<Vec<Found>> = Vec::new();
    for block in blocks {
        let found = moves(&block.text);
        out.extend(found.chunk_by(|a, b| a.turn() + 1 == b.turn()).map(<[Found]>::to_vec));
    }
    out
}

/// Plays a line until it reaches a position. The game does not change when it never does.
fn reach(game: &mut Game, from: NodeId, line: &[Found], placement: &str) -> Option<NodeId> {
    let mut trial = game.clone();
    let mut at = from;
    for found in line {
        at = trial.play(at, &found.san)?;
        if trial.placement(at) == placement {
            *game = trial;
            return Some(at);
        }
    }
    None
}

/// Makes a game from the diagrams of a section without one. The first needs a line from move 1, and the others a line
/// that goes on from the diagram before. `None` when no diagram finds its place.
pub fn from_diagrams(blocks: &[Block]) -> Option<(Game, Vec<Note>)> {
    let lines = lines(blocks);
    let mut game = Game::new();
    let mut places: BTreeMap<usize, NodeId> = BTreeMap::new();
    let mut at = Game::ROOT;
    for (i, block) in blocks.iter().enumerate() {
        let Some(placement) = block.placement() else { continue };
        let next = game.turn(at) + 1;
        let found = lines.iter().filter(|l| l[0].turn() == next).find_map(|l| reach(&mut game, at, l, placement));
        if let Some(node) = found {
            places.insert(i, node);
            at = node;
        }
    }
    if places.is_empty() {
        return None;
    }
    let mut notes = Vec::new();
    let mut groups: Vec<(NodeId, Vec<Passage>)> = vec![(Game::ROOT, Vec::new())];
    for (i, passage) in prose::passages(blocks).into_iter().enumerate() {
        if let Some(&place) = places.get(&i) {
            groups.push((place, Vec::new()));
        } else if blocks[i].kind != Kind::Diagram {
            groups.last_mut().expect("there is always one group").1.push(passage);
        }
    }
    for (node, group) in groups {
        let (text, noise) = prose::join(&group);
        notes.extend(noise.into_iter().map(|(page, text)| Note { page, topic: Topic::Noise, text }));
        let text = add(game.after(node), &text);
        *game.after_mut(node) = text;
    }
    Some((game, notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        convert::blocks::testing::{diagram, paragraph},
        convert::prose::finished,
    };

    #[test]
    fn the_line_of_the_sentence_leads_to_the_diagram() {
        let blocks = [
            paragraph("This position comes from 1 e4 e5 2 ♘f3 ♘c6, as everyone knows."),
            diagram("rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2"),
            paragraph("Black is fine."),
        ];
        let (game, _) = from_diagrams(&blocks).unwrap();
        let last = *game.main_line().last().unwrap();
        assert_eq!((game.san(last), finished(game.after(last)).as_str()), ("Nf3", "Black is fine."));
        assert!(finished(game.after(Game::ROOT)).starts_with("This position comes from 1 e4 e5 2 Nf3 Nc6"));
        assert!(from_diagrams(&[blocks[2].clone(), blocks[1].clone()]).is_none());
    }
}
