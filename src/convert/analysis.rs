//! Reads the paragraphs of analysis, following the numbers of the moves and the parentheses.
//!
//! Nothing disappears: a move that does not fit in any position stays in the text.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use gigachess::Move;

use super::{
    notation::{Found, letter, piece_letter, starts_with_move, written},
    prose::{Passage, add, tidy, trimmed},
    skeleton::{play_line, playable},
};
use crate::tree::{Game, NodeId};

#[derive(Clone, Debug)]
enum Piece {
    Text(Range<usize>),
    Open(usize),
    Close(usize),
    /// Moves one after the other.
    Line(Vec<Found>),
}

/// Cuts a passage into text, parentheses and lines of moves. A move without a number counts only right after another.
fn pieces(passage: &Passage) -> Vec<Piece> {
    let text = &passage.text;
    let mut cutter = Cutter { text, out: Vec::new(), at: 0, turn: 0, after_move: false, stack: Vec::new() };
    for found in written(text) {
        let Range { start, end } = found.range;
        let mentioned = passage.mentions.iter().any(|m| m.start < end && start < m.end);
        // "Philidor-e4" and "e2-e4" are not moves
        let glued = text[..start].ends_with(['.', '-', '–', '/', '_'])
            || text[end..].strip_prefix('-').is_some_and(|t| t.starts_with(|c| matches!(c, 'a'..='h' | '0'..='9')));
        if mentioned || glued {
            continue;
        }
        cutter.text_until(start);
        let turn = match found.number {
            Some((number, black)) => u32::from(number) * 2 + u32::from(black),
            None if cutter.after_move => cutter.turn + 1,
            None => continue,
        };
        cutter.line(Found::new(turn, found));
    }
    cutter.text_until(text.len());
    cutter.out
}

struct Cutter<'a> {
    text: &'a str,
    out: Vec<Piece>,
    at: usize,
    turn: u32,
    /// Whether the last thing that is not a space was a move.
    after_move: bool,
    stack: Vec<(u32, bool)>,
}

impl Cutter<'_> {
    fn text_until(&mut self, end: usize) {
        let mut start = self.at;
        let (text, from) = (self.text, self.at);
        for (i, c) in text[from..end].char_indices().map(|(i, c)| (from + i, c)) {
            if !"()[]".contains(c) {
                continue;
            }
            self.plain(start..i);
            start = i + 1;
            if "([".contains(c) {
                self.out.push(Piece::Open(i));
                self.stack.push((self.turn, self.after_move));
                self.after_move = false;
            } else {
                self.out.push(Piece::Close(i));
                (self.turn, self.after_move) = self.stack.pop().unwrap_or((self.turn, false));
            }
        }
        self.plain(start..end);
        self.at = end;
    }

    fn plain(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        if !self.text[range.clone()].trim().is_empty() {
            self.after_move = false;
        }
        self.out.push(Piece::Text(range));
    }

    fn line(&mut self, found: Found) {
        self.turn = found.turn();
        self.after_move = true;
        self.at = found.range.end;
        if let [.., Piece::Line(line), Piece::Text(space)] = &mut self.out[..]
            && self.text[space.clone()].trim().is_empty()
            && line[line.len() - 1].turn() + 1 == found.turn()
        {
            line.push(found);
            self.out.pop();
            return;
        }
        self.out.push(Piece::Line(vec![found]));
    }
}

/// What came out of some passages of analysis.
#[derive(Clone, Debug)]
pub struct Analysis {
    /// The moves of the game up to here, with the variations of the passages.
    pub game: Game,
    /// The moves of the game: the root, the ones before the analysis and the next one.
    pub spine: Vec<NodeId>,
    /// Texts about the game itself, with their place in the passages.
    pub loose: Vec<(usize, String)>,
    /// Where each new move is in the passages, with the text before it.
    pub starts: HashMap<NodeId, usize>,
    /// Moves left in the text, and how many they are.
    pub in_text: Vec<(u32, String)>,
    pub missing: usize,
    /// Moves written as captures that capture nothing, or the other way round: a sign of the wrong place.
    odd: usize,
    /// Moves with a wrong number in the book.
    pub renumbered: Vec<(u32, String)>,
}

