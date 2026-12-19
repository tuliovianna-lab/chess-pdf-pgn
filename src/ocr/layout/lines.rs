//! The lines of a column.

use super::columns::{Ink, bands};
use crate::ocr::imaging::{Component, Components};
use crate::ocr::page::Area;
use crate::ocr::structure::median;

/// Lines of one column, from its bands of ink.
pub fn lines_in(ink: &Ink, [left, top, right, bottom]: Area, dpi: f64) -> Vec<Area> {
    let profile = ink.rows([left, top, right, bottom]);
    let mut merged: Vec<(i32, i32)> = Vec::new();
    for (a, b) in bands(profile.iter().map(|&n| n > 0)) {
        match merged.last_mut() {
            Some(last) if f64::from(a - last.1) < 0.012 * dpi && f64::from(b - last.0) < 0.2 * dpi => last.1 = b,
            _ => merged.push((a, b)),
        }
    }
    let heights: Vec<f64> = merged.iter().map(|(a, b)| f64::from(b - a)).filter(|&h| h > 0.05 * dpi).collect();
    let ordinary: Vec<f64> = heights.iter().copied().filter(|&h| h < 0.24 * dpi).collect();
    let Some(usual) = median(if ordinary.is_empty() { heights } else { ordinary }) else { return Vec::new() };

    give_back_loose_parts(&mut merged, usual);
    let mut out = Vec::new();
    for (a, b) in merged {
        for (y0, y1) in split_tall(&profile, a, b, usual) {
            let (y0, y1) = (top + y0, top + y1);
            if f64::from(y1 - y0) >= 0.045 * dpi
                && let Some((x0, x1)) = ink.extent([left, y0, right, y1])
                && f64::from(x1 - x0) >= 0.03 * dpi
            {
                out.push([x0, y0, x1 + 1, y1]);
            }
        }
    }
    out
}

/// The detached top bar of ⩱, the dot of ! or an accent goes back to the nearest line.
fn give_back_loose_parts(bands: &mut Vec<(i32, i32)>, usual: f64) {
    let mut i = 0;
    while i < bands.len() {
        let (a, b) = bands[i];
        let before = i.checked_sub(1).map(|j| (a - bands[j].1, j));
        let after = bands.get(i + 1).map(|next| (next.0 - b, i + 1));
        let fits = |&(gap, j): &(i32, usize)| {
            let height = b.max(bands[j].1) - a.min(bands[j].0);
            f64::from(gap) < 0.35 * usual && f64::from(height) < 1.35 * usual
        };
        let nearest = [before, after].into_iter().flatten().filter(fits).min_by_key(|&(gap, j)| (gap.abs(), j));
        match nearest {
            Some((_, j)) if f64::from(b - a) < 0.45 * usual => {
                bands[j] = (a.min(bands[j].0), b.max(bands[j].1));
                bands.remove(i);
                i = i.saturating_sub(1);
            }
            _ => i += 1,
        }
    }
}

/// Neighbouring lines that touch (tail of a g, stem of an h): cut where there is least ink.
fn split_tall(profile: &[u32], y0: i32, y1: i32, usual: f64) -> Vec<(i32, i32)> {
    let height = f64::from(y1 - y0);
    let count = (height / (usual * 1.25)).round_ties_even() as i32;
    if height < 1.6 * usual || count < 2 {
        return vec![(y0, y1)];
    }
    let start = f64::from(y0);
    let part = |a: f64, b: f64| &profile[(start + height * a) as usize..(start + height * b) as usize];
    let valley = part(0.25, 0.75).iter().min().copied().unwrap_or(0);
    let middle = median(part(0.0, 1.0).iter().map(|&n| f64::from(n)).collect()).unwrap_or(0.0);
    if f64::from(valley) > 0.3 * middle {
        return vec![(y0, y1)]; // no clear valley: a large heading, not two lines
    }
    let mut cuts = vec![y0];
    let step = height / f64::from(count);
    for k in 1..count {
        let a = (start + step * (f64::from(k) - 0.3)) as usize;
        let b = (start + step * (f64::from(k) + 0.3)) as usize;
        let least = (a..b).min_by_key(|&y| profile[y]).unwrap_or(a);
        cuts.push(least as i32);
    }
    cuts.push(y1);
    cuts.windows(2).map(|w| (w[0], w[1])).collect()
}

