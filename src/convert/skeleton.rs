//! The moves that were played, put together from the moves the book sets apart and nothing else.
//!
//! Each block starts at the right ancestor of the last move: "A2: 7...♗xe6" goes back to White's move 7. A move that OCR
//! lost is deduced from the rules, when only one fits.

use std::collections::{BTreeMap, HashSet};

use gigachess::{Board, Move, san};

use super::{
    blocks::{Block, Kind},
    highlight::{main_text, plays_move},
    notation::{Found, bare, moves, only_moves, with_letters},
};
use crate::{
    pgn::{evaluation_nag, nag_of},
    tree::{Game, NodeId, possible_moves, read_move},
};

/// The first and the last move of a block in the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub first: NodeId,
    pub last: NodeId,
}

#[derive(Clone, Debug)]
pub struct Skeleton {
    pub game: Game,
    /// Where each block of played moves went, by its index.
    pub places: BTreeMap<usize, Place>,
    /// Blocks that did not fit whole: page and text, with the first move left out.
    pub unplaced: Vec<(u32, String)>,
    /// Moves missing in the text: page and text, with the move deduced.
    pub deduced: Vec<(u32, String)>,
    /// Moves with a wrong number in the book.
    pub renumbered: Vec<(u32, String)>,
}

fn placement(board: &Board) -> String {
    board.to_fen().split(' ').next().unwrap_or_default().to_owned()
}

fn after(board: &Board, mv: Move) -> Option<Board> {
    let mut next = *board;
    next.play(mv).ok().map(|_| next)
}

/// The moves of a line that can be played one after the other. A jump in the numbers ends the line.
///
/// When two pieces can make the same move and the book does not say which ("♘d7"), the next moves tell: how many of them
/// are possible, and how they are written ("♖cd8" when another rook could go there too). If they do not, it is the knight
/// that has not moved yet. Otherwise the line ends there: nothing is made up.
fn read_line(board: &Board, line: &[Found]) -> Vec<Move> {
    let mut board = *board;
    let mut out = Vec::new();
    for (i, found) in line.iter().enumerate() {
        if i > 0 && found.turn() != line[i - 1].turn() + 1 {
            break;
        }
        let possible = possible_moves(&board, &found.san);
        if let [mv] = possible[..] {
            let Some(next) = after(&board, mv) else { break };
            board = next;
            out.push(mv);
            continue;
        }
        let rest = &line[i + 1..];
        let home = if found.black { ["b8", "g8"] } else { ["b1", "g1"] };
        let tries = possible.into_iter().filter_map(|mv| {
            let next = after(&board, mv)?;
            let moves = read_line(&next, rest);
            let unmoved = found.san.starts_with('N') && home.contains(&mv.from().to_string().as_str());
            Some(((moves.len(), well_written(&next, &moves, rest), unmoved), mv, moves))
        });
        let mut tries: Vec<_> = tries.collect();
        tries.sort_by_key(|t| std::cmp::Reverse(t.0));
        if let [best, second, ..] = &tries[..]
            && best.0 > second.0
        {
            out.push(best.1);
            out.extend(&best.2);
        }
        break;
    }
    out
}

/// How many moves are written in the text exactly as they should be.
fn well_written(board: &Board, moves: &[Move], line: &[Found]) -> usize {
    let mut board = *board;
    let is_right = |(mv, found): (&Move, &Found)| {
        let san = san::move_to_san(&board, *mv).is_some_and(|s| bare(s.as_ref()) == bare(&found.san));
        board = after(&board, *mv)?;
        Some(san)
    };
    moves.iter().zip(line).map_while(is_right).filter(|right| *right).count()
}

/// How many moves of a line can be played.
pub(crate) fn playable(board: &Board, line: &[Found]) -> usize {
    read_line(board, line).len()
}

