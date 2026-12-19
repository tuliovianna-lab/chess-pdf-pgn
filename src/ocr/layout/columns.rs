//! The columns of a page, in reading order.

use crate::ocr::imaging::{Components, Gray};
use crate::ocr::page::Area;
use crate::ocr::structure::median;

/// The ink of a page, ready to be counted in any rectangle.
#[derive(Clone, Debug)]
pub struct Ink {
    width: usize,
    height: usize,
    /// For each row, how many inked pixels each column has above it.
    above: Vec<u16>,
}

impl Ink {
    /// The marks of a page, without the ones smaller than `speck`.
    pub fn of(page: &Gray, marks: &Components, speck: f64) -> Self {
        let mut ink = Gray::new(page.width, page.height, 0);
        for c in marks.list.iter().filter(|c| f64::from(c.w.max(c.h)) >= speck) {
            for r in marks.runs(c) {
                ink.row_mut(r.y as usize)[r.x0 as usize..r.x1 as usize].fill(1);
            }
        }
        Self::of_mask(&ink)
    }

    /// An image with 1 for ink.
    pub fn of_mask(ink: &Gray) -> Self {
        let width = ink.width;
        let mut above = vec![0_u16; width * (ink.height + 1)];
        for y in 0..ink.height {
            let (done, rest) = above.split_at_mut((y + 1) * width);
            let last = &done[y * width..];
            for ((o, &a), &v) in rest[..width].iter_mut().zip(last).zip(ink.row(y)) {
                *o = a + u16::from(v);
            }
        }
        Self { width, height: ink.height, above }
    }

    fn whole(&self) -> Area {
        [0, 0, self.width as i32, self.height as i32]
    }

    /// Inked pixels of each column of a rectangle.
    fn columns(&self, [x0, y0, x1, y1]: Area) -> impl DoubleEndedIterator<Item = u16> + ExactSizeIterator + '_ {
        let row = |y: i32| &self.above[y as usize * self.width..][x0 as usize..x1 as usize];
        let (top, bottom) = if y1 > y0 { (row(y0), row(y1)) } else { (row(y0), row(y0)) };
        top.iter().zip(bottom).map(|(a, b)| b - a)
    }

    /// Inked pixels of each row of a rectangle.
    pub fn rows(&self, [x0, y0, x1, y1]: Area) -> Vec<u32> {
        (y0..y1).map(|y| self.columns([x0, y, x1, y + 1]).map(u32::from).sum()).collect()
    }

    fn is_empty(&self, area: Area) -> bool {
        self.columns(area).all(|n| n == 0)
    }

    /// First and last inked columns of a rectangle.
    pub fn extent(&self, area: Area) -> Option<(i32, i32)> {
        let first = self.columns(area).position(|n| n > 0)?;
        let last = self.columns(area).rposition(|n| n > 0)?;
        Some((area[0] + first as i32, area[0] + last as i32))
    }

    /// Last inked column before `x`, and first one from it on.
    fn around(&self, [x0, y0, x1, y1]: Area, x: i32) -> (Option<i32>, Option<i32>) {
        (self.extent([x0, y0, x, y1]).map(|e| e.1), self.extent([x, y0, x1, y1]).map(|e| e.0))
    }
}

/// Where a row of values is true: start and end of each stretch.
pub fn bands(on: impl Iterator<Item = bool>) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    let mut start = None;
    let mut end = 0;
    for (i, v) in on.enumerate() {
        end = i as i32 + 1;
        match (v, start) {
            (true, None) => start = Some(i as i32),
            (false, Some(s)) => {
                out.push((s, i as i32));
                start = None;
            }
            _ => {}
        }
    }
    out.extend(start.map(|s| (s, end)));
    out
}

/// A part of the page, with its rows of text.
struct Part<'a> {
    ink: &'a Ink,
    area: Area,
    dpi: f64,
    /// Top and bottom of each row of text, in pixels of the page.
    rows: Vec<(i32, i32)>,
}

impl<'a> Part<'a> {
    fn new(ink: &'a Ink, area: Area, dpi: f64) -> Self {
        let dirt = 0.002 * f64::from(area[2] - area[0]);
        let rows = bands(ink.rows(area).into_iter().map(|n| f64::from(n) > dirt));
        Self { ink, area, dpi, rows: rows.into_iter().map(|(a, b)| (a + area[1], b + area[1])).collect() }
    }

    fn between(&self, y0: i32, y1: i32) -> Area {
        [self.area[0], y0, self.area[2], y1]
    }

    /// Empty vertical corridor near the middle, with text on both sides.
    fn gutter(&self, y0: i32, y1: i32) -> Option<i32> {
        let height = f64::from(y1 - y0);
        if height < 0.5 * self.dpi {
            return None;
        }
        let area = self.between(y0, y1);
        let (x0, x1) = self.ink.extent(area)?;
        if f64::from(x1 - x0) < 2.2 * self.dpi {
            return None;
        }
        let dirt = 0.004 * height;
        let empty = bands(self.ink.columns([x0, y0, x1, y1]).map(|n| f64::from(n) <= dirt));
        let widest = empty
            .into_iter()
            .filter(|&(a, b)| {
                let place = f64::from(a + b) / 2.0 / f64::from(x1 - x0);
                f64::from(b - a) > 0.045 * self.dpi && 0.35 < place && place < 0.65
            })
            .map(|(a, b)| (b - a, (a + b) / 2 + x0))
            .max()?;
        self.splits_lines(y0, y1, widest.1).then_some(widest.1)
    }

