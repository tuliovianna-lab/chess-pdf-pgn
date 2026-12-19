//! Undoing the uneven spacing of the print. No letter and no move is ever changed.

use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::vocabulary::{LETTER, Vocabulary, is_word};
use crate::ocr::page::Line;

/// What is around a match.
struct Around<'a> {
    before: Option<char>,
    after: &'a str,
}

impl Around<'_> {
    fn next(&self) -> Option<char> {
        self.after.chars().next()
    }

    fn before_is_word_or(&self, others: &str) -> bool {
        self.before.is_some_and(|c| is_word(c) || others.contains(c))
    }
}

/// Replaces the matches for which `change` gives a text; the search goes on inside the other ones.
fn replace(text: String, pattern: &Regex, change: impl Fn(&Captures<'_>, &Around<'_>) -> Option<String>) -> String {
    let mut out = String::new();
    let (mut copied, mut at) = (0, 0);
    while let Some(found) = pattern.captures_at(&text, at) {
        let whole = found.get(0).expect("the whole match");
        let around = Around { before: text[..whole.start()].chars().next_back(), after: &text[whole.end()..] };
        if let Some(new) = change(&found, &around) {
            out += &text[copied..whole.start()];
            out += &new;
            copied = whole.end();
            at = whole.end();
        } else {
            at = whole.start() + whole.as_str().chars().next().map_or(1, char::len_utf8);
        }
    }
    if copied == 0 {
        return text;
    }
    out + &text[copied..]
}

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}

pattern!(SPLIT_NUMBER, r"([0-9]) ([0-9])");
pattern!(BLACK_MOVE, r"^\.\.\.[♔♕♖♗♘a-h0]");
pattern!(FALSE_ONE, r"[!|Il]([0-9]{1,2})");
pattern!(AFTER_FALSE_ONE, r"^(?:\.\.\.|\s)[♔♕♖♗♘a-h0O]");
pattern!(SPECK_IN_NUMBER, r"([0-9]{1,3})['’`‘]");
pattern!(MOVE_AHEAD, r"^\s?[♔♕♖♗♘]?[a-h]?x?[a-h][1-8]");
pattern!(LOOSE_DOTS, r"([0-9]{1,3}) \.\.\.");
pattern!(PIECE_OR_FILE, r"^[♔♕♖♗♘a-h0]");
pattern!(LOOSE_SIGN, r"(-|\+) (-|\+)");
pattern!(LOOSE_RANK, r"(\.\.\.[♔♕♖♗♘]?|[a-h]x|[♔♕♖♗♘]x?)([a-h]) ([1-8])");
pattern!(NOT_A_RANK, r"^(?:[0-9.]| ?[♔♕♖♗♘]|/)");
pattern!(LOOSE_FIGURINE, r"([♔♕♖♗♘]) ");
pattern!(SQUARE_AHEAD, r"^x?[a-h][1-8]");
pattern!(GLUED_SQUARE, r"([a-z]{2,})([a-h][1-8])");
pattern!(CAPTURE, r"^[a-h]x");
pattern!(PAIR, &format!("({LETTER}+) ({LETTER}+)"));

/// "3 8...♖e7", "15 ...♖d8", "rig ht", "upd4".
pub fn tidy(text: &str, vocabulary: &Vocabulary) -> String {
    let text = replace(text.to_owned(), &SPLIT_NUMBER, |m, a| {
        (!a.before_is_word_or(".") && BLACK_MOVE.is_match(a.after)).then(|| format!("{}{}", &m[1], &m[2]))
    });
    // "!1...axb5", "I6 b4": the 1 of a move number
    let text = replace(text, &FALSE_ONE, |m, a| {
        (!a.before_is_word_or("!?") && AFTER_FALSE_ONE.is_match(a.after)).then(|| format!("1{}", &m[1]))
    });
    // "20' ♕d1": a speck after the number
    let text = replace(text, &SPECK_IN_NUMBER, |m, a| {
        (!a.before_is_word_or(".") && MOVE_AHEAD.is_match(a.after)).then(|| m[1].to_owned())
    });
    let text = replace(text, &LOOSE_DOTS, |m, a| {
        (!a.before_is_word_or(".") && PIECE_OR_FILE.is_match(a.after)).then(|| format!("{}...", &m[1]))
    });
    // "♗h3- +"
    let text = replace(text, &LOOSE_SIGN, |m, a| {
        let ends = a.next().is_none_or(|c| c.is_whitespace() || ").,;:".contains(c));
        let follows = a.before.is_some_and(|c| ('1'..='8').contains(&c));
        (follows && ends).then(|| if m[1] == m[2] { m[0].to_owned() } else { format!("{}{}", &m[1], &m[2]) })
    });
    // "7...a 5"
    let text = replace(text, &LOOSE_RANK, |m, a| {
        let inside = CAPTURE.is_match(&m[1]) && a.before.is_some_and(is_word);
        (!inside && !NOT_A_RANK.is_match(a.after)).then(|| format!("{}{}{}", &m[1], &m[2], &m[3]))
    });
    // not after a promotion: "h8♕ a5"
    let text = replace(text, &LOOSE_FIGURINE, |m, a| {
        let promotion = a.before.is_some_and(|c| "18=♔♕♖♗♘".contains(c));
        (!promotion && SQUARE_AHEAD.is_match(a.after)).then(|| m[1].to_owned())
    });
    let text = join_broken_words(text, vocabulary);
    replace(text, &GLUED_SQUARE, |m, a| {
        let alone = !a.before_is_word_or("-") && !a.next().is_some_and(|c| is_word(c) || c == '-');
        (alone && vocabulary.count(&m[1]) > 2 && !CAPTURE.is_match(&m[1])).then(|| format!("{} {}", &m[1], &m[2]))
    })
}

