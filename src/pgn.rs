//! Reads and writes PGN, the text format for chess games.

use std::fmt;

use crate::tree::{Game, NodeId};

const RESULTS: [&str; 4] = ["1-0", "0-1", "1/2-1/2", "*"];

/// Writes one game, with the whole movetext in one line and a line break at the end.
pub fn write(game: &Game) -> String {
    let mut out = String::new();
    for (name, value) in &game.tags {
        out += &format!("[{name} \"{}\"]\n", value.replace('\\', "\\\\").replace('"', "\\\""));
    }
    out.push('\n');
    let mut text = Movetext { game, words: Vec::new() };
    text.comment(game.after(Game::ROOT));
    text.line(Game::ROOT, true);
    text.words.push(game.tag("Result").filter(|r| RESULTS.contains(r)).unwrap_or("*").to_owned());
    out += &text.words.join(" ");
    out.push('\n');
    out
}

/// Writes several games, with an empty line between them.
pub fn write_all(games: &[Game]) -> String {
    games.iter().map(write).collect::<Vec<_>>().join("\n")
}

struct Movetext<'a> {
    game: &'a Game,
    words: Vec<String>,
}

impl Movetext<'_> {
    /// Braces would end the comment too early, so they are written as parentheses.
    fn comment(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        self.words.push(format!("{{{}}}", text.replace('{', "(").replace('}', ")")));
        true
    }

    /// A move with its symbols and comments. Returns whether the next black move needs its number.
    fn node(&mut self, id: NodeId, interrupted: bool) -> bool {
        let interrupted = self.comment(self.game.before(id)) || interrupted;
        if let Some((number, black)) = self.game.move_number(id) {
            if !black {
                self.words.push(format!("{number}."));
            } else if interrupted {
                self.words.push(format!("{number}..."));
            }
        }
        self.words.push(self.game.san(id).to_owned());
        self.words.extend(self.game.nags(id).iter().map(|n| format!("${n}")));
        self.comment(self.game.after(id))
    }

    /// The moves after `at`, each followed by its alternatives.
    fn line(&mut self, mut at: NodeId, mut interrupted: bool) {
        while let Some((&main, others)) = self.game.children(at).split_first() {
            interrupted = self.node(main, interrupted);
            for &other in others {
                let open = self.words.len();
                let cut = self.node(other, true);
                self.line(other, cut);
                self.words[open].insert(0, '(');
                if let Some(last) = self.words.last_mut() {
                    last.push(')');
                }
                interrupted = true;
            }
            at = main;
        }
    }
}

/// What went wrong while reading, and in which line of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PgnError {
    /// The line, from 1.
    pub line: usize,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for PgnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for PgnError {}

