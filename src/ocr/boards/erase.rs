//! Removes the diagrams, so that their pieces and coordinates are not read as text.

use std::collections::BTreeSet;

use super::Board;
use crate::ocr::imaging::{Component, Components, Contour, Gray};
use crate::ocr::page::Side;
use crate::ocr::structure::median;

/// A mark, in decimals.
#[derive(Clone, Copy, Debug)]
struct Mark {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    area: f64,
}

impl From<&Component> for Mark {
    fn from(c: &Component) -> Self {
        Self { x: c.x.into(), y: c.y.into(), w: c.w.into(), h: c.h.into(), area: c.area.into() }
    }
}

impl Mark {
    fn right(&self) -> f64 {
        self.x + self.w
    }

    fn bottom(&self) -> f64 {
        self.y + self.h
    }

    fn centre(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// Paints boards, their frames, coordinates and move markers white. Returns the side to move of each board.
pub fn erase_boards(page: &mut Gray, boards: &[Board]) -> Vec<Option<Side>> {
    if boards.is_empty() {
        return Vec::new();
    }
    for b in boards {
        let m = 0.06 * b.square();
        page.fill([(b.x - m) as i32, (b.y - m) as i32, (b.right() + m) as i32, (b.bottom() + m) as i32], 255);
    }
    let found = Components::of(page, 150.0);
    let marks: Vec<Mark> = found.list.iter().map(Mark::from).collect();
    let mut drop: BTreeSet<usize> = BTreeSet::new();
    let mut sides = Vec::new();
    for b in boards {
        drop.extend(marks.iter().enumerate().filter(|(_, m)| is_frame(m, b)).map(|(i, _)| i));
        drop.extend(coordinates(&marks, b));
        let marker = marker(&found, &marks, b);
        sides.push(marker.map(|m| m.0));
        drop.extend(marker.map(|m| m.1));
    }
    let whole = [0, 0, page.width as i32, page.height as i32];
    for i in drop {
        found.erase(&found.list[i], page, 3, whole);
    }
    sides
}

fn is_frame(m: &Mark, b: &Board) -> bool {
    let s = b.square();
    let within = |margin: f64| {
        m.x > b.x - margin * s
            && m.y > b.y - margin * s
            && m.right() < b.right() + margin * s
            && m.bottom() < b.bottom() + margin * s
    };
    let long = m.w > 1.5 * s || m.h > 1.5 * s;
    let thin = m.w < 0.3 * s || m.h < 0.3 * s || m.w > 7.0 * s && m.h > 7.0 * s;
    // pieces of a broken frame, corners included: too close to the board to be text
    within(0.6) && long && thin || within(0.25)
}

/// One side of a board, where coordinates may be.
struct Edge {
    /// Coordinates stand one above the other, not side by side.
    vertical: bool,
    start: f64,
    step: f64,
    near: f64,
    far: f64,
    /// Where the neighbouring text would be: to the left or to the right.
    text: Option<bool>,
}

/// The marks that are coordinates of the board: one small mark in front of most rows or columns.
fn coordinates(marks: &[Mark], b: &Board) -> Vec<usize> {
    let s = b.square();
    let small = |m: &Mark| m.w < 0.62 * s && m.h < 0.75 * s && m.h > 0.12 * s;
    let small: Vec<(usize, &Mark)> = marks.iter().enumerate().filter(|(_, m)| small(m)).collect();
    let (close, away) = (0.08 * s, 1.3 * s);
    let edge = |vertical, near, far, text| {
        let (start, step) = if vertical { (b.y, b.sy) } else { (b.x, b.sx) };
        Edge { vertical, start, step, near, far, text }
    };
    let edges = [
        edge(true, b.x - away, b.x - close, Some(false)),
        edge(true, b.right() + close, b.right() + away, Some(true)),
        edge(false, b.y - away, b.y - close, None),
        edge(false, b.bottom() + close, b.bottom() + away, None),
    ];
    let mut found = Vec::new();
    for e in edges {
        let place = |m: &Mark| {
            let (x, y) = m.centre();
            if e.vertical { (y, x) } else { (x, y) }
        };
        let mut band: Vec<(usize, f64, f64)> = small
            .iter()
            .map(|(i, m)| (*i, place(m).0, place(m).1))
            .filter(|&(_, along, across)| {
                across > e.near && across < e.far && along > e.start && along < e.start + 8.0 * e.step
            })
            .collect();
        if band.len() < 6 {
            continue;
        }
        let centre = median(band.iter().map(|b| b.2).collect()).unwrap_or(0.0);
        band.retain(|b| (b.2 - centre).abs() < 0.3 * s);
        // the first letters of the next column also stand one above the other, but each has its word right beside it
        if let Some(to_the_right) = e.text
            && band.iter().filter(|b| touches_text(marks, b.0, to_the_right, 0.15 * s)).count() >= 3
        {
            continue;
        }
        // text under a diagram also has small marks, but many per square and off centre
        let slots: BTreeSet<i32> = band
            .iter()
            .map(|b| (b.1 - e.start) / e.step)
            .filter(|slot| (slot.fract() - 0.5).abs() < 0.27)
            .map(|slot| slot as i32)
            .collect();
        if slots.len() >= 6 && band.len() <= 11 {
            found.extend(band.iter().map(|b| b.0));
        }
    }
    found
}

/// Is there another mark on the same line, right after mark `i` or right before it?
fn touches_text(marks: &[Mark], i: usize, to_the_right: bool, gap: f64) -> bool {
    let a = marks[i];
    marks.iter().enumerate().any(|(j, m)| {
        let away = if to_the_right { m.x - a.right() } else { a.x - m.right() };
        j != i
            && away > -0.3 * a.w
            && away < gap
            && m.y < a.bottom()
            && m.bottom() > a.y
            && m.h > 0.3 * a.h
            && m.h < 3.0 * a.h
    })
}

/// Side to move, from the mark beside the board: filled is black, an outline is white. Also the index of the mark.
fn marker(found: &Components, marks: &[Mark], b: &Board) -> Option<(Side, usize)> {
    let s = b.square();
    let size = 0.25 * s..s;
    for (i, m) in marks.iter().enumerate() {
        if !(m.w > size.start && m.w < size.end && m.h > size.start && m.h < size.end) {
            continue;
        }
        let shape = m.w / m.h;
        if !(0.75 < shape && shape < 1.33) || m.y < b.y - 1.2 * s || m.bottom() > b.y + 8.4 * b.sy {
            continue;
        }
        let (after, before) = (m.x - b.right(), b.x - m.right());
        let beside = after > 0.0 && after < 0.9 * s || before > 0.0 && before < 1.6 * s;
        // over the right corner: only triangles
        let above = m.bottom() < b.y && m.x > b.x + 6.5 * b.sx && m.right() < b.x + 8.3 * b.sx;
        if !(above || beside && m.y > b.y - 0.2 * s) || is_part_of_a_word(marks, m, s) || has_something_inside(marks, m)
        {
            continue;
        }
        if let Some(side) = side_of(&found.mask(&found.list[i]), above) {
            return Some((side, i));
        }
    }
    None
}

fn is_part_of_a_word(marks: &[Mark], m: &Mark, s: f64) -> bool {
    let (x, y) = m.centre();
    let near = |o: &&Mark| {
        (o.centre().0 - x).abs() < (o.w + m.w) / 2.0 + 0.35 * s
            && (o.centre().1 - y).abs() < m.h / 2.0
            && o.w < 4.0 * s
            && o.area > 0.02 * s * s
    };
    marks.iter().filter(near).count() > 1
}

/// A circle around the number of an exercise is not a marker.
fn has_something_inside(marks: &[Mark], m: &Mark) -> bool {
    marks.iter().any(|o| o.x > m.x && o.y > m.y && o.right() < m.right() && o.bottom() < m.bottom() && o.h > 0.25 * m.h)
}

fn side_of(mask: &Gray, above: bool) -> Option<Side> {
    let outline = Contour::of(mask);
    let area = outline.area();
    let corners = outline.corners(0.06 * outline.length());
    let is_round = || outline.corners(0.03 * outline.length()) > 5;
    let hull = outline.hull_area();
    let (w, h) = (mask.width as f64, mask.height as f64);
    let share = area / (w * h);
    let triangle = corners == 3 && 0.4 < share && share < 0.62;
    let square = corners == 4 && share > 0.85;
    let disc = 0.66 < share && share < 0.85 && 0.93 < w / h && w / h < 1.07 && is_round();
    let solid = area / hull;
    if hull == 0.0 || !(triangle && solid > 0.86 || !above && (square || disc) && solid > 0.94) {
        return None;
    }
    let ink = mask.data.iter().filter(|&&v| v != 0).count() as f64 / area.max(1.0);
    if ink > 0.85 {
        Some(Side::Black)
    } else if ink < 0.6 {
        Some(Side::White)
    } else {
        None
    }
}
