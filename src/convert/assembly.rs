//! Puts a section together in two steps, so that no paragraph leaves its place:
//! 1. the skeleton, with nothing but the moves that were played;
//! 2. each group of paragraphs between two played moves is read on its own and tied to the move before it.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::{
    analysis::{Analysis, analyze, analyze_fragment},
    blocks::{Block, Kind},
    check,
    mentions::{self, FAR},
    notation::{Found, has_word, letter, moves, written},
    origins::{self, Origin},
    prose::{self, Passage, add, tidy},
    skeleton::{self, Place, Skeleton, starting_fen},
};
use crate::{
    review::{Note, Topic},
    tree::{Game, NodeId},
};

/// A section as a game.
#[derive(Clone, Debug)]
pub struct Assembled {
    pub game: Game,
    /// Where the moves of each block went, by its index.
    pub places: BTreeMap<usize, Place>,
    pub notes: Vec<Note>,
}

/// Puts a section together. `start` is the diagram of its starting position, and `dots` tells whether the book writes
/// "12. Nf3" and not "12 Nf3". `None` when there is nothing to read in it.
pub fn assemble(mut blocks: Vec<Block>, start: Option<usize>, dots: bool) -> Option<Assembled> {
    for block in &mut blocks {
        block.text = prose::one_line(&block.text);
        for run in &mut block.runs {
            run.text = run.text.replace('\n', " ");
        }
    }
    let skeleton = match skeleton::assemble(&mut blocks, start) {
        Some(skeleton) => skeleton,
        None => fragment(&mut blocks, start)?,
    };
    let mut assembler = Assembler::new(blocks, start, skeleton, dots);
    for i in (0..assembler.blocks.len()).filter(|&i| Some(i) != start) {
        assembler.block(i);
    }
    assembler.close(None);
    for (node, mention) in std::mem::take(&mut assembler.mentioned) {
        origins::move_sentence(&mut assembler.game, node, &mention);
    }
    let Assembler { game, places, notes, .. } = assembler;
    Some(Assembled { game, places, notes })
}

/// A section whose moves do not make a line, as a fragment that starts from a diagram or a chapter without a game: all
/// of it is read as analysis.
fn fragment(blocks: &mut [Block], start: Option<usize>) -> Option<Skeleton> {
    let game = start.and_then(|i| blocks[i].placement()).and_then(|placement| from_diagram(placement, blocks));
    if !blocks.iter().any(|b| !b.text.trim().is_empty()) {
        return None;
    }
    for block in blocks.iter_mut() {
        block.set_bold(false);
        block.is_subline = false;
    }
    Some(Skeleton {
        game: game.unwrap_or_default(),
        places: BTreeMap::new(),
        unplaced: Vec::new(),
        deduced: Vec::new(),
        renumbered: Vec::new(),
    })
}

/// The game that starts from a diagram: with the first move of the text that is possible there, or else with the side
/// that "White to play" tells.
fn from_diagram(placement: &str, blocks: &[Block]) -> Option<Game> {
    let says = |side: &str| {
        let phrases = [format!("{side} to play"), format!("{side} to move")];
        blocks.iter().any(|b| phrases.iter().any(|p| b.text.trim_start().starts_with(p.as_str())))
    };
    let black = if says("Black") { Some(true) } else { says("White").then_some(false) };
    let fits = |first: &Found| {
        let game = Game::from_fen(&starting_fen(placement, first.turn(), Some(&first.san)))?;
        game.legal(Game::ROOT, &first.san).map(|_| game)
    };
    let mut firsts = blocks.iter().flat_map(|b| moves(&b.text)).filter(|m| m.numbered && m.number > 0);
    firsts.find_map(|m| fits(&m).filter(|_| black.is_none_or(|b| b == m.black))).or_else(|| {
        let turn = 2 + u32::from(black == Some(true));
        Game::from_fen(&starting_fen(placement, turn, None))
    })
}