/// Plays a line as far as it goes. Returns its nodes.
pub(crate) fn play_line(game: &mut Game, at: NodeId, line: &[Found]) -> Vec<NodeId> {
    let mut at = at;
    let mut out = Vec::new();
    for (mv, found) in read_line(game.board(at), line).into_iter().zip(line) {
        at = game.play_move(at, mv).expect("the line was read in this position");
        sign(game, at, found);
        out.push(at);
    }
    out
}

/// The FEN of a diagram that opens a game, with the place in the count of its first move, and what it is, if known.
pub(crate) fn starting_fen(placement: &str, turn: u32, first: Option<&str>) -> String {
    let rows: Vec<String> = placement
        .split('/')
        .map(|row| row.chars().map(|c| c.to_digit(10).map_or(c.to_string(), |n| ".".repeat(n as usize))).collect())
        .collect();
    let has =
        |row: usize, file: usize, piece: u8| rows.get(row).is_some_and(|r| r.as_bytes().get(file) == Some(&piece));
    let mut castling = String::new();
    for (right, row, king, rook, file) in
        [('K', 7, b'K', b'R', 7), ('Q', 7, b'K', b'R', 0), ('k', 0, b'k', b'r', 7), ('q', 0, b'k', b'r', 0)]
    {
        if has(row, 4, king) && has(row, file, rook) {
            castling.push(right);
        }
    }
    let castling = if castling.is_empty() { "-" } else { &castling };
    let black = turn % 2 == 1;
    // "22 dxc6" to an empty square, beside a pawn that has just moved, is en passant
    let en_passant = first.map(str::as_bytes).and_then(|san| {
        let &[_, b'x', file @ b'a'..=b'h', rank, ..] = san else { return None };
        let column = usize::from(file - b'a');
        let (own_rank, row, pawn) = if black { (b'3', 5, b'P') } else { (b'6', 2, b'p') };
        let beside = if black { row - 1 } else { row + 1 };
        let fits =
            san[0].is_ascii_lowercase() && rank == own_rank && has(row, column, b'.') && has(beside, column, pawn);
        fits.then(|| format!("{}{}", file as char, rank as char))
    });
    let en_passant = en_passant.as_deref().unwrap_or("-");
    format!("{placement} {} {castling} {en_passant} 0 {}", if black { 'b' } else { 'w' }, turn / 2)
}

/// Every way to play `missing` moves so that the line can follow.
fn fillings(board: &Board, missing: u32, line: &[Found], played: &[Move]) -> Vec<(Vec<Move>, Board)> {
    if missing == 0 {
        return if playable(board, line) == line.len() { vec![(played.to_vec(), *board)] } else { Vec::new() };
    }
    let next = |mv: Move| Some((after(board, mv)?, [played, &[mv]].concat()));
    let nexts: Vec<_> = board.legal_moves().into_iter().filter_map(next).collect();
    nexts.iter().flat_map(|(board, played)| fillings(board, missing - 1, line, played)).collect()
}

/// The only move, or pair of moves, that fits between the position and the line after it. With several, the only one
/// that passes by a diagram printed nearby.
fn deduce(board: &Board, missing: u32, line: &[Found], diagrams: &HashSet<&str>) -> Option<Vec<Move>> {
    let mut fit = fillings(board, missing, line, &[]);
    if fit.len() > 1 {
        fit.retain(|(_, board)| passes_by(board, line, diagrams));
    }
    if fit.len() == 1 { fit.pop().map(|(moves, _)| moves) } else { None }
}

/// Whether the position, or one of the next, is in a diagram.
fn passes_by(board: &Board, line: &[Found], diagrams: &HashSet<&str>) -> bool {
    let play = |board: &Board, found: &Found| after(board, read_move(board, &found.san)?);
    let mut next = line.iter();
    std::iter::successors(Some(*board), |board| play(board, next.next()?))
        .any(|board| diagrams.contains(placement(&board).as_str()))
}

/// Writes the signs of a move that has none yet.
fn sign(game: &mut Game, node: NodeId, found: &Found) {
    if game.nags(node).is_empty() {
        let evaluation = evaluation_nag(found.evaluation, !found.black);
        game.nags_mut(node).extend(nag_of(&found.marks).into_iter().chain(evaluation));
    }
}

