//! What is usual in a book, and which words are bold.

use crate::ocr::page::{Line, Page};

/// Strokes this many times thicker than the usual text are bold.
const BOLD: f64 = 1.17;
/// Letters this many times taller than the usual text make a heading.
pub const LARGE: f64 = 1.18;

/// What is usual in this book, in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub stroke: f64,
    pub size: f64,
    /// Distance between consecutive lines.
    pub leading: f64,
    /// Width of a column.
    pub width: f64,
}

/// The value at half of the total weight.
fn weighted_median(mut values: Vec<(f64, f64)>) -> f64 {
    values.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = values.iter().map(|v| v.1).sum::<f64>() / 2.0;
    let mut total = 0.0;
    for &(value, weight) in &values {
        total += weight;
        if total >= half {
            return value;
        }
    }
    values.last().map_or(1.0, |v| v.0)
}

/// The middle value, or the mean of the two in the middle.
pub fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(values[n / 2]),
        _ => Some((values[n / 2 - 1] + values[n / 2]) / 2.0),
    }
}

impl Style {
    pub fn of(pages: &[Page]) -> Self {
        let lines: Vec<&Line> = pages.iter().flat_map(Page::lines).collect();
        let letters = |line: &Line| line.text.chars().count() as f64;
        let size = weighted_median(lines.iter().map(|l| (l.size, letters(l))).collect());
        let mut steps = Vec::new();
        for page in pages {
            for (a, b) in page.lines().zip(page.lines().skip(1)) {
                let step = f64::from(b.area[3] - a.area[3]);
                if 0.8 * size < step && step < 4.0 * size {
                    steps.push(step);
                }
            }
        }
        let words = lines.iter().flat_map(|l| &l.words).filter(|w| w.edge != 0.0);
        Self {
            stroke: weighted_median(words.map(|w| (w.stroke(), w.ink)).collect()),
            size,
            leading: median(steps).unwrap_or(1.6 * size),
            width: weighted_median(lines.iter().map(|l| (f64::from(l.area[2] - l.area[0]), letters(l))).collect()),
        }
    }

    /// Weight of each word. The doubtful ones (short, or a figurine alone) follow their neighbours.
    pub fn bold_words(&self, line: &Line) -> Vec<bool> {
        // strokes grow with the letters: a large heading is not bold for that reason alone
        let large = if line.size > LARGE * self.size { line.size / self.size } else { 1.0 };
        let usual = self.stroke * large.max(1.0);
        let letter = 0.5 * usual * self.size * 1.5; // ink of one ordinary letter, roughly
        let change = 2.0;
        let (mut plain, mut bold) = (0.0_f64, 0.0_f64);
        let mut back = Vec::with_capacity(line.words.len());
        for w in &line.words {
            let gain = if w.edge == 0.0 {
                0.0
            } else {
                ((w.stroke() / usual - BOLD) / 0.1).clamp(-2.0, 2.0) * (w.ink / letter).min(4.0)
            };
            back.push((plain >= bold - change, bold >= plain - change));
            (plain, bold) = (plain.max(bold - change) - gain / 2.0, bold.max(plain - change) + gain / 2.0);
        }
        let mut state = bold > plain;
        let mut out = vec![false; back.len()];
        for (slot, (stay_plain, stay_bold)) in out.iter_mut().zip(back).rev() {
            *slot = state;
            if !(if state { stay_bold } else { stay_plain }) {
                state = !state;
            }
        }
        out
    }
}