/// On tightly set pages the outer bar of ⩱ or ⩲ falls outside the line: stretches the line to include it.
///
/// Otherwise ⩱ loses a bar and reads as ∓. Only for a short bar aligned with a sign of the same line.
pub fn keep_sign_bars(lines: Vec<Area>, marks: &Components, dpi: f64) -> Vec<Area> {
    let size = |c: &Component| (f64::from(c.w), f64::from(c.h));
    let sign_width = |w: f64| w > 0.045 * dpi && w < 0.2 * dpi;
    let select = |keep: &dyn Fn(f64, f64) -> bool| -> Vec<&Component> {
        marks.list.iter().filter(|c| sign_width(size(c).0) && keep(size(c).0, size(c).1)).collect()
    };
    let bars = select(&|w, h| h < 0.028 * dpi && w > 3.0 * h);
    let signs = select(&|_, h| h < 0.16 * dpi);
    if bars.is_empty() {
        return lines;
    }
    let stretch = |[x0, y0, x1, y1]: Area| {
        let reach = 0.45 * f64::from(y1 - y0).min(0.2 * dpi);
        let within = |c: &Component| c.x >= x0 - 3 && c.x + c.w <= x1 + 3;
        let inside = |c: &&&Component| within(c) && c.y + c.h / 2 > y0 && c.y + c.h / 2 < y1;
        let (mut top, mut bottom) = (y0, y1);
        for bar in bars.iter().filter(|c| within(c)) {
            let (bar_top, bar_bottom) = (f64::from(bar.y), f64::from(bar.y + bar.h));
            let above = bar.y < y0 && bar_top > f64::from(y0) - reach;
            let below = bar.y + bar.h > y1 && bar_bottom < f64::from(y1) + reach;
            let belongs = |gap: i32, sign: &Component| {
                let shift = f64::from(sign.x - bar.x) + f64::from(sign.w - bar.w) / 2.0;
                shift.abs() < 0.2 * f64::from(bar.w)
                    && f64::from(sign.w) > 0.6 * f64::from(bar.w)
                    && f64::from(sign.w) < 1.6 * f64::from(bar.w)
                    && gap > 0
                    && f64::from(gap) < 0.06 * dpi
            };
            if above && signs.iter().filter(inside).any(|s| belongs(s.y - bar.y - bar.h, s))
                || below && signs.iter().filter(inside).any(|s| belongs(bar.y - s.y - s.h, s))
            {
                top = top.min(bar.y - 1);
                bottom = bottom.max(bar.y + bar.h + 1);
            }
        }
        [x0, top, x1, bottom]
    };
    lines.into_iter().map(stretch).collect()
}

#[cfg(test)]
mod tests {
    use super::super::DPI;
    use super::*;
    use crate::ocr::imaging::Gray;

    #[test]
    fn the_bar_of_a_sign_above_the_line_is_kept() {
        let line = [50, 98, 456, 130];
        let mut page = Gray::new(600, 200, 255);
        page.fill([50, 100, 400, 130], 0); // text of the line
        page.fill([430, 112, 455, 115], 0); // the cross of the sign
        page.fill([441, 102, 444, 126], 0);
        let top = |page: &Gray| keep_sign_bars(vec![line], &Components::of(page, 128.0), DPI)[0][1];
        assert_eq!(top(&page), 98);
        page.fill([430, 94, 455, 97], 0); // the two bars, above the text
        page.fill([430, 86, 455, 89], 0);
        assert!(top(&page) <= 86);
    }

    #[test]
    fn lines_and_their_loose_dots() {
        let mut ink = Gray::new(800, 400, 0);
        for k in 0..4 {
            ink.fill([100, 50 + 60 * k, 700, 80 + 60 * k], 1);
        }
        ink.fill([300, 42, 304, 45], 1); // an accent
        ink.fill([300, 200, 304, 230], 1); // the tail of a letter joins two lines
        let lines = lines_in(&Ink::of_mask(&ink), [0, 0, 800, 400], DPI);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], [100, 42, 700, 80]);
        assert_eq!(lines[3][3], 260);
    }
}