/// Reads the analysis that follows the moves of `path`. `next` is the next move of the game.
pub(crate) fn analyze(start: &Game, path: &[Move], next: Option<Move>, passages: &[Passage]) -> Analysis {
    read(start, path, next, passages, Mode::Compare)
}

/// Reads text with moves that does not belong to any game: each paragraph goes on from where the one before it ended, or
/// from the diagram between them.
pub(crate) fn analyze_fragment(start: &Game, passages: &[Passage]) -> Analysis {
    read(start, &[], None, passages, Mode::Fragment)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Takes the first place where a line fits.
    Simple,
    /// Compares the places where a paragraph may come from.
    Compare,
    /// The same, in text without a game.
    Fragment,
}

fn read(start: &Game, path: &[Move], next: Option<Move>, passages: &[Passage], mode: Mode) -> Analysis {
    let mut game = start.restarted();
    let mut spine = vec![Game::ROOT];
    for &mv in path.iter().chain(&next) {
        let at = spine[spine.len() - 1];
        spine.push(game.play_move(at, mv).expect("the moves of the game are legal"));
    }
    let at = spine[path.len()];
    let out = Analysis {
        game,
        spine: spine.clone(),
        loose: Vec::new(),
        starts: HashMap::new(),
        in_text: Vec::new(),
        missing: 0,
        odd: 0,
        renumbered: Vec::new(),
    };
    let mut reader = Reader {
        start,
        out,
        at,
        spine: spine.into_iter().collect(),
        added: Vec::new(),
        sisters: HashMap::new(),
        last_end: None,
        shown: None,
        opened: false,
        mode,
    };
    let mut offset = 0;
    for passage in passages {
        if passage.text.is_empty() {
            reader.diagram(passage);
        } else {
            reader.passage(passage, offset);
        }
        offset += passage.text.len() + 1;
    }
    reader.out
}

struct Reader<'a> {
    start: &'a Game,
    out: Analysis,
    /// The last move played in the game.
    at: NodeId,
    spine: HashSet<NodeId>,
    /// The moves added by the analysis, in order.
    added: Vec<NodeId>,
    /// Where "a)" and its sisters come from: "" for "a)", "c" for "c1)".
    sisters: HashMap<String, NodeId>,
    /// Where the passage before this one ended.
    last_end: Option<NodeId>,
    /// The position of a diagram right before this passage.
    shown: Option<NodeId>,
    /// Whether the text is about the last line: a paragraph with nothing but a move ("26 ♔f1"), or one that ends with a
    /// colon after it ("12 0-0 and now:").
    opened: bool,
    mode: Mode,
}

/// The passage being read.
struct Reading<'a> {
    passage: &'a Passage,
    offset: usize,
    pieces: Vec<Piece>,
    cur: NodeId,
    /// Text not yet written anywhere, and its place in the passage.
    pending: String,
    pending_at: usize,
    /// The last move that did not fit: the one after it has nowhere to go either.
    left: Option<u32>,
    /// "13...♘b4 is weaker than 13...♘c7. After 14 f5": the line goes on from the first one, not from the second.
    back: Option<(NodeId, NodeId)>,
    /// Where the last move played ends.
    end: Option<usize>,
    /// Whether some move was played already.
    played: bool,
    /// The letter that opens the passage, without its last character.
    level: Option<String>,
    /// For each open parenthesis: where it opened, and how many moves had been added. `None` when it has no moves.
    open: Vec<(NodeId, Option<usize>)>,
}

impl Reading<'_> {
    fn note(&mut self, text: &str, at: usize) {
        if self.pending.trim().is_empty() {
            self.pending_at = at;
        }
        self.pending += text;
    }

    fn slice(&self, line: &[Found]) -> &str {
        &self.passage.text[line[0].range.start..line[line.len() - 1].range.end]
    }
}

fn shifted(line: &[Found], by: i64) -> Option<Vec<Found>> {
    line.iter().map(|f| Some(f.clone().with_turn(u32::try_from(i64::from(f.turn()) + by).ok()?))).collect()
}

/// Moves in a row that cannot fit a position by chance.
const LONG: usize = 4;

/// "15...♖xc3 15 ♗xc3" is 16 ♗xc3.
fn recaptures(before: &Found, found: &Found) -> bool {
    let square = |f: &Found| f.san.split_once('x').map(|(_, to)| to.to_owned());
    square(before).is_some_and(|s| square(found) == Some(s))
}

