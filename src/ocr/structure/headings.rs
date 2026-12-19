//! Titles, running heads and the margins of the columns.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use super::style::{LARGE, Style};
use super::vocabulary::is_letter;
use crate::ocr::page::{Item, Line, Page};

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}

pattern!(LABEL, r"^[A-Z][0-9]{0,4}[:)] ");
pattern!(MOVE, r"(?:^|[ (.…])(?:[♔♕♖♗♘KQRBNDTCR]?[a-h]?[1-8]?x?[a-h][1-8]|0-0)");
pattern!(ENDS_WITH_PAGE, r" [0-9]{1,3}$");
// letters that look like digits are common in page numbers set in italics
pattern!(
    PAGE_NUMBER,
    r"^(?:[^\p{Alphabetic}\p{N}_]*(?:[0-9]{1,4}|[ivxl]{1,7})[^\p{Alphabetic}\p{N}_]*|[0-9][0-9ZSIlO]|[ZSIlO][0-9])$"
);
pattern!(NUMBERED_HEAD, r"^(?:[0-9]{1,3} [^0-9]|.*[^0-9] [0-9]{1,3}$)");
pattern!(SQUARE, r"[a-h][1-8]");

/// The name of a variation: "B21: 9 ♘e2".
pub fn is_label(text: &str) -> bool {
    LABEL.is_match(text)
}

/// What repeats in a running head: its letters.
fn key(text: &str) -> String {
    text.chars().filter(|&c| is_letter(c)).collect::<String>().to_lowercase()
}

/// Headers, footers and page numbers: the lines at the edge of the page that repeat or are just a number.
///
/// The result has, for each page, the indices of such lines.
pub fn running_heads(pages: &[Page], style: &Style) -> Vec<HashSet<usize>> {
    let margin = 1.6 * style.leading;
    let tops: Vec<f64> =
        pages.iter().map(|p| f64::from(p.items.iter().map(|i| i.area()[1]).min().unwrap_or(0)) + margin).collect();
    let mut edge: Vec<(usize, usize, &Line)> = Vec::new();
    for (n, page) in pages.iter().enumerate() {
        let bottom = f64::from(page.items.iter().map(|i| i.area()[3]).max().unwrap_or(0)) - margin;
        let at_edge = |l: &Line| f64::from(l.area[3]) < tops[n] || f64::from(l.area[1]) > bottom;
        edge.extend(page.lines().enumerate().filter(|(_, l)| at_edge(l)).map(|(i, l)| (n, i, l)));
    }
    // only at the top: the last line of a paragraph ("in the game.") also repeats at the foot of the page
    let at_top = |n: usize, line: &Line| f64::from(line.area[3]) < tops[n];
    let seen: HashSet<(usize, String)> =
        edge.iter().filter(|(n, _, l)| at_top(*n, l)).map(|(n, _, l)| (*n, key(&l.text))).collect();
    let mut repeated: HashMap<&str, usize> = HashMap::new();
    for (_, k) in seen.iter().filter(|(_, k)| !k.is_empty()) {
        *repeated.entry(k).or_default() += 1;
    }
    let enough = if pages.len() < 30 { 2 } else { 3 };
    let repeats = |line: &Line| repeated.get(key(&line.text).as_str()).is_some_and(|&n| n >= enough);

    let mut out = vec![HashSet::new(); pages.len()];
    for &(n, i, line) in &edge {
        let numbered = || {
            n > 0
                && NUMBERED_HEAD.is_match(&line.text)
                && f64::from(line.area[1]) < f64::from(pages[n].height) * 0.15
                && !SQUARE.is_match(&line.text)
                && f64::from(gap(&pages[n], line)) > 0.6 * style.leading
        };
        if PAGE_NUMBER.is_match(&line.text) || at_top(n, line) && repeats(line) || numbered() {
            out[n].insert(i);
        }
    }
    out
}

/// White space above or below a line, the smaller one.
fn gap(page: &Page, line: &Line) -> i32 {
    let a = line.area;
    let others = page.items.iter().filter(|o| !o.line().is_some_and(|l| std::ptr::eq(l, line)));
    let beside = others.map(Item::area).filter(|b| b[2].min(a[2]) > b[0].max(a[0]));
    beside.map(|b| (b[1] - a[3]).max(a[1] - b[3])).min().unwrap_or(9999)
}

