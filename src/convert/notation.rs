//! Finds chess moves in running text: "12...♘f6!?", "9 gxh7+ ♔xh7", "0-0".

use std::ops::Range;

/// A move found in a text. Nothing here knows whether it is legal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Move number, printed or counted from the last printed one.
    pub number: u16,
    pub black: bool,
    /// Whether the number is printed before this very move.
    pub numbered: bool,
    /// The move with letters for the pieces, without check or other signs: "Nxf6", "O-O", "e8=Q".
    pub san: String,
    /// "!", "?", "!?" and the like, or nothing.
    pub marks: String,
    /// "±", "+-" and the like, or nothing.
    pub evaluation: &'static str,
    /// Where it is in the text, in bytes, with number and signs.
    pub range: Range<usize>,
}

/// A move as it is written, before counting: the number and the side are there only when printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub number: Option<(u16, bool)>,
    pub san: String,
    pub marks: String,
    pub evaluation: &'static str,
    pub range: Range<usize>,
}

impl Found {
    /// A written move, with its place in the count.
    pub fn new(turn: u32, written: Written) -> Self {
        let Written { number, san, marks, evaluation, range } = written;
        Self { number: 0, black: false, numbered: number.is_some(), san, marks, evaluation, range }.with_turn(turn)
    }

    /// The same move in another place of the count.
    #[must_use]
    pub fn with_turn(mut self, turn: u32) -> Self {
        self.number = u16::try_from(turn / 2).unwrap_or(u16::MAX);
        self.black = turn % 2 == 1;
        self
    }

    /// Half moves since the start of the count: grows by one at each move of a line.
    pub fn turn(&self) -> u32 {
        u32::from(self.number) * 2 + u32::from(self.black)
    }
}

/// The letter of a piece, drawn or written. Pawns have none.
pub fn piece_letter(c: char) -> Option<char> {
    Some(match c {
        '♔' | '♚' | 'K' => 'K',
        '♕' | '♛' | 'Q' => 'Q',
        '♖' | '♜' | 'R' => 'R',
        '♗' | '♝' | 'B' => 'B',
        '♘' | '♞' | 'N' => 'N',
        _ => return None,
    })
}

/// The text with letters in the place of the drawn pieces.
pub fn with_letters(text: &str) -> String {
    text.chars().map(|c| piece_letter(c).unwrap_or(c)).collect()
}

/// All the moves of a text whose number is known. A move without a number continues the count of the one before it;
/// before the first number, moves are ignored.
pub fn moves(text: &str) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for written in written(text) {
        let turn = match written.number {
            Some((number, black)) => Some(u32::from(number) * 2 + u32::from(black)),
            None => found.last().map(|last| last.turn() + 1),
        };
        found.extend(turn.map(|turn| Found::new(turn, written)));
    }
    found
}

/// A move without the signs that books leave out: "Nf6" for "Nxf6+".
pub fn bare(san: &str) -> String {
    san.replace(['x', '+', '#', '='], "")
}

/// Everything in a text that is written as a move.
pub fn written(text: &str) -> Vec<Written> {
    let mut found = Vec::new();
    let mut at = 0;
    let mut previous = None;
    while let Some(c) = text[at..].chars().next() {
        if let Some(read) = Scan::new(&text[at..]).numbered_move(previous) {
            let mut after = Scan::new(&text[at + read.length..]);
            let evaluation = after.evaluation();
            // in "♖d1-" or "e4=x" the sign is something else
            let alone = !after.rest.starts_with(|c: char| c == '-' || c.is_alphanumeric());
            let evaluation = evaluation.filter(|_| alone).unwrap_or_default();
            let end = at + read.length + if evaluation.is_empty() { 0 } else { after.taken };
            found.push(Written { number: read.number, san: read.san, marks: read.marks, evaluation, range: at..end });
            previous = text[..end].chars().next_back().filter(|_| !text[end..].starts_with("0-0"));
            at = end;
        } else {
            previous = Some(c);
            at += c.len_utf8();
        }
    }
    found
}