struct Assembler {
    blocks: Vec<Block>,
    passages: Vec<Passage>,
    game: Game,
    places: BTreeMap<usize, Place>,
    notes: Vec<Note>,
    dots: bool,
    two_levels: bool,
    /// Moves of the lines in the book, and the ones the text has not reached yet.
    lines: HashSet<NodeId>,
    to_come: HashSet<NodeId>,
    /// Paragraphs waiting for the next move.
    group: Vec<Passage>,
    /// The move they belong to.
    at: NodeId,
    /// Whether there is no game, only text with moves.
    is_fragment: bool,
    /// The last move of the game itself, and the one its block starts from.
    anchor: NodeId,
    base: NodeId,
    /// Where the letters of each level come from: "" for "a)", "c" for "c1)".
    sisters: HashMap<String, NodeId>,
    /// Where the last letter comes from, with its first move.
    last_letter: Option<(NodeId, Found)>,
    /// Moves that the text mentions and a letter goes on from.
    mentioned: Vec<(NodeId, Found)>,
}

impl Assembler {
    fn new(blocks: Vec<Block>, start: Option<usize>, skeleton: Skeleton, dots: bool) -> Self {
        let Skeleton { mut game, mut places, unplaced, deduced, renumbered } = skeleton;
        let two_levels = blocks.iter().any(|b| b.is_subline);
        if two_levels {
            origins::hang(&mut game, &blocks, &mut places);
        }
        let lines: HashSet<NodeId> = places.values().flat_map(|p| game.path(p.last)).collect();
        let mut passages = prose::passages(&blocks);
        for (i, (passage, found)) in passages.iter_mut().zip(mentions::find(&blocks)).enumerate() {
            // the passage may have the mark of a paragraph before the text
            let shift = passage.text.len() - blocks[i].text.len();
            passage.mentions = found.into_iter().map(|m| m.start + shift..m.end + shift).collect();
            if Some(i) == start {
                passage.placement = None;
            }
        }
        let note = |topic| move |(page, text): (u32, String)| Note { page, topic, text };
        let mut notes: Vec<Note> = unplaced.into_iter().map(note(Topic::PlayedUnplaced)).collect();
        notes.extend(deduced.into_iter().map(note(Topic::Deduced)));
        notes.extend(renumbered.into_iter().map(note(Topic::Renumbered)));
        Self {
            is_fragment: places.is_empty(),
            blocks,
            passages,
            game,
            places,
            notes,
            dots,
            two_levels,
            to_come: lines.clone(),
            lines,
            group: Vec::new(),
            at: Game::ROOT,
            anchor: Game::ROOT,
            base: Game::ROOT,
            sisters: HashMap::new(),
            last_letter: None,
            mentioned: Vec::new(),
        }
    }

    fn note(&mut self, topic: Topic, found: Vec<(u32, String)>) {
        self.notes.extend(found.into_iter().map(|(page, text)| Note { page, topic, text }));
    }

    fn block(&mut self, i: usize) {
        let is_subline = self.blocks[i].is_subline;
        if self.two_levels && !self.places.contains_key(&i) && self.blocks[i].kind != Kind::Diagram {
            self.letter(i);
        }
        let mut place = self.places.get(&i).copied();
        if place.is_none() && is_subline {
            place = self.late_subline(i);
        }
        let Some(Place { first, last }) = place else {
            self.group.push(self.passages[i].clone());
            return;
        };
        self.close(Some(first));
        self.at = last;
        let before = self.game.parent(first).unwrap_or(Game::ROOT);
        if is_subline {
            if let Some((letter, _)) = letter(&self.blocks[i].text) {
                self.sisters.entry(letter[..letter.len() - 1].to_owned()).or_insert(before);
                self.sisters.retain(|level, _| level.len() < letter.len());
            }
        } else {
            self.anchor = last;
            self.base = before;
            self.sisters.clear();
        }
        for node in self.game.path(last) {
            self.to_come.remove(&node);
        }
        // the normal text in the same paragraph comes after the bold moves
        let block = &self.blocks[i];
        if block.runs.iter().any(|r| r.bold) {
            let rest: String = block.runs.iter().filter(|r| !r.bold).map(|r| r.text.as_str()).collect();
            if has_word(&rest) || rest.contains(|c: char| c.is_ascii_digit()) {
                let mut rest = Block { kind: Kind::Paragraph, text: rest, ..block.clone() };
                rest.runs.retain(|r| !r.bold);
                let text = rest.text.clone();
                self.group.extend(prose::passages(&[rest]).into_iter().map(|p| Passage { text: text.clone(), ..p }));
            }
        }
    }

