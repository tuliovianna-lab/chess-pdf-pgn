//! The tree of a game: moves, variations, comments and annotation symbols.

use gigachess::{Board, Color, Move, fen::parse_fen, san};

/// A node of a [`Game`]. The root is the starting position and has no move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(usize);

#[derive(Clone, Debug)]
struct Node {
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    san: String,
    mv: Option<Move>,
    board: Board,
    nags: Vec<u8>,
    before: String,
    after: String,
}

/// One game: tags and a tree of moves. The first child of a node is its main continuation.
#[derive(Clone, Debug)]
pub struct Game {
    /// PGN tags, in writing order.
    pub tags: Vec<(String, String)>,
    nodes: Vec<Node>,
}

impl Default for Game {
    fn default() -> Self {
        Self::new()
    }
}

impl Game {
    /// The starting position, before any move.
    pub const ROOT: NodeId = NodeId(0);

    /// A game from the usual starting position.
    pub fn new() -> Self {
        Self::from_board(Board::startpos())
    }

    /// A game from the same starting position, without any move.
    #[must_use]
    pub(crate) fn restarted(&self) -> Self {
        Self::from_board(*self.board(Self::ROOT))
    }

    /// A game from the position of a FEN. `None` when it is not a FEN, or not a position of chess.
    pub fn from_fen(fen: &str) -> Option<Self> {
        parse_fen(fen).ok().map(Self::from_board)
    }

    fn from_board(board: Board) -> Self {
        let root = Node {
            parent: None,
            children: Vec::new(),
            san: String::new(),
            mv: None,
            board,
            nags: Vec::new(),
            before: String::new(),
            after: String::new(),
        };
        Self { tags: Vec::new(), nodes: vec![root] }
    }

    /// The value of a tag, such as "White".
    pub fn tag(&self, name: &str) -> Option<&str> {
        self.tags.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// Changes a tag, or adds it at the end.
    pub fn set_tag(&mut self, name: &str, value: impl Into<String>) {
        match self.tags.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => *v = value.into(),
            None => self.tags.push((name.to_owned(), value.into())),
        }
    }

    /// Plays a move after `at`. A move that is already there is not repeated: its node is returned.
    /// `None` when the move is not legal, or cannot be read in that position.
    pub fn play(&mut self, at: NodeId, text: &str) -> Option<NodeId> {
        let board = *self.board(at);
        self.play_move(at, read_move(&board, text)?)
    }

    /// The same as [`Game::play`], for a move already read.
    pub(crate) fn play_move(&mut self, at: NodeId, mv: Move) -> Option<NodeId> {
        let board = *self.board(at);
        if let Some(&known) = self.children(at).iter().find(|c| self.nodes[c.0].mv == Some(mv)) {
            return Some(known);
        }
        let san = san::move_to_san(&board, mv)?.to_string();
        let mut next = board;
        next.play(mv).ok()?;
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            parent: Some(at),
            children: Vec::new(),
            san,
            mv: Some(mv),
            board: next,
            nags: Vec::new(),
            before: String::new(),
            after: String::new(),
        });
        self.nodes[at.0].children.push(id);
        Some(id)
    }

    /// The move that leads to the node.
    pub(crate) fn mv(&self, id: NodeId) -> Option<Move> {
        self.nodes[id.0].mv
    }

    /// The moves from the starting position to the node.
    pub(crate) fn moves_to(&self, id: NodeId) -> Vec<Move> {
        self.path(id).into_iter().filter_map(|n| self.mv(n)).collect()
    }

    /// The move with that text after a node, when it is legal there.
    pub(crate) fn legal(&self, id: NodeId, text: &str) -> Option<Move> {
        read_move(self.board(id), text)
    }

    /// Changes the order of a move among its alternatives.
    pub(crate) fn reorder(&mut self, id: NodeId, index: usize) {
        if let Some(parent) = self.parent(id) {
            let children = &mut self.nodes[parent.0].children;
            children.retain(|c| *c != id);
            children.insert(index.min(children.len()), id);
        }
    }

    /// Every node as it appears in the text: a move, its continuation, and then its alternatives.
    pub fn in_order(&self) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![Self::ROOT];
        while let Some(id) = stack.pop() {
            out.push(id);
            stack.extend(self.children(id).iter().rev());
        }
        out
    }

    /// The FEN of the starting position, when it is not the usual one.
    pub fn starting_fen(&self) -> Option<String> {
        let fen = self.board(Self::ROOT).to_fen();
        (fen != Board::startpos().to_fen()).then(|| fen.to_string())
    }

    /// Whether the move is not the first choice of its position.
    pub fn is_alternative(&self, id: NodeId) -> bool {
        self.parent(id).is_some_and(|p| self.children(p).first() != Some(&id))
    }

    /// The pieces on the board, the first field of a FEN.
    pub(crate) fn placement(&self, id: NodeId) -> String {
        self.board(id).to_fen().split(' ').next().unwrap_or_default().to_owned()
    }

    /// The node before it. `None` for the root.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id.0].parent
    }

    /// The moves after it, the main continuation first.
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.nodes[id.0].children
    }

    /// The move that leads to the node, as "Nf3" or "exd8=Q+". Empty for the root.
    pub fn san(&self, id: NodeId) -> &str {
        &self.nodes[id.0].san
    }

    /// The position after the move, as FEN.
    pub fn fen(&self, id: NodeId) -> String {
        self.board(id).to_fen().to_string()
    }

    /// The position after the move.
    pub(crate) fn board(&self, id: NodeId) -> &Board {
        &self.nodes[id.0].board
    }

    /// Annotation symbols: 1 is "!", 2 is "?", and so on.
    pub fn nags(&self, id: NodeId) -> &[u8] {
        &self.nodes[id.0].nags
    }

    /// To change the annotation symbols.
    pub fn nags_mut(&mut self, id: NodeId) -> &mut Vec<u8> {
        &mut self.nodes[id.0].nags
    }

    /// The comment written before the move.
    pub fn before(&self, id: NodeId) -> &str {
        &self.nodes[id.0].before
    }

    /// To change the comment before the move.
    pub fn before_mut(&mut self, id: NodeId) -> &mut String {
        &mut self.nodes[id.0].before
    }

    /// The comment written after the move. For the root, the text that opens the game.
    pub fn after(&self, id: NodeId) -> &str {
        &self.nodes[id.0].after
    }

    /// To change the comment after the move.
    pub fn after_mut(&mut self, id: NodeId) -> &mut String {
        &mut self.nodes[id.0].after
    }

    /// Number and side of the move that leads to the node: `(12, true)` for "12...Nf6". `None` for the root.
    pub fn move_number(&self, id: NodeId) -> Option<(u16, bool)> {
        let board = self.board(self.parent(id)?);
        Some((board.fullmove_number(), board.turn() == Color::Black))
    }

    /// Half moves, counted as in [`crate::convert::notation::Found::turn`]: the move that leads to the node.
    /// For the root, the move before the first one.
    pub(crate) fn turn(&self, id: NodeId) -> u32 {
        let board = self.board(id);
        u32::from(board.fullmove_number()) * 2 + u32::from(board.turn() == Color::Black) - 1
    }

    /// Nodes from the first move to `id`, without the root.
    pub fn path(&self, id: NodeId) -> Vec<NodeId> {
        let mut path: Vec<NodeId> = std::iter::successors(Some(id), |&n| self.parent(n)).collect();
        path.pop();
        path.reverse();
        path
    }

    /// Nodes of the main line, without the root.
    pub fn main_line(&self) -> Vec<NodeId> {
        std::iter::successors(self.children(Self::ROOT).first(), |n| self.children(**n).first()).copied().collect()
    }

    /// Every node, the root included, in the order they were added.
    pub fn nodes(&self) -> impl Iterator<Item = NodeId> + use<> {
        (0..self.nodes.len()).map(NodeId)
    }
}