/// Whether the text begins with a move. With `numbered`, its number must be printed.
pub fn starts_with_move(text: &str, numbered: bool) -> bool {
    Scan::new(text).numbered_move(None).is_some_and(|m| !numbered || m.number.is_some())
}

/// Whether the text has moves and nothing else: at most numbers, evaluations and the result of the game.
pub fn only_moves(text: &str) -> bool {
    let mut scan = Scan::new(text);
    let mut any = false;
    loop {
        let rest = scan.rest.trim_start_matches(|c: char| c.is_whitespace() || ".,;".contains(c));
        scan.skip(scan.rest.len() - rest.len());
        if scan.rest.is_empty() {
            return any && text.contains(|c: char| c.is_ascii_digit());
        }
        if let Some(result) = RESULTS.iter().find(|r| scan.rest.starts_with(**r)) {
            scan.skip(result.len());
        } else if let Some(read) = Scan::new(scan.rest).numbered_move(None) {
            scan.skip(read.length);
            scan.evaluation();
            any = true;
        } else {
            return false;
        }
    }
}

/// How books print the result of a game.
pub const RESULTS: [&str; 4] = ["1-0", "0-1", "½-½", "1/2-1/2"];

/// A label before a move, as in "B21: 9 ♘e2": the label and where the move starts.
pub fn label(text: &str) -> Option<(&str, usize)> {
    let after = text.strip_prefix(|c: char| c.is_ascii_uppercase())?.trim_start_matches(|c: char| c.is_ascii_digit());
    let label = &text[..text.len() - after.len()];
    let rest = after.strip_prefix([':', ')'])?;
    let at = text.len() - rest.trim_start().len();
    (label.len() <= 7 && rest.starts_with(char::is_whitespace) && starts_with_move(&text[at..], true))
        .then_some((label, at))
}

/// The letter that opens a variation, as in "a)" or "b21)": the letter and where the text after it starts.
pub fn letter(text: &str) -> Option<(&str, usize)> {
    let start = text.trim_start();
    let after = start.strip_prefix(|c: char| c.is_ascii_lowercase())?.trim_start_matches(|c: char| c.is_ascii_digit());
    let letter = &start[..start.len() - after.len()];
    let rest = after.strip_prefix(')')?;
    (letter.len() <= 6).then(|| (letter, text.len() - rest.trim_start().len()))
}

/// Whether there is a word, and not only numbers, signs and abbreviations.
pub fn has_word(text: &str) -> bool {
    text.split(|c: char| !c.is_alphabetic()).any(|w| w.chars().count() >= 3)
}

/// Whether the name of a square appears anywhere.
pub fn has_square(text: &str) -> bool {
    text.as_bytes().windows(2).any(|w| matches!(w, [b'a'..=b'h', b'1'..=b'8']))
}

struct ReadMove {
    number: Option<(u16, bool)>,
    san: String,
    marks: String,
    length: usize,
}

/// Reads a piece of text from left to right. Copied to try a reading, and dropped when it fails.
#[derive(Clone, Copy)]
struct Scan<'a> {
    rest: &'a str,
    taken: usize,
}