    fn last_diagram(&self) -> Option<String> {
        self.group.iter().rev().find_map(|p| p.placement.clone())
    }

    /// Writes the paragraphs of the group. A diagram with the position of the game brings the reader back to it: the
    /// analysis after it starts over from there.
    fn close(&mut self, next: Option<NodeId>) {
        let here = self.game.placement(self.at);
        let mut parts: Vec<Vec<Passage>> = vec![Vec::new()];
        for passage in std::mem::take(&mut self.group) {
            if passage.placement.as_ref() == Some(&here) {
                parts.push(Vec::new());
            }
            parts.last_mut().expect("there is always one part").push(passage);
        }
        let last = parts.len() - 1;
        for (i, part) in parts.into_iter().enumerate() {
            self.close_part(part, next.filter(|_| i == last));
        }
    }

    fn close_part(&mut self, mut part: Vec<Passage>, next: Option<NodeId>) {
        part.retain(|p| !p.text.is_empty() || p.placement.is_some());
        // the text without moves goes straight to the last move
        let first = part.iter().position(has_moves).unwrap_or(part.len());
        let analysis = prose::mended(part.split_off(first));
        let (text, noise) = prose::join(&part);
        self.note(Topic::Noise, noise);
        self.write(self.at, &text);
        if analysis.is_empty() {
            return;
        }
        let next = next.filter(|&n| self.game.parent(n) == Some(self.at));
        let path = self.game.moves_to(self.at);
        let read = if self.is_fragment {
            analyze_fragment(&self.game, &analysis)
        } else {
            analyze(&self.game, &path, next.and_then(|n| self.game.mv(n)), &analysis)
        };
        self.note(Topic::InText, read.in_text.clone());
        self.note(Topic::Renumbered, read.renumbered.clone());
        let lost = check::lost(&analysis, &read);
        self.note(Topic::Lost, lost);
        self.graft_analysis(read, next);
    }

    fn write(&mut self, node: NodeId, text: &str) {
        let comment = self.game.after_mut(node);
        *comment = add(comment, text);
    }

    /// Ties the variations to the game, and the texts about the game itself to the last move, in the order of the book.
    fn graft_analysis(&mut self, read: Analysis, next: Option<NodeId>) {
        let Analysis { game: source, spine, mut loose, starts, .. } = read;
        let mut real = vec![Game::ROOT];
        real.extend(self.game.path(self.at));
        real.extend(next);
        // where the first alternative to the last move starts
        let mut alternative = usize::MAX;
        for (k, (&copy, &node)) in spine.iter().zip(&real).enumerate() {
            for &branch in source.children(copy).iter().filter(|b| spine.get(k + 1) != Some(b)) {
                let start = starts.get(&branch).copied().unwrap_or(0);
                // a move far behind, or in a branch the book has already opened: as a variation, it would be far from
                // the text that cites it
                let passed = self.game.children(node).iter().any(|c| {
                    self.game.mv(*c) == source.mv(branch) && self.lines.contains(c) && !self.to_come.contains(c)
                });
                if self.game.turn(self.at) > self.game.turn(node) + FAR || passed {
                    loose.push((start, as_text(&source, branch, self.dots, true)));
                    continue;
                }
                if Some(node) == self.game.parent(self.at) {
                    alternative = alternative.min(start);
                }
                self.graft(node, &source, branch);
            }
        }
        loose.sort_by_key(|l| l.0);
        // what the book writes after an alternative goes after it: "(As opposed to 3...e6) 4 dxc6 is ..."
        let next = next.filter(|n| self.game.children(self.at).first() == Some(n));
        for (start, text) in loose {
            if let Some(next) = next.filter(|_| start > alternative) {
                let comment = self.game.before_mut(next);
                *comment = tidy(&add(comment, &text));
            } else {
                let comment = self.game.after_mut(self.at);
                *comment = tidy(&add(comment, &text));
            }
        }
    }