    /// False if the corridor is only as wide as a word space: the spaces of a few lines that happen to coincide.
    fn splits_lines(&self, y0: i32, y1: i32, x: i32) -> bool {
        let (mut widths, mut flush) = (Vec::new(), 0);
        for &(a, b) in &self.rows {
            let (a, b) = (a.max(y0), b.min(y1));
            if a >= b {
                continue;
            }
            match self.ink.around(self.between(a, b), x) {
                (Some(left), Some(right)) => widths.push(f64::from(right - left)),
                // a line of the left column, full and with nothing beside it
                (Some(left), None) if f64::from(x - left) < 0.15 * self.dpi => flush += 1,
                _ => {}
            }
        }
        let lines = widths.len();
        median(widths).is_none_or(|w| w > 0.13 * self.dpi) || flush > lines.max(2)
    }

    fn split(&self, x: i32, y0: i32, y1: i32) -> Vec<Area> {
        let [left, top, right, bottom] = self.area;
        let parts = [[left, top, right, y0], [left, y0, x, y1], [x, y0, right, y1], [left, y1, right, bottom]];
        parts.into_iter().filter(|b| b[3] - b[1] > 3).collect()
    }

    /// Top of the columns when the first `n` rows are a header.
    fn top(&self, n: usize) -> i32 {
        if n == 0 { self.area[1] } else { self.rows[n].0 - 1 }
    }

    /// Bottom of the columns when the last `n` rows are a footer.
    fn bottom(&self, n: usize) -> i32 {
        if n == 0 { self.area[3] } else { self.rows[self.rows.len() - 1 - n].1 + 1 }
    }

    /// Regions in reading order. Wide headers and footers are kept apart.
    fn columns(&self) -> Vec<Area> {
        let count = self.rows.len();
        if count == 0 {
            return Vec::new();
        }
        let height = f64::from(self.area[3] - self.area[1]);
        for extra in 0..7_usize {
            for header in 0..=extra.min(4) {
                let footer = extra - header;
                if footer > 3 || header + footer >= count {
                    continue;
                }
                let (y0, y1) = (self.top(header), self.bottom(footer));
                if let Some(x) = self.gutter(y0, y1) {
                    return self.split(x, self.below_titles(x, y0, y1, height), y1);
                }
            }
        }
        // wide table or text above two columns: find where the columns start
        let (first, last) = (self.rows[0].0, self.rows[count - 1].1);
        for top in 4..count.saturating_sub(12) {
            let y0 = self.top(top);
            if f64::from(self.area[3] - y0) < 0.3 * f64::from(last - first) {
                break;
            }
            for footer in 0..3 {
                let y1 = self.bottom(footer);
                if let Some(x) = self.gutter(y0, y1) {
                    return self.split(x, y0, y1);
                }
            }
        }
        vec![self.area]
    }

    /// Moves the top of the columns below a header that crosses the gutter, and below centred titles.
    fn below_titles(&self, x: i32, mut y0: i32, y1: i32, height: f64) -> i32 {
        let reach = (0.02 * self.dpi) as i32;
        let crosses = |&&(a, b): &&(i32, i32)| {
            y0 <= a && b <= y1 && !self.ink.is_empty([(x - reach).max(0), a, (x + reach).min(self.ink.width as i32), b])
        };
        if let Some(&(a, b)) = self.rows.iter().find(crosses)
            && f64::from(a - y0) < 0.05 * height
        {
            y0 = b + 1;
        }
        // a centred title, which only seems split because a letter space falls on the corridor
        for &(a, b) in &self.rows {
            if a < y0 {
                continue;
            }
            match self.ink.around(self.between(a, b), x) {
                (Some(left), Some(right)) if f64::from(right - left) <= 0.08 * self.dpi => y0 = b + 1,
                _ => break,
            }
        }
        y0
    }
}

/// Columns of the page; for a scan of an open book, one page at a time.
pub fn regions(ink: &Ink, dpi: f64) -> Vec<Area> {
    let found = Part::new(ink, ink.whole(), dpi).columns();
    let (w, h) = (ink.width as f64, ink.height as f64);
    if w < 1.15 * h || found.len() == 1 {
        return found;
    }
    let split = |area: Area| {
        if f64::from(area[3] - area[1]) > 0.4 * h { Part::new(ink, area, dpi).columns() } else { vec![area] }
    };
    found.into_iter().flat_map(split).collect()
}

#[cfg(test)]
mod tests {
    use super::super::DPI;
    use super::*;

    fn tall(page: &Gray) -> usize {
        regions(&Ink::of_mask(page), DPI).iter().filter(|r| r[3] - r[1] > 900).count()
    }

    #[test]
    fn an_open_book_gives_four_columns() {
        let mut ink = Gray::new(2800, 1800, 0);
        for (x, line) in [100, 750, 1600, 2250].into_iter().flat_map(|x| (0..36).map(move |l| (x, l))) {
            ink.fill([x, 100 + 45 * line, x + 520, 125 + 45 * line], 1);
        }
        assert_eq!(tall(&ink), 4);
    }

    #[test]
    fn word_spaces_in_line_are_not_a_gutter() {
        let mut page = Gray::new(1800, 2400, 0);
        // few lines on the page: their spaces may coincide
        for (k, y) in [300, 360, 1500, 1560, 1620].into_iter().enumerate() {
            page.fill([100, y, 895, y + 30], 1);
            page.fill([910, y, if k % 2 == 1 { 1650 } else { 1300 }, y + 30], 1);
        }
        assert_eq!(regions(&Ink::of_mask(&page), DPI).len(), 1);
        for y in (300..2000).step_by(60) {
            page.fill([100, y, 1650, y + 30], 1);
            page.fill([840, y, 910, y + 30], 0); // a real gutter
        }
        assert_eq!(tall(&page), 2);
    }
}