fn last_turn(line: &[Found]) -> u32 {
    line[line.len() - 1].turn()
}

impl Reader<'_> {
    /// The text goes on from the position of the diagram.
    fn diagram(&mut self, passage: &Passage) {
        let game = &self.out.game;
        let here = |n: &NodeId| passage.placement.as_ref().is_some_and(|p| *p == game.placement(*n));
        self.shown = game.nodes().filter(here).last();
        if self.mode == Mode::Fragment {
            self.last_end = self.shown.or(self.last_end);
        }
    }

    fn passage(&mut self, passage: &Passage, offset: usize) {
        let mut r = Reading {
            passage,
            offset,
            pieces: pieces(passage),
            cur: self.last_end.filter(|_| self.mode == Mode::Fragment).unwrap_or(self.at),
            pending: String::new(),
            pending_at: 0,
            left: None,
            back: None,
            end: None,
            played: false,
            level: letter(&passage.text).map(|(l, _)| l[..l.len() - 1].to_owned()),
            open: Vec::new(),
        };
        for i in 0..r.pieces.len() {
            match r.pieces[i].clone() {
                Piece::Text(range) => {
                    let text = &passage.text[range.clone()];
                    if ends_sentence(text) {
                        r.left = None;
                    }
                    r.note(text, range.start);
                }
                Piece::Open(at) => {
                    r.left = None;
                    let has_moves = Self::has_moves_inside(&r.pieces[i..]);
                    r.open.push((r.cur, has_moves.then_some(self.added.len())));
                    if has_moves {
                        self.flush(&mut r);
                    } else {
                        r.note(&passage.text[at..=at], at);
                    }
                }
                Piece::Close(at) => {
                    r.left = None;
                    match r.open.pop() {
                        Some((cur, Some(added))) => {
                            if added == self.added.len() {
                                // no variation came out of it: it stays as a parenthesis
                                r.pending = format!("({}) ", trimmed(&r.pending));
                            } else {
                                self.flush(&mut r);
                            }
                            r.cur = cur;
                        }
                        _ => r.note(&passage.text[at..=at], at),
                    }
                }
                Piece::Line(line) => self.line(&mut r, i, line),
            }
        }
        self.flush(&mut r);
        self.shown = None;
        if r.played {
            self.last_end = Some(r.cur);
            let alone = r.level.is_none()
                && r.pieces.iter().all(|p| match p {
                    Piece::Line(_) => true,
                    Piece::Text(range) => !passage.text[range.clone()].contains(char::is_alphanumeric),
                    _ => false,
                });
            // not "... 9 ♗g5. After the quiet 6 ♗d3 White can also try:", which is about another move
            let tail = r.end.map_or("", |end| &passage.text[end..]).trim_end();
            let cites = written(tail).iter().any(|m| m.number.is_some());
            self.opened = alone || (tail.ends_with(':') && !cites);
        }
    }

    fn has_moves_inside(pieces: &[Piece]) -> bool {
        let mut depth = 0;
        for piece in pieces {
            match piece {
                Piece::Open(_) => depth += 1,
                Piece::Close(_) => depth -= 1,
                Piece::Line(_) => return true,
                Piece::Text(_) => {}
            }
            if depth == 0 {
                break;
            }
        }
        false
    }

    fn flush(&mut self, r: &mut Reading<'_>) {
        let text = std::mem::take(&mut r.pending);
        if text.trim().is_empty() {
            return;
        }
        if self.spine.contains(&r.cur) {
            self.out.loose.push((r.offset + r.pending_at, tidy(trimmed(&text))));
            return;
        }
        let comment = self.out.game.after_mut(r.cur);
        // the sign that tied the move to the sentence makes no sense at the start of a comment
        let text = if comment.is_empty() { without_opening_signs(&text) } else { &text };
        if text.contains(char::is_alphanumeric) {
            *comment = tidy(&add(comment, text));
        }
    }

    fn turn(&self, node: NodeId) -> u32 {
        self.out.game.turn(node)
    }

    fn playable(&self, node: NodeId, line: &[Found]) -> usize {
        playable(self.out.game.board(node), line)
    }

    /// The ancestors of a move, itself included, after which the line has the right number.
    fn ancestors(&self, node: NodeId, line: &[Found]) -> Option<NodeId> {
        std::iter::successors(Some(node), |&n| self.out.game.parent(n)).find(|&n| self.turn(n) + 1 == line[0].turn())
    }

    /// The first move of the next line, unless a parenthesis closes before it.
    fn next_turn(r: &Reading<'_>, i: usize) -> Option<(usize, u32)> {
        let k = (i + 1..r.pieces.len()).find(|&k| matches!(r.pieces[k], Piece::Line(_) | Piece::Close(_)))?;
        if let Piece::Line(line) = &r.pieces[k] { Some((k, line[0].turn())) } else { None }
    }

    /// The line with the number it should have, when the printed one fits nowhere.
    fn corrected(&self, r: &Reading<'_>, i: usize, line: &[Found]) -> Option<Vec<Found>> {
        // "15 a4 gxh5 15 ♗xh5 ♘d5 17 exd5": right after another line, with the number going back, it goes on with it
        if let Some([Piece::Line(before), Piece::Text(space)]) = i.checked_sub(2).map(|k| &r.pieces[k..i])
            && r.passage.text[space.clone()].trim().is_empty()
            && line[0].turn() != last_turn(before) + 1
            // the number before may be the wrong one: "18 ♕e1 19...h6 19 ♗h4"
            && self.turn(r.cur) == last_turn(before)
        {
            let by = i64::from(last_turn(before)) + 1 - i64::from(line[0].turn());
            let next = Self::next_turn(r, i).map(|(_, turn)| turn);
            // "16 ♘xd4 ♘bd5 18 ♕g3 ♘f4 19 ♗f3 ♖c8": many moves in a row that fit are proof enough
            let skips = by < 0;
            let is_long = line.len() >= LONG;
            if let Some(line) = shifted(line, by)
                && (!skips || is_long)
                && (is_long || next == Some(last_turn(&line) + 1) || recaptures(&before[before.len() - 1], &line[0]))
                && self.playable(r.cur, &line) == line.len()
            {
                return Some(line);
            }
        }
        let fits = |node: NodeId| self.ancestors(node, line).is_some_and(|n| self.playable(n, line) > 0);
        if fits(r.cur) || self.last_end.is_some_and(fits) || self.added.iter().any(|&n| fits(n)) {
            return None;
        }
        // "19...bxa3 ♕xe5 20 ♖e1" is 19 bxa3. The next move must come right after, a few words later at most
        let (k, next) = Self::next_turn(r, i)?;
        let between: String = r.pieces[i + 1..k]
            .iter()
            .map(|p| match p {
                Piece::Text(range) => &r.passage.text[range.clone()],
                _ => "(",
            })
            .collect();
        if between.contains(['.', ';', ':', '!', '?']) || between.split_whitespace().count() > 4 {
            return None;
        }
        [1, -1, 2, -2].into_iter().filter_map(|by| shifted(line, by)).find(|line| {
            next == last_turn(line) + 1
                && self.ancestors(r.cur, line).is_some_and(|n| self.playable(n, line) == line.len())
        })
    }

    /// The moves after which a line may come, the best guesses first.
    fn candidates(&self, r: &Reading<'_>, line: &[Found]) -> Vec<NodeId> {
        let mut out = Vec::new();
        if let Some((first, _)) = r.back.filter(|b| b.1 == r.cur && self.turn(b.0) + 1 == line[0].turn()) {
            out.push(first);
        }
        let right = |n: &NodeId| self.turn(*n) + 1 == line[0].turn();
        if let (false, Some(level)) = (r.played, &r.level) {
            let sister = self.sisters.get(level).copied();
            out.extend(sister.filter(right));
            // "c1)" comes from the variation that "c)" has just opened
            if sister.is_none() && !level.is_empty() {
                out.extend(self.last_end.and_then(|n| self.ancestors(n, line)).filter(|n| !self.spine.contains(n)));
            }
        }
        let new_level = r.level.as_ref().is_some_and(|l| !self.sisters.contains_key(l));
        if self.opened && !r.played && (r.level.is_none() || new_level) {
            out.extend(self.last_end.filter(|n| !self.spine.contains(n)).and_then(|n| self.ancestors(n, line)));
        }
        out.extend(self.ancestors(r.cur, line));
        if !r.played {
            out.extend(self.last_end.and_then(|n| self.ancestors(n, line)));
        }
        out.extend(self.added.iter().rev().copied().filter(right));
        out.extend(self.ancestors(self.at, line));
        // "♔f2" / diagram / "After 11...♘c5 12 ♘d2": the diagram tells
        if let Some(shown) = self.shown.filter(|_| !r.played).and_then(|n| self.ancestors(n, line)) {
            out.insert(0, shown);
            return out;
        }
        // at the start of a paragraph both the last line and the game may do: the one that takes more of its moves
        if self.mode != Mode::Simple && !r.played && r.level.is_none() && self.last_end.is_some() && out.len() > 1 {
            let passage = std::slice::from_ref(r.passage);
            out.sort_by_cached_key(|&n| {
                if self.playable(n, line) == 0 {
                    return (usize::MAX, 0);
                }
                let read = read(self.start, &self.out.game.moves_to(n), None, passage, Mode::Simple);
                (read.missing, read.odd)
            });
        }
        out
    }

    fn line(&mut self, r: &mut Reading<'_>, i: usize, mut line: Vec<Found>) {
        if let Some(corrected) = self.corrected(r, i, &line) {
            self.out.renumbered.push((r.passage.page, r.slice(&line).to_owned()));
            line = corrected;
        }
        let mut best: Option<(NodeId, usize)> = None;
        for node in self.candidates(r, &line) {
            let count = self.playable(node, &line);
            if count > best.map_or(0, |b| b.1) {
                best = Some((node, count));
            }
            if count == line.len() {
                break;
            }
        }
        // a mention of a move that is already in the game, with nothing after it, stays in the text
        let in_game = |node: NodeId| {
            let mv = self.out.game.legal(node, &line[0].san);
            line.len() == 1
                && self.out.game.children(node).iter().any(|c| self.spine.contains(c) && self.out.game.mv(*c) == mv)
        };
        let known = best.is_some_and(|(node, _)| in_game(node));
        let follows_left = r.left.take().is_some_and(|turn| turn + 1 == line[0].turn());
        let Some((parent, count)) = best.filter(|_| !known && !follows_left) else {
            if !known {
                self.leave(r, &line);
            }
            let text = r.slice(&line).to_owned();
            r.note(&text, line[0].range.start);
            return;
        };
        let branches = parent != r.cur || self.spine.contains(&r.cur) || !self.out.game.children(parent).is_empty();
        let mut before = String::new();
        let mut before_at = r.pending_at;
        if branches {
            let cut = last_sentence(&r.pending);
            before_at += cut;
            before = without_linking_sign(trimmed(&r.pending[cut..])).to_owned();
            r.pending.truncate(cut);
        }
        self.flush(r);
        if let (false, Some(level)) = (r.played, &r.level) {
            self.sisters.insert(level.clone(), parent);
        }
        r.played = true;
        r.end = Some(line[line.len() - 1].range.end);
        let before_it = std::iter::successors(Some(r.cur), |&n| self.out.game.parent(n))
            .find(|&n| self.turn(n) == line[0].turn())
            .filter(|_| line.len() == 1 && compares(&before) && !goes_on_there(r, i));
        r.cur = parent;
        let known = self.out.game.nodes().count();
        let nodes = play_line(&mut self.out.game, parent, &line);
        for (k, (node, found)) in nodes.into_iter().zip(&line).enumerate() {
            let is_new = node.index() >= known;
            self.out.odd += usize::from(found.san.contains('x') != self.out.game.san(node).contains('x'));
            if is_new {
                self.added.push(node);
            }
            // a variation told again, with a text before it, is where the text is
            if is_new || (k == 0 && !before.trim().is_empty() && !self.spine.contains(&node)) {
                let at = if k == 0 && !before.is_empty() { before_at } else { found.range.start };
                self.out.starts.insert(node, r.offset + at);
            }
            if k == 0 && !before.trim().is_empty() {
                if self.spine.contains(&node) {
                    self.out.loose.push((r.offset + before_at, tidy(&before)));
                } else {
                    let game = &mut self.out.game;
                    let comment = if is_new { game.before_mut(node) } else { game.after_mut(node) };
                    *comment = tidy(&add(comment, &before));
                }
            }
            r.cur = node;
        }
        if count < line.len() {
            let rest = &line[count..];
            self.leave(r, rest);
            let text = format!(" {}", r.slice(rest));
            r.note(&text, rest[0].range.start);
        } else if let Some(before_it) = before_it {
            r.back = Some((before_it, r.cur));
        }
    }

    fn leave(&mut self, r: &mut Reading<'_>, line: &[Found]) {
        r.left = Some(last_turn(line));
        self.out.missing += line.len();
        self.out.in_text.push((r.passage.page, r.slice(line).to_owned()));
    }
}