    /// Copies a variation. A move that is already there is not repeated, and a new one goes before the branches of the
    /// book that the text has not reached yet.
    fn graft(&mut self, parent: NodeId, source: &Game, branch: NodeId) {
        let known = self.game.children(parent).len();
        let mv = source.mv(branch).expect("a branch has a move");
        let node = self.game.play_move(parent, mv).expect("a move of the analysis is legal");
        if self.game.children(parent).len() > known {
            let siblings = self.game.children(parent);
            if let Some(i) = (1..known).find(|&i| self.to_come.contains(&siblings[i])) {
                self.game.reorder(node, i);
            }
        }
        let before = add(self.game.before(node), source.before(branch));
        *self.game.before_mut(node) = before;
        self.write(node, source.after(branch));
        if self.game.nags(node).is_empty() {
            self.game.nags_mut(node).extend(source.nags(branch));
        }
        for &child in source.children(branch) {
            self.graft(node, source, child);
        }
    }

    /// How many moves of a passage stay in the text when it starts after a node.
    fn left_after(&self, node: NodeId, passage: &Passage) -> usize {
        analyze(&self.game, &self.game.moves_to(node), None, std::slice::from_ref(passage)).missing
    }

    /// "b)" goes back to the move that "a)" came from; "c1)" comes from the variation that "c)" has just opened.
    fn letter(&mut self, i: usize) {
        let text = self.blocks[i].text.clone();
        let Some((letter, start)) = letter(&text) else { return };
        let level = &letter[..letter.len() - 1];
        let diagram = self.last_diagram();
        let text_before = self.group.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" ");
        self.close(None);
        let passage = Passage { mentions: Vec::new(), ..self.passages[i].clone() };
        let line = origins::first_moves(&text[start..]);
        let first = &line[..line.len().min(1)];
        let sister = self.sisters.get(level).copied();
        let mut place = None;
        if let [first, ..] = first {
            let first = std::slice::from_ref(first);
            let tree = Origin { game: &self.game, to_come: &self.to_come };
            let printed = diagram.as_deref().and_then(|d| tree.at_diagram(d, first));
            let target = first[0].turn() - 1;
            let recent = if target > self.game.turn(self.at) || (!level.is_empty() && sister.is_none()) {
                let find = |line: &[Found]| {
                    let from = |node| tree.after_base(node, line, diagram.as_deref());
                    from(self.at).or_else(|| from(self.base))
                };
                find(&line).or_else(|| find(first))
            } else {
                None
            };
            let preferred = [
                sister,
                printed,
                recent.filter(|_| !level.is_empty()),
                origins::ancestor(&self.game, self.at, &line),
                origins::ancestor(&self.game, self.at, first),
                origins::ancestor(&self.game, self.anchor, first),
                Some(self.base),
                recent,
            ];
            place = tree.of_letter(&preferred, self.base, first, |n| self.left_after(n, &passage));
        }
        let mut place = place.or(sister).unwrap_or(self.at);
        if let [first, ..] = &line[..] {
            if self.left_after(place, &passage) > 0
                && let Some((node, mention)) =
                    origins::from_mention(&mut self.game, &text_before, first, &self.to_come, &passage)
            {
                place = node;
                self.mentioned.push((node, mention));
            }
            self.last_letter = Some((place, first.clone()));
        }
        self.sisters.insert(level.to_owned(), place);
        // an alternative to a move just played stays in the comment of that move
        let is_before = place != self.anchor && (place == Game::ROOT || self.game.path(self.anchor).contains(&place));
        self.at = if is_before { self.anchor } else { place };
    }

    /// A subline that comes from a variation of the text finds its place only now, with the variation already there.
    fn late_subline(&mut self, i: usize) -> Option<Place> {
        let diagram = self.last_diagram();
        self.close(None);
        let line = origins::moves_of(&self.blocks[i]);
        let sister = letter(&self.blocks[i].text).and_then(|(l, _)| self.sisters.get(&l[..l.len() - 1]).copied());
        let after = self.blocks[i + 1..]
            .iter()
            .enumerate()
            .take(3)
            .take_while(|(k, b)| !b.is_subline && !self.places.contains_key(&(i + 1 + k)))
            .find_map(|(_, b)| b.placement());
        let tree = Origin { game: &self.game, to_come: &self.to_come };
        let find = |line: &[Found]| {
            if line.is_empty() {
                return None;
            }
            after
                .and_then(|d| tree.leads_to(d, line))
                .or_else(|| sister.and_then(|s| origins::ancestor(&self.game, s, line)))
                .or_else(|| {
                    origins::ancestor(&self.game, self.at, line).map(|n| origins::not_refuted(&self.game, n, line))
                })
                .or_else(|| self.last_letter.as_ref().and_then(|(place, first)| tree.after_letter(*place, first, line)))
                .or_else(|| tree.after_base(self.base, line, diagram.as_deref()))
        };
        let parent = find(&line).or_else(|| find(&origins::other_side(&line)))?;
        let place = origins::hang_one(&mut self.game, parent, &self.blocks[i])?;
        self.places.insert(i, place);
        // the ones that go on with it come now, before the alternatives of the text
        let mut end = place.last;
        for k in i + 1..self.blocks.len() {
            let is_subline = self.blocks[k].is_subline;
            if self.places.contains_key(&k) && !is_subline {
                break;
            }
            if !is_subline || self.places.contains_key(&k) {
                continue;
            }
            let line = origins::moves_of(&self.blocks[k]);
            if !origins::follows(&self.game, end, &line) {
                break;
            }
            let Some(next) = origins::hang_one(&mut self.game, end, &self.blocks[k]) else { break };
            self.places.insert(k, next);
            end = next.last;
        }
        Some(place)
    }
}