impl<'a> Scan<'a> {
    fn new(rest: &'a str) -> Self {
        Self { rest, taken: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn skip(&mut self, bytes: usize) {
        self.rest = &self.rest[bytes..];
        self.taken += bytes;
    }

    /// Takes the next character if it is the wanted kind.
    fn take(&mut self, wanted: impl Fn(char) -> bool) -> Option<char> {
        let c = self.peek().filter(|&c| wanted(c))?;
        self.skip(c.len_utf8());
        Some(c)
    }

    /// A move at the very start of the text, with or without its number. `previous` is the character before it.
    fn numbered_move(mut self, previous: Option<char>) -> Option<ReadMove> {
        let inside_word = previous.is_some_and(char::is_alphanumeric);
        let mut number = None;
        if !inside_word {
            let mut after = self;
            if let Some(n) = after.number() {
                // "0-0" starts with a digit that is not a number
                if after.clone().san().is_some() {
                    (self, number) = (after, Some(n));
                }
            }
        }
        // a drawn piece never belongs to a word; a letter may
        if number.is_none() && inside_word && self.peek().is_some_and(|c| c.is_ascii()) {
            return None;
        }
        let san = self.san()?;
        // "♖d7+-" is winning, and not a check
        let winning = self.rest.strip_prefix('+').and_then(|r| r.strip_prefix(['-', '–']));
        if winning.is_none_or(|r| r.starts_with('+')) {
            self.take(|c| matches!(c, '+' | '#' | '†'));
        }
        // "dxe5 ?!"
        if let Some(after) = self.rest.strip_prefix(' ') {
            let end = after.trim_start_matches(['!', '?']);
            if (1..=2).contains(&(after.len() - end.len())) && !end.starts_with(char::is_alphanumeric) {
                self.skip(1);
            }
        }
        let mut marks = String::new();
        while marks.len() < 2
            && let Some(c) = self.take(|c| matches!(c, '!' | '?'))
        {
            marks.push(c);
        }
        // "?I" is "?!" misread
        if marks.len() == 1 && self.rest.starts_with(['I', 'l']) && !self.rest[1..].starts_with(char::is_alphanumeric) {
            self.skip(1);
            marks.push('!');
        }
        Some(ReadMove { number, san, marks, length: self.taken })
    }

    /// "12 ", "12. ", "12..." or "12…", with the side that moves. Two dots or more are enough for Black.
    fn number(&mut self) -> Option<(u16, bool)> {
        let mut digits = self.rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(self.rest.len());
        // "90-0" is "9 0-0" with the space lost; nobody castles before move 4
        let glued = digits > 1 && self.rest[digits - 1..].starts_with("0-0");
        if glued {
            digits -= 1;
        }
        if digits > 3 {
            return None;
        }
        let n: u16 = self.rest[..digits].parse().ok()?;
        if n == 0 || (glued && n < 4) {
            return None;
        }
        self.skip(digits);
        self.take(char::is_whitespace);
        let dots = self.rest.len() - self.rest.trim_start_matches('.').len();
        self.skip(dots);
        let mut black = dots > 1 || (dots == 0 && self.take(|c| c == '…').is_some());
        self.take(char::is_whitespace);
        // "8. ...♘f6"
        if dots == 1 && self.rest.starts_with("...") {
            self.skip(3);
            self.take(char::is_whitespace);
            black = true;
        }
        Some((n, black))
    }

    /// "±", "+-" and the like, after a move.
    fn evaluation(&mut self) -> Option<&'static str> {
        let rest = self.rest.strip_prefix(' ').unwrap_or(self.rest);
        let signs = ["+-", "+–", "-+", "–+", "⩲", "⩱", "±", "∓", "=", "∞", "⯹"];
        let sign = signs.into_iter().find(|s| rest.starts_with(s))?;
        self.skip(self.rest.len() - rest.len() + sign.len());
        Some(sign)
    }

    /// The move itself, which must not run into a letter or digit.
    fn san(&mut self) -> Option<String> {
        for read in [Self::castling, Self::piece_move, Self::pawn_move] {
            let mut after = *self;
            if let Some(san) = read(&mut after) {
                *self = after;
                return Some(san);
            }
        }
        None
    }

    /// Whether the word ends here.
    fn ends(&self) -> bool {
        !self.peek().is_some_and(char::is_alphanumeric)
    }

    fn castling(&mut self) -> Option<String> {
        let side = |s: &mut Self| s.take(|c| matches!(c, 'O' | '0'));
        side(self)?;
        self.take(|c| c == '-')?;
        side(self)?;
        let mut long = *self;
        if long.take(|c| c == '-').is_some() && side(&mut long).is_some() && long.ends() {
            *self = long;
            return Some("O-O-O".to_owned());
        }
        // "0-00-0": both castle, and the space is lost
        (self.ends() || self.rest.starts_with("0-0")).then(|| "O-O".to_owned())
    }

    fn piece_move(&mut self) -> Option<String> {
        let piece = piece_letter(self.take(|c| piece_letter(c).is_some())?)?;
        // what follows is at most "a1xb2": the last two characters are the square where the piece goes
        let end = self.rest.find(|c| !matches!(c, 'a'..='h' | '1'..='8' | 'x')).unwrap_or(self.rest.len());
        let body = &self.rest[..end];
        let b = body.as_bytes();
        let n = b.len();
        if !(2..=5).contains(&n) || !is_square(&b[n - 2..]) {
            return None;
        }
        let from = body[..n - 2].strip_suffix('x').unwrap_or(&body[..n - 2]);
        let origin = match from.as_bytes() {
            [] => true,
            [one] => *one != b'x',
            two => is_square(two),
        };
        self.skip(n);
        (origin && self.ends()).then(|| format!("{piece}{body}"))
    }

    fn pawn_move(&mut self) -> Option<String> {
        let mut san = String::from(self.take(is_file)?);
        if self.take(|c| c == 'x').is_some() {
            san.push('x');
            san.push(self.take(is_file)?);
        }
        san.push(self.take(is_rank)?);
        let mut promoted = *self;
        promoted.take(|c| c == '=');
        if let Some(piece) = promoted.take(|c| piece_letter(c).is_some_and(|p| p != 'K')).and_then(piece_letter)
            && promoted.ends()
        {
            *self = promoted;
            san.push('=');
            san.push(piece);
            return Some(san);
        }
        if let Some(piece) = self.promotion_apart(&san) {
            san.push('=');
            san.push(piece);
        }
        self.ends().then_some(san)
    }

    /// The piece of "62 g8 ♕ ♕c2+", with a space before it. In "62 g8 ♕c2+", the piece makes the next move.
    fn promotion_apart(&mut self, san: &str) -> Option<char> {
        let mut after = *self;
        after.take(|c| c == ' ')?;
        let piece = after.take(|c| piece_letter(c).is_some_and(|p| p != 'K')).and_then(piece_letter)?;
        let alone = after.rest.is_empty() || after.rest.starts_with([' ', '+', '#', '!', '?', ',', '.', ')']);
        (san.ends_with(['1', '8']) && alone).then(|| {
            *self = after;
            piece
        })
    }
}

fn is_file(c: char) -> bool {
    ('a'..='h').contains(&c)
}

fn is_rank(c: char) -> bool {
    ('1'..='8').contains(&c)
}

fn is_square(b: &[u8]) -> bool {
    matches!(b, [f, r] if is_file(char::from(*f)) && is_rank(char::from(*r)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "8b Kxf7 !" for each move: number, side, move and marks.
    fn list(text: &str) -> Vec<String> {
        let side = |f: &Found| if f.black { 'b' } else { 'w' };
        moves(text).iter().map(|f| format!("{}{} {} {}", f.number, side(f), f.san, f.marks).trim().to_owned()).collect()
    }

    #[test]
    fn numbers_and_sides() {
        assert_eq!(list("8...♔xg7 9 ♔g2 ♘c6"), ["8b Kxg7", "9w Kg2", "9b Nc6"]);
        assert_eq!(list("1.e4 e5 2. Nf3 Nc6 3 Bb5"), ["1w e4", "1b e5", "2w Nf3", "2b Nc6", "3w Bb5"]);
        assert_eq!(list("12… ♕a5 and 12 ... ♕b6"), ["12b Qa5", "12b Qb6"]);
        assert_eq!(list("13♘f3"), ["13w Nf3"]);
        assert_eq!(list("16....♘c4 17 .... e5"), ["16b Nc4", "17b e5"]);
        assert_eq!(list("8. ...exd4 9.e5"), ["8b exd4", "9w e5"]);
    }

    #[test]
    fn signs() {
        assert_eq!(
            list("6 dxe6!? ♗xe6 7 ♕h5+! g6? 8 ♕xe5#"),
            ["6w dxe6 !?", "6b Bxe6", "7w Qh5 !", "7b g6 ?", "8w Qxe5"]
        );
        assert_eq!(list("27 ♖xd5?I ♕c3!, I think"), ["27w Rxd5 ?!", "27b Qc3 !"]);
    }

    #[test]
    fn evaluations() {
        let list: Vec<_> =
            written("12 ♖d7+- ♕a5+ ⩲ 13 ♖d1-+ ♖xe5= 14 a4 -").into_iter().map(|w| w.evaluation).collect();
        assert_eq!(list, ["+-", "⩲", "-+", "=", ""]);
    }

    #[test]
    fn all_kinds_of_moves() {
        assert_eq!(
            list("9 0-0-0 O-O 10 ♘1d2 ♖axd8 11 ♕h4xe1 ♘gf3"),
            ["9w O-O-O", "9b O-O", "10w N1d2", "10b Raxd8", "11w Qh4xe1", "11b Ngf3"]
        );
        assert_eq!(list("40 e8♕ fxg1=N 41 b8=Q"), ["40w e8=Q", "40b fxg1=N", "41w b8=Q"]);
        assert_eq!(list("62 g8 ♕ ♕c2+ 63 a8 ♕c3"), ["62w g8=Q", "62b Qc2", "63w a8", "63b Qc3"]);
    }

    #[test]
    fn marks_after_a_space() {
        let found = moves("7 dxe5 ?! ♕xd1+ 8 ♔xd1 (what?!)");
        assert_eq!((found.len(), found[0].marks.as_str(), found[2].marks.as_str()), (3, "?!", ""));
    }

    #[test]
    fn castling_glued_to_its_number() {
        assert_eq!(list("9 0-00-0 ♗e7"), ["9w O-O", "9b O-O", "10w Be7"]);
        assert_eq!(list("9 d4 e6 100-0 ♗e7"), ["9w d4", "9b e6", "10w O-O", "10b Be7"]);
        assert!(list("a 10-0 victory").is_empty());
    }

    #[test]
    fn no_number_no_move() {
        assert!(list("The move ♘f3 is good, and so is e4.").is_empty());
        assert_eq!(list("After 5 ♘f3 Black plays d6."), ["5w Nf3", "5b d6"]);
    }

    #[test]
    fn words_and_results_are_not_moves() {
        assert!(list("5 games, 1-0, ECO code e4x, B22, 1984 e4").is_empty());
        assert_eq!(list("3 d4 grade4 Re4d exd5"), ["3w d4", "3b exd5"]);
        assert!(list("3 ♘xx4 ♘a9 ♘abc3").is_empty());
    }

    #[test]
    fn the_place_counts_bytes() {
        let text = "é melhor 12...♘f6!, claro";
        let found = &moves(text)[0];
        assert_eq!(&text[found.range.clone()], "12...♘f6!");
        assert_eq!((found.turn(), found.numbered), (25, true));
    }

    #[test]
    fn lines_with_moves_only() {
        for yes in ["12 ♘f3 ♗g4", "8...♔xg7!? 9 ♔g2 ±", "40 ♕h7+ 1-0", "12 0-0-0, ♘d7 +-", "16. ...♘c4."]
        {
            assert!(only_moves(yes), "{yes}");
        }
        for no in ["", "1-0", "O-O", "12", "12 ♘f3 wins", "Or 12 ♘f3", "a) 12 ♘f3"] {
            assert!(!only_moves(no), "{no}");
        }
    }

    #[test]
    fn labels_and_letters() {
        assert_eq!(label("B21: 9 ♘e2 b5"), Some(("B21", 5)));
        assert_eq!(label("A) 7...d5"), Some(("A", 3)));
        assert!(label("Game: 8 ♘c3").is_none() && label("B: ♘c3").is_none() && label("B21:8 ♘c3").is_none());
        assert_eq!(letter(" b21) 8 ♘c3"), Some(("b21", 6)));
        assert!(letter("B) 8 ♘c3").is_none() && letter("(a) 8 ♘c3").is_none());
    }

    #[test]
    fn pieces_become_letters() {
        assert_eq!(with_letters("♔♛♖♝♘ é"), "KQRBN é");
    }
}