/// "is weaker than": the move that follows is only compared with the one played.
fn compares(text: &str) -> bool {
    let text = text.trim_end().to_lowercase();
    let ends = [
        "than",
        "instead of",
        "opposed to",
        "inferior to",
        "superior to",
        "preferable to",
        "just as after",
        "just as in",
    ];
    ends.iter().any(|w| text.strip_suffix(w).is_some_and(|t| !t.ends_with(char::is_alphanumeric)))
}

/// "stronger than 7...♕h5, when 8 ♗d3": the text goes on from the move it compares with.
fn goes_on_there(r: &Reading<'_>, i: usize) -> bool {
    let Some(Piece::Text(range)) = r.pieces.get(i + 1) else { return false };
    let words = r.passage.text[range.clone()].split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty());
    words.take(3).any(|w| ["when", "then", "which"].contains(&w))
}

/// Whether another sentence begins in the text. The point of "White-A. Black" ends none.
fn ends_sentence(text: &str) -> bool {
    text.match_indices(". ").any(|(i, _)| {
        text[..i].ends_with(|c: char| c.is_lowercase() || c.is_ascii_digit())
            && text[i + 2..].trim_start().starts_with(char::is_uppercase)
    })
}

/// ", with a small edge" without its comma.
fn without_opening_signs(text: &str) -> &str {
    let signs = text.len() - text.trim_start_matches(|c: char| c.is_whitespace() || ",;:.".contains(c)).len();
    let cut = text
        .char_indices()
        .map(|(i, c)| i + c.len_utf8())
        .take_while(|&i| i <= signs)
        .filter(|&i| text[i..].chars().next().is_none_or(char::is_whitespace))
        .last();
    &text[cut.unwrap_or(0)..]
}