/// Whether some move of the passage can be played: it has a number and is not a mention.
fn has_moves(passage: &Passage) -> bool {
    let is_free = |m: &crate::convert::notation::Written| {
        !passage.mentions.iter().any(|r| r.start < m.range.end && m.range.start < r.end)
    };
    written(&passage.text).iter().any(|m| m.number.is_some() && is_free(m))
}

/// Writes a variation as text, the way the book does: "3 Nf3 Bg4 is somewhat inferior (or 3...c6)".
fn as_text(game: &Game, node: NodeId, dots: bool, starts: bool) -> String {
    let (number, black) = game.move_number(node).unwrap_or_default();
    let mut words = vec![game.before(node).to_owned()];
    let number = match black {
        false if dots => format!("{number}."),
        false => format!("{number} "),
        true if starts || !game.before(node).is_empty() => format!("{number}..."),
        true => String::new(),
    };
    let signs: String = game.nags(node).iter().filter_map(|&n| crate::pgn::sign_of(n)).collect();
    words.push(format!("{number}{}{signs}", game.san(node)));
    words.push(game.after(node).to_owned());
    if let Some((&main, others)) = game.children(node).split_first() {
        words.extend(others.iter().map(|&n| format!("({})", as_text(game, n, dots, true))));
        let interrupted = !game.after(node).is_empty() || !others.is_empty();
        words.push(as_text(game, main, dots, interrupted));
    }
    words.iter().fold(String::new(), |text, word| add(&text, word))
}

/// Whether a book writes "12. Nf3", and not "12 Nf3".
pub fn writes_dots(blocks: &[Block]) -> bool {
    let without = |b: &&Block| {
        written(&b.text)
            .iter()
            .any(|m| m.number.is_some_and(|(_, black)| !black) && !b.text[m.range.clone()].contains('.'))
    };
    blocks.iter().filter(without).take(20).count() < 20
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{convert::blocks::testing::paragraph, convert::prose::PARAGRAPH, pgn};

    fn movetext(marked: &[&str]) -> String {
        let blocks: Vec<Block> = marked.iter().map(|m| paragraph(m)).collect();
        let game = assemble(blocks, None, false).unwrap().game;
        pgn::write(&game).trim().trim_end_matches(" *").replace(PARAGRAPH, "¶")
    }

    #[test]
    fn comments_stay_with_the_last_move() {
        let text =
            movetext(&["**1 e4 e5**", "The open games.", "After 2 f4 exf4 Black is fine.", "**2 ♘f3** is usual."]);
        assert_eq!(text, "1. e4 e5 {¶The open games.} 2. Nf3 {is usual.} ({¶After} 2. f4 exf4 {Black is fine.})");
    }

    #[test]
    fn an_alternative_is_a_variation_and_a_far_move_is_text() {
        let text =
            movetext(&["**1 e4 e5 2 ♘f3 ♘c6 3 ♗b5**", "Or 3 ♗c4 ♗c5.", "The line 1...c5 2 ♘f3 is something else."]);
        assert_eq!(text, "1. e4 e5 2. Nf3 Nc6 3. Bb5 {¶The line 1...c5 2 Nf3 is something else.} ({¶Or} 3. Bc4 Bc5)");
    }
}
