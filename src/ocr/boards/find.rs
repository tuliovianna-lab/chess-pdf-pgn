//! A board is looked for by what all boards share: 49 inner corners where dark and light squares alternate.

use std::collections::HashMap;

use super::Board;
use crate::ocr::imaging::{Gray, Interpolation, Plane, checker_corners, reduce, sample_board, shrink};
use crate::ocr::structure::median;

/// Resolution of the search; the result is refined in a sharper image.
const SCAN_DPI: f64 = 75.0;
const REFINE_DPI: f64 = 150.0;
/// Size of a square, in inches.
const CELLS: (f64, f64) = (0.10, 0.55);
/// Sizes that are tried.
const SIZES: usize = 62;
/// How much darker the dark squares are, from 0 to 1.
const MIN_CONTRAST: f64 = 0.02;
const MIN_REGULARITY: f64 = 10.0;

/// Left, top, width and height of a square.
#[derive(Clone, Copy, Debug)]
struct Grid {
    x: f64,
    y: f64,
    sx: f64,
    sy: f64,
}

/// Answers of the filter at the 49 inner corners; positive where the colours agree with a board whose a8 is light.
fn corners(response: &Plane<f32>, g: Grid) -> [f64; 49] {
    let place = |start: f64, step: f64, k: usize, size: usize| {
        ((start + step * (k + 1) as f64 + 0.5) as i64).clamp(0, size as i64 - 1) as usize
    };
    let columns: [usize; 7] = std::array::from_fn(|k| place(g.x, g.sx, k, response.width));
    let mut out = [0.0; 49];
    for (i, row) in out.chunks_mut(7).enumerate() {
        let pixels = response.row(place(g.y, g.sy, i, response.height));
        for (j, (v, &x)) in row.iter_mut().zip(&columns).enumerate() {
            let value = f64::from(pixels[x]);
            *v = if (i + j) % 2 == 0 { -value } else { value };
        }
    }
    out
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

/// Mean over standard error: independent of contrast, so that pale diagrams count as much as dark ones.
fn regularity(values: &[f64; 49]) -> f64 {
    let mean = mean(values);
    let deviation = (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / 49.0).sqrt();
    mean / (deviation / 7.0 + 1e-3)
}

/// Regularity for the rough search: pieces, much darker than a pale board, must not weigh more than the squares.
fn first_look(values: &[f64; 49]) -> f64 {
    let limit = 2.0 * median(values.iter().map(|v| v.abs()).collect()).unwrap_or(0.0);
    regularity(&values.map(|v| v.clamp(-limit, limit)))
}

/// Sum of the answers of 49 corners at distance `cell`, for each place of the first one.
fn comb(response: &Plane<f32>, cell: f64) -> Option<Plane<f32>> {
    let reach = (6.0 * cell).ceil() as usize + 1;
    let (w, h) = (response.width.checked_sub(reach)?, response.height.checked_sub(reach)?);
    if w == 0 || h == 0 {
        return None;
    }
    let steps: [usize; 7] = std::array::from_fn(|i| (i as f64 * cell).round_ties_even() as usize);
    let mut across = Plane::new(w, response.height, 0.0_f32);
    for y in 0..response.height {
        let row = response.row(y);
        let [a, b, c, d, e, f, g] = steps.map(|s| &row[s..s + w]);
        for (x, o) in across.row_mut(y).iter_mut().enumerate() {
            *o = a[x] - b[x] + c[x] - d[x] + e[x] - f[x] + g[x];
        }
    }
    let mut out = Plane::new(w, h, 0.0_f32);
    for y in 0..h {
        let [a, b, c, d, e, f, g] = steps.map(|s| across.row(y + s));
        for (x, o) in out.row_mut(y).iter_mut().enumerate() {
            *o = b[x] - a[x] + d[x] - c[x] + f[x] - e[x] - g[x];
        }
    }
    Some(out)
}

fn highest(row: &[f32]) -> f32 {
    // in lanes, so that several pixels are compared at a time
    let mut lanes = [f32::NEG_INFINITY; 16];
    let (chunks, rest) = row.as_chunks::<16>();
    let rest = rest.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    for chunk in chunks {
        for (l, &v) in lanes.iter_mut().zip(chunk) {
            *l = if v > *l { v } else { *l };
        }
    }
    lanes.into_iter().fold(rest, f32::max)
}

/// Rough places, with how regular they are, in pixels of the reduced page.
fn candidates(dark: &Plane<f32>) -> Vec<(f64, f64, f64, f64)> {
    let mut found = Vec::new();
    let mut responses: HashMap<usize, Plane<f32>> = HashMap::new();
    let growth = (CELLS.1 / CELLS.0).powf(1.0 / (SIZES - 1) as f64);
    for i in 0..SIZES {
        let cell = CELLS.0 * SCAN_DPI * growth.powi(i as i32);
        let arm = ((cell * 0.3) as usize).max(2);
        let response = responses.entry(arm).or_insert_with(|| checker_corners(dark, arm));
        let Some(mut total) = comb(response, cell) else { continue };
        let mut peaks: Vec<f32> = (0..total.height).map(|y| highest(total.row(y))).collect();
        for _ in 0..12 {
            let top = highest(&peaks);
            if f64::from(top) / 49.0 < MIN_CONTRAST {
                break;
            }
            let y = peaks.iter().position(|&p| p == top).expect("the highest row");
            let x = total.row(y).iter().position(|&v| v == top).expect("its highest pixel");
            let (left, above) = (x as f64 - cell, y as f64 - cell);
            let values = corners(response, Grid { x: left, y: above, sx: cell, sy: cell });
            found.push((first_look(&values), left, above, cell));
            let reach = (4.0 * cell) as usize; // a peak every other square around each board, weaker and weaker
            let rows = y.saturating_sub(reach)..(y + reach).min(total.height);
            for (peak, row) in peaks[rows.clone()].iter_mut().zip(rows) {
                let end = (x + reach).min(total.width);
                total.row_mut(row)[x.saturating_sub(reach)..end].fill(0.0);
                *peak = highest(total.row(row));
            }
        }
    }
    found
}

/// The darkness of a page, ready to be added up in any rectangle.
struct Sums {
    width: usize,
    height: usize,
    data: Vec<f64>,
}

impl Sums {
    fn of(dark: &Plane<f32>) -> Self {
        let width = dark.width + 1;
        let mut data = vec![0.0; width * (dark.height + 1)];
        for y in 0..dark.height {
            let (done, rest) = data.split_at_mut((y + 1) * width);
            let above = &done[y * width..];
            let mut total = 0.0;
            for (x, &v) in dark.row(y).iter().enumerate() {
                total += f64::from(v);
                rest[x + 1] = above[x + 1] + total;
            }
        }
        Self { width, height: dark.height + 1, data }
    }

    /// Fraction of the dark squares that do have ink: a board one square off has some on blank paper.
    fn filled(&self, g: Grid) -> f64 {
        let (w, h) = (self.width as i64 - 1, self.height as i64 - 1);
        let mut ink = Vec::with_capacity(32);
        for (row, column) in (0..8).flat_map(|r| (0..8).map(move |c| (r, c))).filter(|(r, c)| (r + c) % 2 == 1) {
            let side = |start: f64, step: f64, k: i32, part: f64| (start + (f64::from(k) + part) * step) as i64;
            let (x0, x1) = (side(g.x, g.sx, column, 0.15), side(g.x, g.sx, column, 0.85));
            let (y0, y1) = (side(g.y, g.sy, row, 0.15), side(g.y, g.sy, row, 0.85));
            if x0 < 0 || y0 < 0 || x1 > w || y1 > h {
                ink.push(0.0);
                continue;
            }
            let at = |x: i64, y: i64| self.data[y as usize * self.width + x as usize];
            let total = at(x1, y1) - at(x1, y0) - at(x0, y1) + at(x0, y0);
            ink.push(total / ((x1 - x0) * (y1 - y0)).max(1) as f64);
        }
        let limit = 0.35 * median(ink.clone()).unwrap_or(0.0);
        ink.iter().filter(|&&v| v > limit).count() as f64 / 32.0
    }
}

/// Empty dark squares: evenly shaded ones. Every diagram has them, a table of moves has none.
fn plain_squares(dark: &Plane<f32>, g: Grid) -> usize {
    let step = (g.sx / 64.0, g.sy / 64.0);
    let board = sample_board(dark, (g.x, g.y), step, 512, Interpolation::Linear, 0.0);
    // the centre of each square in nine parts
    let parts = |row: usize, column: usize| -> [f64; 9] {
        std::array::from_fn(|i| {
            let (x, y) = (64 * column + 8 + 16 * (i % 3), 64 * row + 8 + 16 * (i / 3));
            (y..y + 16).map(|y| board.row(y)[x..x + 16].iter().map(|&v| f64::from(v)).sum::<f64>()).sum::<f64>() / 256.0
        })
    };
    let squares = || (0..8).flat_map(|r| (0..8).map(move |c| (r, c)));
    let mut light: Vec<f64> = squares().filter(|(r, c)| (r + c) % 2 == 0).flat_map(|(r, c)| parts(r, c)).collect();
    light.sort_by(f64::total_cmp);
    let paper = quantile(&light, 0.10);
    let is_plain = |values: [f64; 9]| {
        let mean = mean(&values) - paper;
        let (low, high) = values.iter().fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        high - low < 0.8 * mean && mean > 0.03
    };
    squares().filter(|(r, c)| (r + c) % 2 == 1).filter(|&(r, c)| is_plain(parts(r, c))).count()
}

/// The value below which a fraction of the sorted values is.
fn quantile(sorted: &[f64], fraction: f64) -> f64 {
    let at = fraction * (sorted.len() - 1) as f64;
    let (below, part) = (at.floor() as usize, at.fract());
    sorted[below] + part * (sorted[(below + 1).min(sorted.len() - 1)] - sorted[below])
}

/// Adjusts the position and the two sizes of the squares on a sharper image. Returns the regularity too.
fn refine(response: &Plane<f32>, sums: &Sums, start: Grid) -> (f64, Grid) {
    /// Movement of the corner, in quarters of a step when a size changes, and change of the two sizes.
    const MOVES: [[f64; 4]; 10] = [
        [1.0, 0.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, -1.0, 0.0, 0.0],
        [-4.0, 0.0, 1.0, 0.0],
        [4.0, 0.0, -1.0, 0.0],
        [0.0, -4.0, 0.0, 1.0],
        [0.0, 4.0, 0.0, -1.0],
        [-4.0, -4.0, 1.0, 1.0],
        [4.0, 4.0, -1.0, -1.0],
    ];
    let value = |g: Grid| mean(&corners(response, g));
    let (mut score, mut best) = (-1.0, start);
    for step in [0.12 * start.sx, 0.05 * start.sx, 1.0] {
        let mut moved = true;
        while moved {
            moved = false;
            for [dx, dy, dsx, dsy] in MOVES {
                let shift = |d: f64, size: f64| d * step / if size == 0.0 { 1.0 } else { 4.0 };
                let g = Grid {
                    x: best.x + shift(dx, dsx),
                    y: best.y + shift(dy, dsy),
                    sx: best.sx + dsx * step / 4.0,
                    sy: best.sy + dsy * step / 4.0,
                };
                let shape = g.sx / g.sy;
                if 0.94 < shape && shape < 1.06 {
                    let v = value(g);
                    if v > score + 1e-6 {
                        (score, best, moved) = (v, g, true);
                    }
                }
            }
        }
    }
    // one square off along a diagonal, 36 of the 49 corners still agree: check the neighbours
    let shifted =
        |i: i32, j: i32| Grid { x: best.x + f64::from(i) * best.sx, y: best.y + f64::from(j) * best.sy, ..best };
    let around: Vec<(Grid, f64)> = (-3..4)
        .flat_map(|i| (-3..4).map(move |j| (i, j)))
        .filter(|(i, j)| (i + j) % 2 == 0)
        .map(|(i, j)| (shifted(i, j), value(shifted(i, j))))
        .collect();
    let top = around.iter().map(|a| a.1).fold(f64::NEG_INFINITY, f64::max);
    let mut chosen = (f64::NEG_INFINITY, best);
    for &(g, v) in around.iter().filter(|a| a.1 > 0.6 * top) {
        let merit = v * sums.filled(g).powi(2);
        if merit > chosen.0 {
            chosen = (merit, g);
        }
    }
    (regularity(&corners(response, chosen.1)), chosen.1)
}

/// The page with 0 for white and 1 for black, at another resolution.
fn darkness(page: &Gray, factor: f64) -> Plane<f32> {
    let times = (1.0 / factor).round();
    let lightness = if (factor * times - 1.0).abs() < 1e-9 {
        let small = reduce(page, times as usize);
        Plane { width: small.width, height: small.height, data: small.data.iter().map(|&v| f32::from(v)).collect() }
    } else {
        let mut small = shrink(page, factor);
        small.data.iter_mut().for_each(|v| *v = v.round_ties_even());
        small
    };
    Plane { data: lightness.data.iter().map(|v| 1.0 - v / 255.0).collect(), ..lightness }
}

/// Diagrams of a page, best first.
pub fn find_boards(page: &Gray, dpi: f64) -> Vec<Board> {
    let (f, g) = (SCAN_DPI / dpi, REFINE_DPI / dpi);
    let mut places = candidates(&darkness(page, f));
    places.retain(|p| p.0 >= 4.0);
    if places.is_empty() {
        return Vec::new();
    }
    places.sort_by(|a, b| {
        b.0.total_cmp(&a.0).then(b.1.total_cmp(&a.1)).then(b.2.total_cmp(&a.2)).then(b.3.total_cmp(&a.3))
    });
    let sharp = darkness(page, g);
    let sums = Sums::of(&sharp);
    let mut responses: HashMap<usize, Plane<f32>> = HashMap::new();
    let mut out: Vec<Board> = Vec::new();
    let mut refused: Vec<(f64, f64, f64)> = Vec::new();
    for (_, x, y, cell) in places {
        if refused.len() > 20 {
            break;
        }
        let size = 8.0 * cell / f;
        let known =
            |&(a, b, c): &(f64, f64, f64)| (x - a).abs() + (y - b).abs() < 0.6 * cell && (cell - c).abs() < 0.06 * cell;
        if out.iter().any(|b| b.overlap(x / f, y / f, size, size) > 0.15) || refused.iter().any(known) {
            continue;
        }
        let arm = ((cell * g / f * 0.25) as usize).max(2);
        let response = responses.entry(arm).or_insert_with(|| checker_corners(&sharp, arm));
        let scale = g / f;
        let start = Grid { x: x * scale, y: y * scale, sx: cell * scale, sy: cell * scale };
        let (score, grid) = refine(response, &sums, start);
        let genuine =
            score >= MIN_REGULARITY && (score > 25.0 || plain_squares(&sharp, grid) >= 3) && sums.filled(grid) > 0.6;
        let board = Board { x: grid.x / g, y: grid.y / g, sx: grid.sx / g, sy: grid.sy / g, score };
        if !genuine {
            refused.push((x, y, cell));
        } else if !out.iter().any(|b| b.overlap(board.x, board.y, 8.0 * board.sx, 8.0 * board.sy) > 0.15) {
            out.push(board);
        }
    }
    out
}