/// The same, for the text before a move.
fn without_linking_sign(text: &str) -> &str {
    let after = text.strip_prefix([',', ';', ':', '.']).unwrap_or(text);
    if after.len() < text.len() && after.starts_with(char::is_whitespace) { after.trim_start() } else { text }
}

/// Where the last sentence begins: "with an edge. Instead," goes half to each side.
fn last_sentence(text: &str) -> usize {
    let mut last = 0;
    for (i, c) in text.char_indices().filter(|(_, c)| ".:!?;".contains(*c)) {
        let after = &text[i + 1..];
        let quoted = after.strip_prefix(['"', '\'', '”', '’', ')']).filter(|_| c != ';').unwrap_or(after);
        let start = quoted.trim_start();
        // "12. ♘f3" is a number and its move
        let is_number = c == '.' && text[..i].ends_with(|c: char| c.is_ascii_digit()) && starts_with_move(start, false);
        let opens = c == ';'
            || start.starts_with(|c: char| c.is_uppercase() || piece_letter(c).is_some() || "\"'“‘(".contains(c));
        if start.len() < quoted.len() && opens && !is_number {
            last = text.len() - start.len();
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{convert::prose::PARAGRAPH, pgn};

    /// Analysis after some moves of the game.
    fn after(line: &str, texts: &[&str]) -> Analysis {
        let mut game = Game::new();
        let at = line.split(' ').fold(Game::ROOT, |at, m| game.play(at, m).unwrap());
        let passages: Vec<Passage> =
            texts.iter().map(|t| Passage { page: 1, text: format!("{PARAGRAPH}{t}"), ..Passage::default() }).collect();
        analyze(&game, &game.moves_to(at), None, &passages)
    }

    fn movetext(analysis: &Analysis) -> String {
        pgn::write(&analysis.game).trim().trim_end_matches(" *").replace(PARAGRAPH, "")
    }

    fn texts(found: &[(u32, String)]) -> Vec<&str> {
        found.iter().map(|f| f.1.as_str()).collect()
    }

    #[test]
    fn parentheses_inside_parentheses() {
        let text = "2 ♘f3 ♘c6 (2...d6 3 d4 [3 ♗c4 is calmer] 3...exd4 gives White space) 3 ♗b5 a6! with a normal game.";
        let a = after("e4 e5", &[text]);
        assert_eq!(a.missing, 0);
        assert_eq!(
            movetext(&a),
            "1. e4 e5 2. Nf3 Nc6 (2... d6 3. d4 (3. Bc4 {is calmer}) 3... exd4 {gives White space}) 3. Bb5 a6 $1 \
             {with a normal game.}"
        );
    }

    #[test]
    fn an_impossible_move_stays_in_the_text() {
        let a = after("e4 e5", &["2 ♘f3 ♘c6 3 ♖h8 wins."]);
        assert_eq!((a.missing, texts(&a.in_text)), (1, vec!["3 ♖h8"]));
        assert!(movetext(&a).ends_with("Nc6 {3 ♖h8 wins.}"));
    }

    #[test]
    fn what_follows_a_lost_move_is_lost_with_it() {
        let a = after("e4 e5", &["2 ♘f3 ♖h6 and then 3 ♗c4 or (better than 3 ♖h8) 3 ♘c3."]);
        assert_eq!(texts(&a.in_text), ["♖h6", "3 ♗c4", "3 ♖h8", "3 ♘c3"]);
        let a = after("e4 e5", &["2 ♘f3 ♘c6 (better than 2...♖h6) 3 ♗c4."]);
        assert!(movetext(&a).ends_with("3. Bc4"), "{}", movetext(&a));
    }

    #[test]
    fn a_compared_move_is_not_the_line() {
        let a = after("e4 e5 Nf3", &["2...♘c6 is safer than 2...♘f6. After 3 ♗c4 White is fine."]);
        assert!(movetext(&a).contains("2. Nf3 Nc6 ({is safer than} 2... Nf6) {After} 3. Bc4"), "{}", movetext(&a));
        let a = after("e4 e5 Nf3", &["2...♘c6 is safer than 2...♘f6, when 3 ♘xe5 wins a pawn."]);
        assert!(movetext(&a).contains("2... Nf6 {when} 3. Nxe5"), "{}", movetext(&a));
    }

    #[test]
    fn a_paragraph_with_nothing_but_a_move_opens_a_line() {
        let a = after("e4 e5 Nf3 Nc6 Bb5", &["3 ♗c4", "This is the alternative.", "3...♗c5 4 c3 and so on."]);
        assert!(movetext(&a).contains("(3. Bc4 Bc5 4. c3 {and so on.})"), "{}", movetext(&a));
        assert_eq!(a.loose[0].1.trim_start_matches(PARAGRAPH), "This is the alternative.");
        let a = after(
            "e4 e5 Nf3 Nc6 Bb5",
            &["White can begin with 3 ♗c4 and now:", "a) 3...♗c5 4 c3.", "b) 3...♘f6 4 d3."],
        );
        assert!(movetext(&a).contains("3. Bc4 {and now:} {a)} 3... Bc5 ({b)} 3... Nf6"), "{}", movetext(&a));
    }

    #[test]
    fn a_diagram_tells_the_place() {
        let mut a = after("e4 e5 Nf3", &["2...♘f6 3 ♘c3 (3 d3 d6) is solid.", "4 ♗e2 is next."]);
        assert!(movetext(&a).contains("3. Nc3 {is solid.}"), "{}", movetext(&a));
        let d6 = a.game.nodes().find(|&n| a.game.san(n) == "d6").unwrap();
        let text = |t: &str| Passage { page: 1, text: format!("{PARAGRAPH}{t}"), ..Passage::default() };
        let shown = Passage { placement: Some(a.game.placement(d6)), ..Passage::default() };
        let passages = [text("2...♘f6 3 ♘c3 (3 d3 d6) 3...d6 is solid."), shown, text("4 ♗e2 is next.")];
        a = analyze(&a.game, &a.game.moves_to(a.spine[3]), None, &passages);
        assert!(
            movetext(&a).contains("3. d3 d6 {[#]}") || movetext(&a).contains("3. d3 d6 4. Be2"),
            "{}",
            movetext(&a)
        );
    }

    #[test]
    fn captures_tell_the_place() {
        let texts = ["After 2 d4 ♘c6 Black is fine.", "3 dxe5 ♘xe5 is equal."];
        let a = after("e4 e5 Nf3 Nc6", &texts);
        assert!(movetext(&a).contains("2. d4 Nc6 {Black is fine.} 3. dxe5"), "{}", movetext(&a));
    }

    #[test]
    fn a_parenthesis_without_variation_stays() {
        let a = after("e4 e5", &["2 ♘f3 ♘c6 (instead of 3 ♖h8) is usual (and good)."]);
        assert!(movetext(&a).ends_with("Nc6 {(instead of 3 ♖h8) is usual (and good).}"), "{}", movetext(&a));
    }

    #[test]
    fn letters_go_back_to_their_sisters() {
        let letters =
            ["a) 2...♘f6 3 ♘xe5 d6.", "b) 2...d6 3 d4 and now:", "b1) 3...exd4 4 ♘xd4.", "b2) 3...♘d7 4 ♗c4."];
        let a = after("e4 e5 Nf3", &letters);
        assert_eq!(a.missing, 0);
        let text = movetext(&a);
        assert!(text.contains("2... d6 3. d4 {and now:} {b1)} 3... exd4 ({b2)} 3... Nd7 4. Bc4) 4. Nxd4"), "{text}");
    }

    #[test]
    fn wrong_numbers_are_corrected_when_the_next_move_agrees() {
        for (line, text, wrong) in [
            ("e4 e5", "After 2 ♘f3 and 2 ♘c6 3 ♗b5 White is better.", "2 ♘c6"),
            ("e4 e5 Nf3 Nf6 Nxe5", "[2...♘xe4 fails because of 4 ♕e2]", "2...♘xe4"),
            (
                "e4 e5",
                "After 2 ♘f3 ♘c6 3 ♗b5 a6 4 ♗xc6 dxc6 5 ♘xe5 ♘f6 6 ♘xc6 bxc6. Not 2 d4 exd4 2 ♕xd4 at all.",
                "2 ♕xd4",
            ),
            ("e4 e5", "After 2 ♘f3 was refuted: 3...♘c6 3 ♗c4 ♗c5 4 c3 ♘f6 White is fine.", "3...♘c6"),
            ("e4 e5", "After 2 ♘f3 ♘c6 2 ♗c4 ♗c5 4 c3 ♘f6 5 d3 d6 White is fine.", "2 ♗c4 ♗c5"),
            ("e4 e5", "After 2 ♘f3 ♘c6 4 ♗c4 ♗c5 5 c3 ♘f6 White is fine.", "4 ♗c4 ♗c5 5 c3 ♘f6"),
            ("e4 e5", "After 2 ♘f3 ♘c6 2 ♗c4 ♗c5 4 c3 White is fine.", "2 ♗c4 ♗c5"),
        ] {
            let a = after(line, &[text]);
            assert_eq!((a.missing, texts(&a.renumbered)), (0, vec![wrong]), "{text}");
        }
        let threat = "Black hopes that the threat of 3...♘f6 or a quiet move will help. Then 3 ♘c3 follows.";
        assert!(after("e4 e5 Nf3", &[threat]).renumbered.is_empty());
    }

    #[test]
    fn evaluations_become_symbols() {
        let a = after("e4 e5", &["2 ♘f3 ♘c6 3 ♗b5± or 3 ♗c4 ♗c5 =, but not 3 a3?!⩱"]);
        assert_eq!(movetext(&a), "1. e4 e5 2. Nf3 Nc6 3. Bb5 $16 ({or} 3. Bc4 Bc5 $10) ({but not} 3. a3 $6 $15)");
    }

    #[test]
    fn sentences_go_to_the_right_side_of_a_move() {
        assert_eq!(last_sentence("with an edge. Instead, "), 14);
        assert_eq!(last_sentence("as in 12. ♘f3 "), 0);
        assert_eq!(without_opening_signs(", with ...d5"), " with ...d5");
        assert_eq!(without_opening_signs(" ...d5"), " ...d5");
    }
}
