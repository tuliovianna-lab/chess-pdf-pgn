//! Connected marks of ink: letters, rules, stains.

use super::Gray;

/// Pixels of ink side by side, from `x0` up to `x1`, not included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// Row.
    pub y: i32,
    /// First pixel.
    pub x0: i32,
    /// Pixel after the last one.
    pub x1: i32,
}

/// A mark: pixels that touch each other, corners included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Component {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
    /// Number of pixels.
    pub area: i32,
    first: usize,
    last: usize,
}

impl Component {
    /// The rectangle around it: left, top, right and bottom.
    pub fn bounds(&self) -> [i32; 4] {
        [self.x, self.y, self.x + self.w, self.y + self.h]
    }
}

/// All the marks of a page, from top to bottom.
#[derive(Clone, Debug, Default)]
pub struct Components {
    /// Their sizes and places.
    pub list: Vec<Component>,
    /// Runs of ink, grouped by mark.
    runs: Vec<Run>,
}

impl Components {
    /// The marks darker than `level`.
    pub fn of(page: &Gray, level: f64) -> Self {
        // a pixel is ink when v < level, for whole values
        let level = level.ceil().clamp(0.0, 255.0) as u8;
        let mut runs: Vec<Run> = Vec::new();
        let mut parent: Vec<u32> = Vec::new();
        let mut above = 0..0;
        for y in 0..page.height {
            let start = runs.len();
            runs_of_row(page.row(y), level, y as i32, &mut runs);
            let mut k = above.start;
            for i in start..runs.len() {
                parent.push(i as u32);
                let run = runs[i];
                while k < above.end && runs[k].x1 < run.x0 {
                    k += 1;
                }
                let mut j = k;
                while j < above.end && runs[j].x0 <= run.x1 {
                    join(&mut parent, i as u32, j as u32);
                    j += 1;
                }
            }
            above = start..runs.len();
        }
        Self::group(&runs, &mut parent)
    }

    fn group(runs: &[Run], parent: &mut [u32]) -> Self {
        let mut index = vec![u32::MAX; runs.len()];
        let mut list: Vec<Component> = Vec::new();
        let mut owner = Vec::with_capacity(runs.len());
        for (i, r) in runs.iter().enumerate() {
            let root = root(parent, i as u32) as usize;
            if index[root] == u32::MAX {
                index[root] = list.len() as u32;
                list.push(Component { x: r.x0, y: r.y, w: r.x1, h: r.y + 1, area: 0, first: 0, last: 0 });
            }
            owner.push(index[root]);
            // while they grow, `w` and `h` are the right and bottom edges, and `last` counts the runs
            let c = &mut list[index[root] as usize];
            c.x = c.x.min(r.x0);
            c.w = c.w.max(r.x1);
            c.h = c.h.max(r.y + 1);
            c.area += r.x1 - r.x0;
            c.last += 1;
        }
        let mut at = 0;
        for c in &mut list {
            c.w -= c.x;
            c.h -= c.y;
            c.first = at;
            at += c.last;
            c.last = c.first;
        }
        let mut grouped = vec![Run { y: 0, x0: 0, x1: 0 }; runs.len()];
        for (r, &o) in runs.iter().zip(&owner) {
            let c = &mut list[o as usize];
            grouped[c.last] = *r;
            c.last += 1;
        }
        Self { list, runs: grouped }
    }

    /// The runs of a mark, from top to bottom.
    pub fn runs(&self, c: &Component) -> &[Run] {
        &self.runs[c.first..c.last]
    }

    /// A mark alone, with 1 for ink, in an image of its size.
    pub fn mask(&self, c: &Component) -> Gray {
        let mut out = Gray::new(c.w as usize, c.h as usize, 0);
        for r in self.runs(c) {
            out.fill([r.x0 - c.x, r.y - c.y, r.x1 - c.x, r.y - c.y + 1], 1);
        }
        out
    }

    /// Paints a mark white, with `halo` pixels around it, without leaving the rectangle `limits`.
    pub fn erase(&self, c: &Component, page: &mut Gray, halo: i32, limits: [i32; 4]) {
        for r in self.runs(c) {
            page.fill(
                [
                    (r.x0 - halo).max(limits[0]),
                    (r.y - halo).max(limits[1]),
                    (r.x1 + halo).min(limits[2]),
                    (r.y + halo + 1).min(limits[3]),
                ],
                255,
            );
        }
    }
}

fn runs_of_row(row: &[u8], level: u8, y: i32, out: &mut Vec<Run>) {
    const STEP: usize = 32;
    let mut x = 0;
    while x < row.len() {
        // most of the page is white
        while x + STEP <= row.len() && row[x..x + STEP].iter().fold(255, |a, &v| a.min(v)) >= level {
            x += STEP;
        }
        while x < row.len() && row[x] >= level {
            x += 1;
        }
        let start = x;
        while x < row.len() && row[x] < level {
            x += 1;
        }
        if x > start {
            out.push(Run { y, x0: start as i32, x1: x as i32 });
        }
    }
}

fn root(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

fn join(parent: &mut [u32], a: u32, b: u32) {
    let (a, b) = (root(parent, a), root(parent, b));
    parent[a.max(b) as usize] = a.min(b);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(rows: &[&str]) -> Gray {
        let data = rows.iter().flat_map(|r| r.bytes().map(|b| if b == b'#' { 0 } else { 255 })).collect();
        Gray { width: rows[0].len(), height: rows.len(), data }
    }

    #[test]
    fn marks_that_touch_by_the_corners_are_one() {
        let found = Components::of(&page(&["#..##", ".#..#", "....#", "##..."]), 128.0);
        let sizes: Vec<_> = found.list.iter().map(|c| (c.x, c.y, c.w, c.h, c.area)).collect();
        assert_eq!(sizes, [(0, 0, 2, 2, 2), (3, 0, 2, 3, 4), (0, 3, 2, 1, 2)]);
        assert_eq!(found.runs(&found.list[1]).len(), 3);
        assert_eq!(found.mask(&found.list[1]).data, [1, 1, 0, 1, 0, 1]);
    }

    #[test]
    fn branches_that_meet_below_are_one() {
        let found = Components::of(&page(&["#.#.#", "#.#.#", "#####"]), 128.0);
        assert_eq!((found.list.len(), found.list[0].area), (1, 11));
    }

    #[test]
    fn erasing_keeps_the_other_marks() {
        let mut picture = page(&["#...#", "#...#", "#...#"]);
        let found = Components::of(&picture, 128.0);
        found.erase(&found.list[0], &mut picture, 1, [0, 0, 5, 2]);
        assert_eq!(picture, page(&["....#", "....#", "#...#"]));
    }
}