/// "rig ht", when the book itself uses the joined word.
fn join_broken_words(mut text: String, vocabulary: &Vocabulary) -> String {
    let attached = |c: char| is_word(c) || c == '\'' || c == '-';
    let mut at = 0;
    while let Some((first, second)) = PAIR
        .captures_at(&text, at)
        .map(|m| (m.get(1).expect("first word").range(), m.get(2).expect("second word").range()))
    {
        if text[..first.start].chars().next_back().is_some_and(attached)
            || text[second.end..].chars().next().is_some_and(attached)
        {
            at = first.start + text[first].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let (a, b) = (text[first.clone()].to_lowercase(), text[second.clone()].to_lowercase());
        let joined = vocabulary.count(&format!("{a}{b}"));
        let (a, b) = (vocabulary.count(&a), vocabulary.count(&b));
        if joined > 2 && a.min(b) < 2 && a.max(b) < joined {
            text.replace_range(first.end..second.start, "");
            at = first.start;
        } else {
            at = second.start; // every word is tried with the next one
        }
    }
    text
}

pattern!(SPECK, r"(?:^|[\s(])[0-9]{1,3}(?:\.{1,3})?( ?[⁰¹²³⁴⁵⁶⁷⁸⁹±∓⩲⩱⯹])$");

/// A speck in the margin after a move number is read as a sign ("21 ⩱", "20⁴"), but no sign can come before the move.
pub fn without_speck(line: &Line) -> Line {
    let mut line = line.clone();
    let Some(start) = SPECK.captures(&line.text).and_then(|m| m.get(1)).map(|m| m.start()) else { return line };
    line.text.truncate(start);
    if let Some(last) = line.words.last_mut() {
        last.text.pop();
        if last.text.is_empty() {
            line.words.pop();
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::super::vocabulary::tests::book;
    use super::*;

    #[test]
    fn uneven_spacing_is_undone() {
        let words = book(&[("right", 9), ("rig", 1), ("ht", 1), ("up", 5), ("a", 50), ("part", 9), ("apart", 4)]);
        for (printed, expected) in [
            ("the rig ht move 15 ...♖d8 eyeing upd4", "the right move 15...♖d8 eyeing up d4"),
            ("3 8...♖e7", "38...♖e7"),
            ("7...a 5 8 ♘ f6 exf 6!", "7...a5 8 ♘f6 exf6!"),
            ("h8♕ a5 ...a 5 ♘f3 ♗e 4.d4", "h8♕ a5 ...a 5 ♘f3 ♗e 4.d4"),
            ("a part of 12 exd5 axb4", "a part of 12 exd5 axb4"),
            ("22...♗f5- +) 23", "22...♗f5-+) 23"),
        ] {
            assert_eq!(tidy(printed, &words), expected);
        }
    }

    #[test]
    fn one_read_as_a_sign_or_a_letter() {
        for (printed, expected) in [
            ("After !1...axb5 and f5 I6 b4 or I1...a5", "After 11...axb5 and f5 16 b4 or 11...a5"),
            ("19 ♖d3 ♕b4 20' ♕d1 ♖c8", "19 ♖d3 ♕b4 20 ♕d1 ♖c8"),
            ("Il est fini. I e4 is mine. 12 e5! 13 f4", "Il est fini. I e4 is mine. 12 e5! 13 f4"),
        ] {
            assert_eq!(tidy(printed, &Vocabulary::default()), expected);
        }
    }
}
