//! The words of the book, and joining the ones cut at the end of a line.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

/// A letter; the raised digits of footnotes count as letters.
pub const LETTER: &str = r"[\p{Alphabetic}\p{No}\p{Nl}]";

pub fn is_letter(c: char) -> bool {
    c.is_alphanumeric() && !c.is_ascii_digit()
}

pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// How many times the book uses each word, in lower case.
#[derive(Clone, Debug, Default)]
pub struct Vocabulary {
    count: HashMap<String, usize>,
    total: usize,
}

static HYPHENATED: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!("{LETTER}+(?:-{LETTER}+)*")).unwrap());
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!("{LETTER}+")).unwrap());
/// What is left of a word cut after a shorter word: "hope-/ful", "plan-/ning", "back-/ward".
static SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:[a-z]{0,2}(?:ings?|ed|e?rs?|est|ly)$|(?:ful|less|ness|ment|ling|dom|ward|hood|ship|able|ible|ation|atic",
        r"|ary|rary|ise|ize|body|guard|water|wood))"
    ))
    .unwrap()
});

/// The first half of a word cut at the end of a line, without its hyphen.
fn cut_word(line: &str) -> Option<&str> {
    let body = line.strip_suffix('-')?;
    let start = body.char_indices().rev().take_while(|&(_, c)| is_letter(c)).last()?.0;
    Some(&body[start..])
}

impl Vocabulary {
    /// The words of the lines, with compounds whole and without the first half of the words cut at the end.
    pub fn of_lines<'a>(lines: impl Iterator<Item = &'a str>) -> Self {
        let mut out = Self::default();
        for line in lines {
            let end = cut_word(line).map_or(line.len(), |word| line.len() - 1 - word.len());
            out.add(&HYPHENATED, &line[..end]);
        }
        out
    }

    /// The words of finished text.
    pub fn of_text<'a>(texts: impl Iterator<Item = &'a str>) -> Self {
        let mut out = Self::default();
        for text in texts {
            out.add(&WORD, text);
        }
        out
    }

    fn add(&mut self, words: &Regex, text: &str) {
        for word in words.find_iter(text) {
            *self.count.entry(word.as_str().to_lowercase()).or_default() += 1;
            self.total += 1;
        }
    }

    pub fn count(&self, word: &str) -> usize {
        self.count.get(word).copied().unwrap_or(0)
    }

    /// Whether a hyphen at the end of a line belongs to the word: "high-/calibre", but not "high-/lighted" nor
    /// "hope-/ful".
    ///
    /// Only for English, and only when the book never prints the joined word: the first half is a word that the book
    /// uses by itself, and the second one is not a suffix.
    fn is_compound(&self, a: &str, b: &str) -> bool {
        let english = self.count("the") as f64 > 0.02 * self.total as f64;
        english
            && self.count(&format!("{a}{b}")) == 0
            && self.count(a) > 1
            && a.chars().count() > 3
            && b.chars().count() > 3
            && !SUFFIX.is_match(b)
    }

    /// Joins two consecutive lines: what is left of the first and what goes between them.
    pub fn join<'a>(&self, left: &'a str, right: &str) -> (&'a str, &'static str) {
        let next = right.chars().next();
        if let Some(a) = cut_word(left)
            && next.is_some_and(|c| is_letter(c) && c.is_lowercase())
        {
            let a = a.to_lowercase();
            let b: String = right.chars().take_while(|&c| is_letter(c)).collect::<String>().to_lowercase();
            if self.count(&format!("{a}-{b}")) > self.count(&format!("{a}{b}")) || self.is_compound(&a, &b) {
                return (left, "");
            }
            return (&left[..left.len() - 1], "");
        }
        // castling, a result or two names cut at the end of the line
        let cut = left.strip_suffix('-').and_then(|body| body.chars().next_back()).is_some_and(is_word);
        (left, if cut && next.is_some_and(char::is_alphanumeric) { "" } else { " " })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn book(words: &[(&str, usize)]) -> Vocabulary {
        let count: HashMap<String, usize> = words.iter().map(|&(w, n)| (w.to_owned(), n)).collect();
        Vocabulary { total: count.values().sum(), count }
    }

    #[test]
    fn line_end_hyphens() {
        let words = [
            ("the", 30),
            ("high", 9),
            ("three", 10),
            ("pawn", 40),
            ("hope", 15),
            ("year", 4),
            ("best", 60),
            ("dark-squared", 2),
            ("darksquared", 1),
        ];
        let english = book(&words);
        assert_eq!(english.join("a high-", "calibre game"), ("a high-", "")); // the book never prints "highcalibre"
        assert_eq!(english.join("the dark-", "squared bishop"), ("the dark-", ""));
        assert_eq!(english.join("he was hope-", "ful of a draw"), ("he was hope", "")); // a suffix
        assert_eq!(english.join("this se-", "quence"), ("this se", ""));
        let joined = book(&[&words[..], &[("highlighted", 1)]].concat());
        assert_eq!(joined.join("a high-", "lighted move"), ("a high", ""));
        let german = book(&[("hoch", 5), ("der", 50)]);
        assert_eq!(german.join("ein hoch-", "wertiger Zug"), ("ein hoch", "")); // only for English
        assert_eq!(english.join("after 0-", "0 White"), ("after 0-", ""));
        assert_eq!(english.join("the pawn", "is lost"), ("the pawn", " "));
    }
}