/// Left and right edge of the column of each line of a page.
pub fn margins(lines: &[&Line], style: &Style) -> Vec<(i32, i32)> {
    let edges = |line: &&Line| {
        let a = line.area;
        let widest = 1.25 * f64::from(a[2] - a[0]).max(style.width);
        let (mut lefts, mut rights): (Vec<i32>, Vec<i32>) = lines
            .iter()
            .map(|m| m.area)
            .filter(|b| {
                let shared = f64::from(a[2].min(b[2]) - a[0].max(b[0]));
                shared > 0.5 * f64::from((a[2] - a[0]).min(b[2] - b[0])) && f64::from(b[2] - b[0]) < widest
            })
            .map(|b| (b[0], b[2]))
            .unzip();
        if lefts.is_empty() {
            return (a[0], a[2]);
        }
        lefts.sort_unstable();
        rights.sort_unstable();
        // an edge is where enough of the lines begin, not the odd line that sticks out
        (lefts[lefts.len() / 8], rights[rights.len() - 1 - rights.len() / 8])
    };
    lines.iter().map(edges).collect()
}

/// A line with what surrounds it, to tell whether it is a title.
#[derive(Clone, Copy, Debug)]
pub struct Placed<'a> {
    pub line: &'a Line,
    /// Edges of its column.
    pub margins: (i32, i32),
    /// Distance from the line above it.
    pub above: f64,
    /// Distance to the line below it.
    pub below: f64,
    pub bolds: &'a [bool],
}

impl Placed<'_> {
    pub fn column(&self) -> f64 {
        f64::from(self.margins.1 - self.margins.0)
    }

    fn width(&self) -> f64 {
        f64::from(self.line.area[2] - self.line.area[0])
    }

    pub fn is_centred(&self, style: &Style) -> bool {
        let (before, after) = (self.line.area[0] - self.margins.0, self.margins.1 - self.line.area[2]);
        f64::from((before - after).abs()) < 0.06 * self.column() && f64::from(before) > 1.5 * style.size
    }

    fn all_bold(&self) -> bool {
        !self.bolds.is_empty() && self.bolds.iter().all(|&b| b)
    }

    fn is_heading(&self, style: &Style) -> bool {
        let (line, text) = (self.line, self.line.text.as_str());
        if is_label(text) && self.all_bold() {
            return !ENDS_WITH_PAGE.is_match(text); // with a page number, it is a list of variations
        }
        let letters = text.chars().filter(|c| c.is_alphabetic()).count();
        if letters < 3 || text.starts_with(char::is_lowercase) || text.ends_with([',', ';']) {
            return false;
        }
        let height = f64::from(line.area[3] - line.area[1]);
        if line.size > LARGE * style.size && letters > 4 && height > 1.1 * style.size {
            return !MOVE.is_match(text);
        }
        let moves = MOVE.find_iter(text).count() as f64 > 0.34 * line.words.len() as f64;
        let short = self.width() < 0.8 * self.column();
        let alone = self.above > 1.25 * style.leading || self.below > 1.25 * style.leading;
        self.all_bold() && !moves && short && (self.is_centred(style) || alone)
    }
}

/// Which of the lines of a page are headings.
pub fn titles(lines: &[Placed<'_>], style: &Style) -> Vec<bool> {
    let mut out: Vec<bool> = lines.iter().map(|l| l.is_heading(style)).collect();
    let pairs = lines.len().saturating_sub(1);
    // centred lines that go with one: "Game 2" above the players, the event below
    for _ in 0..2 {
        for (a, b) in (0..pairs).map(|i| (i, i + 1)).chain((0..pairs).map(|i| (i + 1, i))) {
            let step = f64::from((lines[a].line.area[3] - lines[b].line.area[3]).abs());
            if out[a]
                && !out[b]
                && lines[a].is_centred(style)
                && lines[b].is_centred(style)
                && step > 0.0
                && step < 2.2 * style.leading
                && !MOVE.is_match(&lines[b].line.text)
                && lines[b].width() < 0.8 * lines[b].column()
            {
                out[b] = true;
            }
        }
    }
    out
}