/// The diagrams near a block, up to two blocks of moves away: some books print them before the move, at the top of the
/// page.
fn diagrams_near<'a>(blocks: &'a [Block], i: usize, played: &BTreeMap<usize, Vec<Found>>) -> HashSet<&'a str> {
    let before: Vec<usize> = (0..i).rev().collect();
    let after: Vec<usize> = (i + 1..blocks.len()).collect();
    let mut near = HashSet::new();
    for side in [before, after] {
        let mut left = 2;
        for k in side {
            near.extend(blocks[k].placement());
            left -= u32::from(played.contains_key(&k));
            if left == 0 {
                break;
            }
        }
    }
    near
}

/// Puts together the blocks that play moves. `start` is the diagram of the starting position.
fn build(blocks: &[Block], played: &[usize], start: Option<usize>) -> Option<Skeleton> {
    let lines: BTreeMap<usize, Vec<Found>> = played.iter().map(|&i| (i, moves(&main_text(&blocks[i])))).collect();
    let first = lines.values().next()?.first()?;
    let game = match start.and_then(|i| blocks[i].placement()) {
        Some(placement) => Game::from_fen(&starting_fen(placement, first.turn(), Some(&first.san)))?,
        None => Game::new(),
    };
    let mut out =
        Skeleton { game, places: BTreeMap::new(), unplaced: Vec::new(), deduced: Vec::new(), renumbered: Vec::new() };
    let mut at = Game::ROOT;
    for (&i, line) in &lines {
        let next = lines.range(i + 1..).next().and_then(|(_, l)| l.first()).map(Found::turn);
        let corrected = next.and_then(|next| renumbered(&out.game, at, line, next));
        if corrected.is_some() {
            out.renumbered.push((blocks[i].page, with_letters(&blocks[i].text)));
        }
        let line = corrected.as_ref().unwrap_or(line);
        let (first, left) = out.add_line(&mut at, line, &diagrams_near(blocks, i, &lines), &blocks[i]);
        if let Some(first) = first {
            out.places.insert(i, Place { first, last: at });
        }
        if first.is_none() || !left.is_empty() {
            let from =
                left.first().map(|m| format!(" (from {}{}{})", m.number, if m.black { "..." } else { " " }, m.san));
            let text = with_letters(&blocks[i].text) + &from.unwrap_or_default();
            out.unplaced.push((blocks[i].page, text));
        }
    }
    Some(out)
}

/// "24 ♗d1", "22...♗xd1", "25 ♖fxd1": a line with a wrong number that fills exactly the gap before the next one.
fn renumbered(game: &Game, at: NodeId, line: &[Found], next: u32) -> Option<Vec<Found>> {
    let expected = game.turn(at) + 1;
    let count = u32::try_from(line.len()).ok()?;
    if at == Game::ROOT || line.first()?.turn() == expected || next != expected + count {
        return None;
    }
    let line: Vec<Found> = (expected..).zip(line).map(|(turn, found)| found.clone().with_turn(turn)).collect();
    (playable(game.board(at), &line) == line.len()).then_some(line)
}