/// Reads all the games of a file. Stops at the first mistake.
///
/// Of two comments in a row, the first belongs to the move before it and the second to the move after it.
pub fn read(text: &str) -> Result<Vec<Game>, PgnError> {
    let mut reader = Reader { text, at: 0 };
    reader.skip(|c| c.is_whitespace() || c == '\u{feff}');
    let mut games = Vec::new();
    while reader.peek().is_some() {
        games.push(reader.game()?);
        reader.skip(char::is_whitespace);
    }
    Ok(games)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn skip(&mut self, wanted: impl Fn(char) -> bool) -> &'a str {
        let rest = self.rest();
        let end = rest.find(|c| !wanted(c)).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    /// Takes the text up to `end`, and jumps over it.
    fn until(&mut self, end: &str, what: &str) -> Result<&'a str, PgnError> {
        let rest = self.rest();
        let n = rest.find(end).ok_or_else(|| self.error(format!("{what} is not closed")))?;
        self.at += n + end.len();
        Ok(&rest[..n])
    }

    fn error(&self, message: impl Into<String>) -> PgnError {
        PgnError { line: self.text[..self.at].matches('\n').count() + 1, message: message.into() }
    }

    fn tag(&mut self) -> Result<(String, String), PgnError> {
        self.at += 1;
        let name = self.until("\"", "a tag")?.trim().to_owned();
        let mut value = String::new();
        loop {
            let c = self.peek().ok_or_else(|| self.error("a tag is not closed"))?;
            self.at += c.len_utf8();
            match c {
                '"' => break,
                '\\' => {
                    let escaped = self.peek().ok_or_else(|| self.error("a tag is not closed"))?;
                    self.at += escaped.len_utf8();
                    value.push(escaped);
                }
                _ => value.push(c),
            }
        }
        self.until("]", "a tag")?;
        Ok((name, value))
    }

    fn game(&mut self) -> Result<Game, PgnError> {
        let mut tags = Vec::new();
        while self.peek() == Some('[') {
            tags.push(self.tag()?);
            self.skip(char::is_whitespace);
        }
        let mut game = match tags.iter().find(|(n, _)| n == "FEN") {
            Some((_, fen)) => Game::from_fen(fen).ok_or_else(|| self.error(format!("FEN not understood: {fen}")))?,
            None => Game::new(),
        };
        game.tags = tags;
        self.movetext(&mut game)?;
        Ok(game)
    }

    fn movetext(&mut self, game: &mut Game) -> Result<(), PgnError> {
        let mut at = Game::ROOT;
        let mut open: Vec<NodeId> = Vec::new();
        // whether the next comment belongs to the move already read, and what waits for the next move
        let mut follows_move = true;
        let mut waiting = String::new();
        loop {
            self.skip(char::is_whitespace);
            let Some(c) = self.peek() else { return Ok(()) };
            match c {
                // a new game without a result before it
                '[' => return Ok(()),
                '{' | ';' => {
                    self.at += 1;
                    let text = if c == '{' { self.until("}", "a comment")? } else { self.skip(|c| c != '\n').trim() };
                    if follows_move {
                        game.after_mut(at).push_str(text);
                        follows_move = false;
                    } else {
                        if !waiting.is_empty() {
                            waiting.push(' ');
                        }
                        waiting.push_str(text);
                    }
                }
                '(' => {
                    self.at += 1;
                    let parent = game.parent(at).ok_or_else(|| self.error("a variation before the first move"))?;
                    open.push(at);
                    at = parent;
                    follows_move = false;
                }
                ')' => {
                    self.at += 1;
                    at = open.pop().ok_or_else(|| self.error("a variation is closed twice"))?;
                    follows_move = false;
                }
                '$' => {
                    self.at += 1;
                    let digits = self.skip(|c| c.is_ascii_digit());
                    let nag = digits.parse().map_err(|_| self.error(format!("symbol not understood: ${digits}")))?;
                    game.nags_mut(at).push(nag);
                }
                _ => {
                    let start = self.at;
                    let word = self.skip(|c| !c.is_whitespace() && !"{}()[];$".contains(c));
                    if word.is_empty() {
                        return Err(self.error(format!("unexpected {c:?}")));
                    }
                    if RESULTS.contains(&word) {
                        if open.is_empty() {
                            return Ok(());
                        }
                        continue;
                    }
                    // "12.Nf3", "12...", "12", but "0-0" is a move
                    let rest = word.trim_start_matches(|c: char| c.is_ascii_digit());
                    let san =
                        if rest.is_empty() || rest.starts_with('.') { rest.trim_start_matches('.') } else { word };
                    if san.is_empty() {
                        continue;
                    }
                    at = game.play(at, san).ok_or_else(|| {
                        self.at = start;
                        self.error(format!("move not possible: {word}"))
                    })?;
                    if !waiting.is_empty() {
                        *game.before_mut(at) = std::mem::take(&mut waiting);
                    }
                    let marks = &san[san.trim_end_matches(['!', '?']).len()..];
                    game.nags_mut(at).extend(nag_of(marks));
                    follows_move = true;
                }
            }
        }
    }
}

/// The symbol for "!", "?", "!!", "??", "!?" and "?!".
pub(crate) fn nag_of(marks: &str) -> Option<u8> {
    MARKS.iter().find(|(m, _)| *m == marks).map(|(_, nag)| *nag)
}