impl NodeId {
    /// Place in the order the nodes were added.
    pub(crate) fn index(self) -> usize {
        self.0
    }
}

/// Reads a move in a position. "c5" is never the capture dxc5, which `gigachess` accepts.
pub(crate) fn read_move(board: &Board, text: &str) -> Option<Move> {
    let mv = san::san_to_move(board, text)?;
    let is_push = matches!(text.as_bytes(), [b'a'..=b'h', b'1'..=b'8', ..]);
    let captures = || san::move_to_san(board, mv).is_some_and(|s| s.to_string().contains('x'));
    (!is_push || !captures()).then_some(mv)
}

/// The moves that a text may mean in a position: more than one for "Nd7" when two knights can go there.
pub(crate) fn possible_moves(board: &Board, text: &str) -> Vec<Move> {
    if let Some(mv) = read_move(board, text) {
        return vec![mv];
    }
    let text = text.trim_end_matches(['+', '#']);
    let body = text.replace('x', "");
    let Some(piece) = body.chars().next().filter(|c| "NBRQ".contains(*c)) else { return Vec::new() };
    let Some((from, to)) = body[1..].split_at_checked(body.len().saturating_sub(3)) else { return Vec::new() };
    let means = |mv: &Move| {
        let origin = mv.from().to_string();
        mv.to().to_string() == to
            && from.chars().all(|c| origin.contains(c))
            && san::move_to_san(board, *mv).is_some_and(|s| s.to_string().starts_with(piece))
    };
    board.legal_moves().into_iter().filter(means).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(game: &mut Game, from: NodeId, moves: &str) -> NodeId {
        moves.split(' ').fold(from, |at, m| game.play(at, m).unwrap_or_else(|| panic!("{m}")))
    }

    #[test]
    fn variations_keep_the_order_they_were_added() {
        let mut g = Game::new();
        let e5 = line(&mut g, Game::ROOT, "e4 e5");
        let e4 = g.parent(e5).unwrap();
        let c5 = line(&mut g, e4, "c5");
        assert_eq!(g.children(e4), [e5, c5]);
        assert_eq!(g.main_line(), [e4, e5]);
    }

    #[test]
    fn a_known_move_is_not_repeated() {
        let mut g = Game::new();
        let a = line(&mut g, Game::ROOT, "e4 e5 Nf3");
        assert_eq!(line(&mut g, Game::ROOT, "e4 e5 Ngf3"), a);
        assert_eq!(g.nodes().count(), 4);
    }

    #[test]
    fn illegal_and_ambiguous_moves_are_refused() {
        let mut g = Game::new();
        assert_eq!(g.play(Game::ROOT, "e5"), None);
        let at = line(&mut g, Game::ROOT, "d4 d5 Nf3 Nf6");
        assert_eq!(g.play(at, "Nd2"), None);
        assert!(g.play(at, "Nbd2").is_some());
        assert_eq!(g.nodes().count(), 6);
    }

    #[test]
    fn move_numbers_follow_the_starting_position() {
        let mut g = Game::from_fen("4k3/8/8/8/8/8/4P3/4K3 b - - 0 30").unwrap();
        assert_eq!(g.move_number(Game::ROOT), None);
        let kd7 = g.play(Game::ROOT, "Kd7").unwrap();
        let e4 = g.play(kd7, "e4").unwrap();
        assert_eq!((g.move_number(kd7), g.move_number(e4)), (Some((30, true)), Some((31, false))));
        assert_eq!(g.path(e4), [kd7, e4]);
        assert_eq!((g.turn(Game::ROOT), g.turn(kd7), g.turn(e4)), (60, 61, 62));
    }
}
