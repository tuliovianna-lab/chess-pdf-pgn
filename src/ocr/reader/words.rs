//! From the scores of the network to words with their place and the weight of their strokes.

use super::alphabet::FIGURINES;
use super::network::best;
use crate::ocr::imaging::Gray;
use crate::ocr::page::{Area, Word};
use crate::ocr::structure::median;

/// Signs whose thickness says nothing about the weight of the font. The figurines are always heavy.
const UNWEIGHED: &str = " .,:;'\"-–—=+±∓∞⩲⩱⯹→↑⇆□△⌓⊙⊕†#✓•";

/// Capitals, digits and letters that are as tall as them.
fn is_tall(c: char) -> bool {
    c.is_ascii_digit() || c.is_ascii_uppercase() && c != 'Q' || "bdhkl".contains(c)
}

/// The text of a line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spelling {
    /// The characters.
    pub text: String,
    /// In which answer of the network each one is.
    pub steps: Vec<usize>,
    /// The one of the worst character, from 0 to 1.
    pub confidence: f64,
}

/// Reads the scores of a line: the same character in a row counts once, and the first one of each list means nothing.
pub fn spell(scores: &[f32], characters: &[char]) -> Spelling {
    let mut out = Spelling { confidence: 1.0, ..Spelling::default() };
    let mut last = 0;
    for (step, scores) in scores.chunks_exact(characters.len() + 1).enumerate() {
        let (at, probability) = best(scores);
        if at != 0 && at != last {
            out.text.push(characters[at - 1]);
            out.steps.push(step);
            out.confidence = out.confidence.min(probability);
        }
        last = at;
    }
    if out.steps.is_empty() {
        out.confidence = 0.0;
    }
    out
}

/// For each column of a line: its ink and the length of the outlines that cross it.
struct Strokes {
    width: usize,
    /// From 0 for white to 1 for black, with two white pixels around.
    dark: Vec<f32>,
    ink: Vec<f64>,
    edge: Vec<f64>,
}

impl Strokes {
    fn of(line: &Gray) -> Self {
        const AROUND: usize = 2;
        let (width, height) = (line.width + 2 * AROUND, line.height + 2 * AROUND);
        let mut dark = vec![0.0_f32; width * height];
        for y in 0..line.height {
            let row = &mut dark[(y + AROUND) * width + AROUND..];
            row.iter_mut().zip(line.row(y)).for_each(|(d, &v)| *d = 1.0 - f32::from(v) / 255.0);
        }
        let (mut ink, mut edge) = (vec![0.0_f64; width], vec![0.0_f64; width]);
        for row in dark.chunks_exact(width) {
            ink.iter_mut().zip(row).for_each(|(i, &d)| *i += f64::from(d));
        }
        for y in 1..height - 1 {
            let [a, b, c] = [y - 1, y, y + 1].map(|y| &dark[y * width..(y + 1) * width]);
            for x in 1..width - 1 {
                // how fast the ink changes across and down, with the near neighbours counting twice
                let across = (a[x + 1] - a[x - 1]) + 2.0 * (b[x + 1] - b[x - 1]) + (c[x + 1] - c[x - 1]);
                let down = (c[x - 1] - a[x - 1]) + 2.0 * (c[x] - a[x]) + (c[x + 1] - a[x + 1]);
                edge[x] += f64::from((across * across + down * down).sqrt()) / 8.0;
            }
        }
        Self { width, dark, ink, edge }
    }

    /// Rows from the first inked one to the last one, between two columns.
    fn height(&self, from: usize, to: usize) -> Option<usize> {
        let inked = |row: &[f32]| row[from..to].iter().any(|&d| d > 0.4);
        let first = self.dark.chunks_exact(self.width).position(inked)?;
        let last = self.dark.chunks_exact(self.width).rposition(inked)?;
        Some(last - first + 1)
    }
}

/// The words of a line, with their ink, and the height of its tall letters.
///
/// `centres` are the columns of the page where each character is.
pub fn split_words(text: &str, centres: &[f64], area: Area, page: &Gray) -> (Vec<Word>, f64) {
    if text.trim().is_empty() {
        return (Vec::new(), 0.0);
    }
    let [x0, y0, x1, y1] = area;
    let strokes = Strokes::of(&page.crop(area));
    let border = |x: f64| ((x - f64::from(x0)).round_ties_even() as i32 + 2).clamp(0, strokes.width as i32);
    let mut borders = vec![border(f64::from(x0))];
    borders.extend(centres.windows(2).map(|w| border((w[0] + w[1]) / 2.0)));
    borders.push(border(f64::from(x1)));

    let mut words: Vec<Word> = Vec::new();
    let mut heights = Vec::new();
    let mut fresh = true;
    for (c, sides) in text.chars().zip(borders.windows(2)) {
        if c == ' ' {
            fresh = true;
            continue;
        }
        let (left, right) = (x0 + sides[0] - 2, x0 + sides[1] - 2);
        if fresh {
            words.push(Word { text: String::new(), x0: left, x1: right, ink: 0.0, edge: 0.0 });
            fresh = false;
        }
        let Some(word) = words.last_mut() else { continue };
        word.text.push(c);
        word.x1 = right;
        let (a, b) = (sides[0] as usize, sides[1] as usize);
        if a < b && !UNWEIGHED.contains(c) && !FIGURINES.contains(c) {
            word.ink += strokes.ink[a..b].iter().sum::<f64>();
            word.edge += strokes.edge[a..b].iter().sum::<f64>();
        }
        if b > a + 4 && is_tall(c) {
            heights.extend(strokes.height(a + 1, b - 1).map(|h| h as f64));
        }
    }
    (words, median(heights).unwrap_or(0.7 * f64::from(y1 - y0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_answers_are_one_character() {
        let characters = ['a', 'b'];
        let scores: Vec<f32> =
            [1, 1, 0, 1, 2, 2].iter().flat_map(|&k| (0..3).map(move |i| if i == k { 9.0 } else { 0.0 })).collect();
        let read = spell(&scores, &characters);
        assert_eq!((read.text.as_str(), read.steps), ("aab", vec![0, 3, 4]));
        assert!(read.confidence > 0.99);
        assert_eq!(spell(&scores[6..9], &characters).confidence, 0.0);
    }

    #[test]
    fn heavier_letters_have_thicker_strokes() {
        let mut page = Gray::new(400, 60, 255);
        for (x, thick) in [(20, 3), (45, 3), (90, 6), (115, 6)] {
            page.fill([x, 10, x + thick, 40], 0);
            page.fill([x, 34, x + 18, 40], 0);
        }
        let (words, size) = split_words("LL LL", &[28.0, 53.0, 75.0, 98.0, 123.0], [20, 10, 133, 40], &page);
        let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!((texts, size), (vec!["LL", "LL"], 30.0));
        assert!(words[1].stroke() > 1.2 * words[0].stroke());
        assert!(words[0].x0 == 20 && words[0].x1 < words[1].x0 && words[1].x1 == 133);
    }

    #[test]
    fn signs_have_no_weight() {
        let page = Gray::new(100, 40, 0);
        assert_eq!(split_words("♘", &[20.0], [10, 5, 60, 30], &page).0[0].stroke(), 0.0);
    }
}