impl Skeleton {
    /// Plays a line after the last move. Returns its first move in the tree and the moves that did not fit.
    fn add_line<'a>(
        &mut self,
        at: &mut NodeId,
        line: &'a [Found],
        diagrams: &HashSet<&str>,
        block: &Block,
    ) -> (Option<NodeId>, &'a [Found]) {
        let mut rest = line;
        let mut first = None;
        while !rest.is_empty() {
            // a stretch without a jump in the numbers
            let end = (1..rest.len()).find(|&k| rest[k].turn() != rest[k - 1].turn() + 1).unwrap_or(rest.len());
            let stretch = &rest[..end];
            let target = stretch[0].turn() - 1;
            let mut from =
                std::iter::successors(Some(*at), |&n| self.game.parent(n)).find(|&n| self.game.turn(n) <= target);
            if let Some(mut node) = from
                && (1..=2).contains(&(target - self.game.turn(node)))
                && let Some(lost) = deduce(self.game.board(node), target - self.game.turn(node), stretch, diagrams)
            {
                for mv in lost {
                    node = self.add_deduced(node, mv, block);
                    first = first.or(Some(node));
                }
                from = Some(node);
            }
            let fits = |n: &NodeId, count: usize| {
                self.game.turn(*n) == target && playable(self.game.board(*n), stretch) >= count
            };
            // or another branch where the whole stretch is possible, from the newest to the oldest
            let here = from;
            let from = from.filter(|n| fits(n, 1)).or_else(|| self.game.nodes().filter(|n| fits(n, end)).last());
            let Some(mut node) = from else {
                // "14...♕xa3 15 bxa3 g6": the first move is impossible, and only one other lets the next two be played
                let here = here.filter(|&n| self.game.turn(n) == target && end > 2);
                let lost = here.and_then(|n| Some((n, deduce(self.game.board(n), 1, &stretch[1..], diagrams)?)));
                if let Some((node, lost)) = lost {
                    *at = self.add_deduced(node, lost[0], block);
                    first = first.or(Some(*at));
                    rest = &rest[1..];
                    continue;
                }
                // "14 ♕xa3 15 bxa3": the first move was misread, and the next one may tell which it was
                if end < rest.len() {
                    rest = &rest[end..];
                    continue;
                }
                break;
            };
            let possible = playable(self.game.board(node), stretch);
            for played in play_line(&mut self.game, node, stretch) {
                node = played;
                first = first.or(Some(node));
            }
            *at = node;
            rest = &rest[possible..];
            if possible == end {
                continue;
            }
            // one impossible move in the middle: is there only one other that lets the next two be played?
            let next = &stretch[possible + 1..];
            let lost = if next.len() > 1 { deduce(self.game.board(node), 1, next, diagrams) } else { None };
            let Some(lost) = lost else { break };
            *at = self.add_deduced(node, lost[0], block);
            rest = &rest[1..];
        }
        (first, rest)
    }

    fn add_deduced(&mut self, at: NodeId, mv: Move, block: &Block) -> NodeId {
        let node = self.game.play_move(at, mv).expect("a deduced move is legal");
        self.deduced.push((block.page, format!("{} <- {}", with_letters(&block.text), self.game.san(node))));
        node
    }
}