const MARKS: [(&str, u8); 6] = [("!", 1), ("?", 2), ("!!", 3), ("??", 4), ("!?", 5), ("?!", 6)];
const EVALUATIONS: [(&str, u8); 9] =
    [("=", 10), ("∞", 13), ("⩲", 14), ("⩱", 15), ("±", 16), ("∓", 17), ("+-", 18), ("-+", 19), ("⯹", 44)];

/// The symbol for "±", "+-" and the like, after a move of White or Black.
pub(crate) fn evaluation_nag(evaluation: &str, white: bool) -> Option<u8> {
    let evaluation = evaluation.replace('–', "-");
    let nag = EVALUATIONS.iter().find(|(e, _)| *e == evaluation)?.1;
    // "with compensation" is the only one that depends on the side
    Some(if nag == 44 && !white { 45 } else { nag })
}

/// How a symbol of [`Game::nags`] is printed: 1 is "!", and 14 is "⩲".
pub fn sign_of(nag: u8) -> Option<&'static str> {
    let nag = if nag == 45 { 44 } else { nag };
    MARKS.iter().chain(&EVALUATIONS).find(|(_, n)| *n == nag).map(|(sign, _)| *sign)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a game without tags and writes it again.
    fn again(movetext: &str) -> String {
        let games = read(movetext).unwrap();
        assert_eq!(games.len(), 1);
        write(&games[0]).trim().to_owned()
    }

    #[test]
    fn what_is_written_is_what_was_read() {
        for text in [
            "*",
            "{Only text, with “quotes” and ♘.} *",
            "1. e4 e5 2. Nf3 $1 Nc6 *",
            "1. e4 {Best by test.} 1... e5 *",
            "1. e4 e5 (1... c5 2. Nf3 (2. c3) 2... d6) (1... e6) 2. Nf3 *",
            "{Intro} 1. e4 {after} {before} 1... e5 ({a)} 1... c5 $6 {sharp}) 2. Nf3 {end} *",
            "1. e4 e5 {one} (1... c5) 2. Nf3 ({so} 2. f4 exf4) 2... Nc6 *",
        ] {
            assert_eq!(again(text), text);
        }
    }

    #[test]
    fn other_spellings_are_understood() {
        assert_eq!(
            again("1.e4! e5 2.Nf3 Nc6 3.Bc4 Bc5 4.0-0 ; castles\n *"),
            "1. e4 $1 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. O-O {castles} *"
        );
    }

    #[test]
    fn a_black_start_gets_its_number() {
        let pgn = "[SetUp \"1\"]\n[FEN \"4k3/8/8/8/8/8/4P3/4K3 b - - 0 30\"]\n\n30... Kd7 31. e4 1-0\n";
        assert_eq!(write(&read(pgn).unwrap()[0]), pgn.replace("1-0", "*"));
    }

    #[test]
    fn tags_with_quotes_and_several_games() {
        let pgn = "[White \"The \\\"Monkey's Bum\\\"\"]\n[Result \"1-0\"]\n\n1. e4 1-0\n\n[White \"B\"]\n\n*\n";
        let games = read(pgn).unwrap();
        assert_eq!(games[0].tag("White"), Some("The \"Monkey's Bum\""));
        assert_eq!(write_all(&games), pgn);
    }

    #[test]
    fn a_brace_inside_a_comment_does_not_end_it() {
        let mut g = Game::new();
        *g.after_mut(Game::ROOT) = "a {b} c".to_owned();
        assert_eq!(write(&g), "\n{a (b) c} *\n");
    }

    #[test]
    fn mistakes_say_where_they_are() {
        let e = read("[White \"A\"]\n\n1. e4 e5\n2. Qf6 *").unwrap_err();
        assert_eq!((e.line, e.message.as_str()), (4, "move not possible: Qf6"));
        assert!(read("1. e4 {never closed").is_err());
        assert!(read("1. e4 ) *").is_err());
        assert!(read("(1. e4) *").is_err());
    }
}