/// The played moves of a section. `None` when there are none, or when too many of them do not fit together.
///
/// Corrects the blocks on the way: bold type lost in the middle of a paragraph is a mistake of OCR, and a bold line that
/// does not fit in the game belongs to a variation of the text.
pub fn assemble(blocks: &mut [Block], start: Option<usize>) -> Option<Skeleton> {
    for block in blocks.iter_mut().filter(|b| b.kind == Kind::Paragraph && !b.starts_bold()) {
        block.set_bold(false);
    }
    let played = |blocks: &[Block]| -> Vec<usize> {
        (0..blocks.len()).filter(|&i| !blocks[i].is_subline && plays_move(&blocks[i])).collect()
    };
    let mut lines = played(blocks);
    if lines.is_empty() && start.is_some() {
        // a game without bold type in a book that uses it: the moves are in lines of their own
        for block in blocks.iter_mut().filter(|b| b.kind == Kind::Paragraph && only_moves(&b.text)) {
            block.set_bold(true);
        }
        lines = played(blocks);
    }
    // "6 ♗e2 e5 7 0-0" above "1 d4 ♘f6 ...": the first one is the title of the chapter
    let opens = |i: &usize| moves(&main_text(&blocks[*i])).first().is_some_and(|m| m.turn() == 2);
    if let Some(title) = lines.iter().position(opens).filter(|_| start.is_none()) {
        for i in lines.drain(..title) {
            blocks[i].set_bold(false);
        }
    }
    let mut skeleton = build(blocks, &lines, start)?;
    let out: Vec<usize> = lines.iter().copied().filter(|i| !skeleton.places.contains_key(i)).collect();
    if !out.is_empty() && out.len() * 10 <= lines.len() {
        for &i in &out {
            blocks[i].is_subline = true;
            blocks[i].set_bold(false);
        }
        lines = played(blocks);
        skeleton = build(blocks, &lines, start)?;
    }
    // a game broken in the middle keeps what comes before: the moves that do not fit are read as text
    let first = lines.first()?;
    for i in lines.iter().filter(|i| !skeleton.places.contains_key(i)) {
        blocks[*i].set_bold(false);
    }
    skeleton.places.contains_key(first).then_some(skeleton)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        convert::blocks::testing::{diagram, paragraph},
        pgn,
    };

    fn movetext(skeleton: &Skeleton) -> String {
        let text = pgn::write(&skeleton.game);
        text.trim().trim_end_matches(" *").rsplit('\n').next().unwrap().to_owned()
    }

    #[test]
    fn blocks_go_back_to_where_they_start() {
        let mut blocks = ["**1 e4 d5!**", "Text.", "**A: 2 exd5 ♘f6**", "**B: 2 ♘c3**", "**2...♘f6**"].map(paragraph);
        let skeleton = assemble(&mut blocks, None).unwrap();
        assert_eq!(movetext(&skeleton), "1. e4 d5 $1 2. exd5 (2. Nc3 Nf6) 2... Nf6");
        assert_eq!(skeleton.places.keys().copied().collect::<Vec<_>>(), [0, 2, 3, 4]);
    }

    #[test]
    fn a_lost_move_is_deduced_when_only_one_fits() {
        let mut blocks = ["**1 e4 e5 2 ♘f3 ♘c6 3 ♗b5 a6**", "**4...dxc6**"].map(paragraph);
        let skeleton = assemble(&mut blocks, None).unwrap();
        assert_eq!(movetext(&skeleton), "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxc6 dxc6");
        assert_eq!(skeleton.deduced, [(9, "4...dxc6 <- Bxc6".to_owned())]);
        // many moves let Black castle or play ...d6: nothing is made up
        let mut blocks = ["**1 e4 e5**", "**2 ♘f3 ♘c6**", "**3 ♗b5 a6**", "**4 ♗a4**", "**5...d6**"].map(paragraph);
        let skeleton = assemble(&mut blocks, None).unwrap();
        assert!(skeleton.deduced.is_empty());
        assert_eq!(skeleton.unplaced, [(9, "5...d6 (from 5...d6)".to_owned())]);
    }

    #[test]
    fn a_wrong_number_and_a_broken_game() {
        let mut blocks =
            ["**1 e4 e5 2 ♘f3 ♘c6**", "**5 ♗b5**", "**3...a6**", "**9 ♖h7**", "**9...♖a3**"].map(paragraph);
        let skeleton = assemble(&mut blocks, None).unwrap();
        assert_eq!(movetext(&skeleton), "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6");
        assert_eq!((skeleton.renumbered.len(), skeleton.unplaced.len()), (1, 2));
        assert!(!blocks[3].starts_bold());
    }

    #[test]
    fn a_title_with_moves_is_not_played() {
        let mut blocks = ["**2 ♘f3 ♘c6**", "**1 e4 e5 2 ♘f3 ♘c6**"].map(paragraph);
        let skeleton = assemble(&mut blocks, None).unwrap();
        assert_eq!(skeleton.places.keys().copied().collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn ambiguous_moves() {
        let last = |fen: &str, line: &str| {
            let mut game = Game::from_fen(fen).unwrap();
            let line = play_line(&mut game, Game::ROOT, &moves(line));
            line.first().map(|n| game.san(*n).to_owned())
        };
        // the knight that has not moved, or the one that the next moves need
        let knights = "4k3/8/8/8/8/5N2/8/1N2K2R w K - 0 5";
        assert_eq!(last(knights, "5 ♘d2").as_deref(), Some("Nbd2"));
        assert_eq!(last(knights, "5 ♘d2 ♔e7 6 ♘g5").as_deref(), Some("Nbd2"));
        assert_eq!(last(knights, "5 ♘d2 ♔e7 6 ♘a3").as_deref(), Some("Nfd2"));
        // two rooks: "♖cd1" tells that the one from c5 went to c1, and nothing tells the first one alone
        let rooks = "4k3/8/8/2R5/8/8/4K3/5R2 w - - 0 5";
        assert_eq!(last(rooks, "5 ♖c1"), None);
        assert_eq!(last(rooks, "5 ♖c1 ♔e7 6 ♖cd1").as_deref(), Some("Rcc1"));
    }

    #[test]
    fn en_passant_from_a_diagram() {
        let fen = starting_fen("4k3/8/8/2pP4/8/8/8/4K3", 44, Some("dxc6"));
        assert_eq!(fen, "4k3/8/8/2pP4/8/8/8/4K3 w - c6 0 22");
        assert!(Game::from_fen(&fen).unwrap().play(Game::ROOT, "dxc6").is_some());
    }

    #[test]
    fn a_misread_move_in_the_middle_is_deduced() {
        let mut blocks = ["**1 e4 e5 2 ♘f3 ♘c6 3 ♗b5 a6 4 ♗xc8 dxc6 5 0-0**"].map(paragraph);
        let skeleton = assemble(&mut blocks, None).unwrap();
        assert_eq!(movetext(&skeleton), "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxc6 dxc6 5. O-O");
        assert!(skeleton.unplaced.is_empty());
    }

    #[test]
    fn a_misread_move_at_the_start_is_deduced() {
        let mut blocks = ["**1 e4 e5 2 ♘f3 ♘c6 3 ♗b5 a6**", "**4 ♕xc6 dxc6 5 0-0**"].map(paragraph);
        let skeleton = assemble(&mut blocks, None).unwrap();
        assert_eq!(movetext(&skeleton), "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxc6 dxc6 5. O-O");
        assert_eq!(skeleton.deduced.len(), 1);
    }

    #[test]
    fn a_diagram_chooses_the_lost_move() {
        let mut blocks = [
            diagram("7k/8/8/8/8/8/r7/K7 w - - 0 1"),
            paragraph("**30 ♔xa2**"),
            diagram("8/7k/8/8/8/8/K7/8 w - - 0 1"),
            paragraph("**31 ♔b3 ♔g6**"),
        ];
        let skeleton = assemble(&mut blocks, Some(0)).unwrap();
        assert_eq!(movetext(&skeleton), "30. Kxa2 Kh7 31. Kb3 Kg6");
        assert_eq!(skeleton.deduced.len(), 1);
    }

    #[test]
    fn the_game_starts_at_the_diagram() {
        let mut blocks = [diagram("r3k3/8/8/8/8/8/8/4K2R w - - 0 1"), paragraph("**30 0-0 0-0-0**")];
        assert_eq!(movetext(&assemble(&mut blocks, Some(0)).unwrap()), "30. O-O O-O-O");
    }

    #[test]
    fn a_bold_line_of_another_variation_leaves_the_game() {
        let lines = ["1 e4 e5", "2 ♘f3 ♘c6", "3 ♗b5 a6", "4 ♗a4 ♘f6", "5 ♕xh7", "5 0-0 ♗e7", "6 ♖e1 b5", "7 ♗b3 d6"];
        let more = ["8 c3 0-0", "9 h3", "9...♘a5"];
        let mut blocks: Vec<Block> = lines.iter().chain(&more).map(|t| paragraph(&format!("**{t}**"))).collect();
        let skeleton = assemble(&mut blocks, None).unwrap();
        assert!(skeleton.unplaced.is_empty() && blocks[4].is_subline);
        assert_eq!(skeleton.game.main_line().len(), 18);
    }
}
