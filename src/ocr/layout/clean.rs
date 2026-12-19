//! White paper, without rules, boxes and stains.

use std::collections::HashSet;

use crate::ocr::imaging::{
    Component, Components, Contour, Gray, close_square, gaussian, gaussian_kernel, reduce, resize_linear,
};

/// Ink threshold of the page, kept within limits for the almost empty ones.
pub fn ink_threshold(page: &Gray) -> f64 {
    f64::from(page.ink_level()).clamp(90.0, 190.0)
}

/// Makes the paper white: removes grey backgrounds and the shadow of the book fold. Black areas are left alone.
pub fn flatten(page: &Gray, dpi: f64) -> Gray {
    let size = (0.16 * dpi * 0.25) as usize | 1;
    let sigma = 0.3 * ((size as f64 - 1.0) * 0.5 - 1.0) + 0.8;
    let paper = gaussian(&close_square(&reduce(page, 4), size), &gaussian_kernel(size, sigma));
    let paper = resize_linear(&paper, page.width, page.height);
    // what each grey level becomes on each kind of paper
    let table: Vec<u8> = (0..256_u32)
        .flat_map(|paper| {
            let gain = 250.0 / paper.max(1) as f32;
            (0..256_u32).map(move |v| if paper > 110 { (v as f32 * gain).min(255.0) as u8 } else { v as u8 })
        })
        .collect();
    let level = |(&v, &p): (&u8, &u8)| table[usize::from(p) << 8 | usize::from(v)];
    Gray { width: page.width, height: page.height, data: page.data.iter().zip(&paper.data).map(level).collect() }
}

/// Erases rules, frames and stains; black boxes with white text are inverted into normal text.
pub fn clean(page: &Gray, dpi: f64) -> Gray {
    let mut page = page.clone();
    let level = ink_threshold(&page);
    let marks = Components::of(&page, level);
    let level = level.ceil() as u8;
    let size = |c: &Component| (f64::from(c.w), f64::from(c.h), f64::from(c.area));

    // an underline that touches the letters: erase only the stroke, never the move
    let mut touched = HashSet::new();
    for (i, c) in marks.list.iter().enumerate() {
        let (w, h, area) = size(c);
        if w > 0.3 * dpi
            && 0.05 * dpi <= h
            && h < 0.4 * dpi
            && area < 0.55 * w * h
            && erase_underline(&mut page, &marks, c, (0.25 * dpi) as i32, level)
        {
            touched.insert(i);
        }
    }
    for c in &marks.list {
        let (w, h, area) = size(c);
        let [x0, _, x1, _] = c.bounds();
        let cut = x0 == 0 || x1 == page.width as i32; // by the edge of the page
        if (w - h).abs() < if cut { 0.4 } else { 0.2 } * h
            && h > 0.15 * dpi
            && h < 0.5 * dpi
            && area < 0.25 * w * h
            && is_ring(&marks.mask(c), cut)
        {
            marks.erase(c, &mut page, 2, c.bounds()); // circle around a number
        }
    }

    let is_big = |c: &Component| f64::from(c.w.max(c.h)) > 0.5 * dpi;
    let mut big: Vec<&Component> =
        marks.list.iter().enumerate().filter(|(i, c)| !touched.contains(i) && is_big(c)).map(|(_, c)| c).collect();
    big.sort_by_key(|c| std::cmp::Reverse(i64::from(c.w) * i64::from(c.h)));
    let halo = ((0.02 * dpi) as i32).max(3); // the greyish outline left around erased shapes
    let height = page.height as f64;
    for c in big {
        let (w, h, area) = size(c);
        let [x0, y0, x1, y1] = c.bounds();
        let around = [x0 - halo, y0 - halo, x1 + halo, y1 + halo];
        if area > 0.55 * w * h && 0.1 * dpi < h && h < 0.6 * height && w > dpi {
            // a black box; its border would become a rule: drop it
            let border = ((0.03 * dpi) as i32).max(3);
            let mut inside = page.crop([x0 + border, y0 + border, x1 - border, y1 - border]);
            inside.data.iter_mut().for_each(|v| *v = 255 - *v);
            page.fill(around, 255);
            paste(&mut page, &inside, (x0 + border) as usize, (y0 + border) as usize);
        } else if h < 0.05 * dpi || w < 0.05 * dpi {
            // a rule, or an underline with only the dots of "14...h5" on it
            let dotted = h >= 0.015 * dpi && w > h && area < 0.55 * w * h;
            if !(dotted && erase_underline(&mut page, &marks, c, (0.25 * dpi) as i32, level)) {
                page.fill([x0, y0, x1, y1], 255);
            }
        } else if h > 0.9 * dpi && 0.75 < w / h && w / h < 1.33 {
            page.fill(around, 255); // framed board
        } else if w.max(h) > 0.8 * dpi {
            marks.erase(c, &mut page, halo, around); // frame with text inside, or a stain: only its own ink
        }
    }
    page
}

fn paste(page: &mut Gray, part: &Gray, x: usize, y: usize) {
    for row in 0..part.height {
        page.row_mut(y + row)[x..x + part.width].copy_from_slice(part.row(row));
    }
}

/// Erases the parts of a mark that are straight for at least `length` pixels, and says whether there were any.
///
/// The greyish edge of the stroke goes too, but not what stands on it: the dots of "14...h5" are hardly taller.
fn erase_underline(page: &mut Gray, marks: &Components, c: &Component, length: i32, level: u8) -> bool {
    let [x0, y0, x1, y1] = c.bounds();
    let mut erased = Vec::new();
    for r in marks.runs(c) {
        // a stroke that ends with the mark may go on beyond it
        let hidden = i32::from(r.x0 == x0) + i32::from(r.x1 == x1);
        if r.x1 - r.x0 < length - hidden * (length / 2) {
            continue;
        }
        erased.push([r.x0, r.y, r.x1, (r.y + 3).min(y1)]);
        if r.y - 2 <= y0 {
            erased.push([r.x0, y0, r.x1, r.y]);
            continue;
        }
        let above = page.row((r.y - 3) as usize);
        for x in (r.x0..r.x1).filter(|&x| above[x as usize] >= level) {
            erased.push([x, r.y - 2, x + 1, r.y]);
        }
    }
    for &area in &erased {
        page.fill(area, 255);
    }
    !erased.is_empty()
}

/// A circle, perhaps oval or cut by the edge of the page, with nothing in the middle that is part of it.
fn is_ring(mask: &Gray, cut: bool) -> bool {
    let (w, h) = (mask.width as i32, mask.height as i32);
    let share = Contour::of(mask).area() / f64::from(w * h);
    (cut || 0.72 < share && share < 0.82)
        && mask.crop([w / 4, h / 4, 3 * w / 4, 3 * h / 4]).data.iter().all(|&v| v == 0)
}

#[cfg(test)]
mod tests {
    use super::super::DPI;
    use super::*;

    /// Marks that look like letters to the cleaner: short, and with white inside.
    fn letters(page: &mut Gray, x: i32, y: i32, count: i32, ink: u8, paper: u8) {
        for x in (0..count).map(|i| x + 30 * i) {
            page.fill([x, y, x + 20, y + 32], ink);
            page.fill([x + 6, y + 6, x + 14, y + 26], paper);
        }
    }

    fn ink(page: &Gray) -> usize {
        page.data.iter().filter(|&&v| v < 128).count()
    }

    #[test]
    fn a_black_box_is_inverted_and_a_stain_erased() {
        let mut page = Gray::new(1200, 1500, 255);
        page.fill([200, 300, 1000, 420], 0);
        letters(&mut page, 260, 340, 15, 255, 0);
        page.fill([0, 100, 25, 1400], 0); // stain in the margin
        let out = clean(&page, DPI);
        let mut expected = Gray::new(1200, 1500, 255);
        letters(&mut expected, 260, 340, 15, 0, 255);
        assert!(out == expected);
    }

    #[test]
    fn an_underline_goes_and_the_letters_stay() {
        let mut page = Gray::new(900, 600, 255);
        letters(&mut page, 100, 270, 11, 0, 255);
        let before = ink(&page);
        page.fill([95, 300, 430, 303], 0); // touches the base of the letters
        let left = ink(&clean(&page, DPI)) as f64 / before as f64;
        assert!(0.8 < left && left <= 1.0, "{left}");
    }

    #[test]
    fn dots_on_an_underline_stay() {
        let mut page = Gray::new(900, 600, 255);
        letters(&mut page, 100, 270, 4, 0, 255);
        for x in [225, 237, 249] {
            page.fill([x, 297, x + 5, 302], 0);
        }
        let expected = page.clone();
        page.fill([95, 302, 400, 304], 0);
        assert!(clean(&page, DPI) == expected);
    }

    #[test]
    fn dots_alone_on_an_underline_stay() {
        let mut page = Gray::new(900, 600, 255);
        letters(&mut page, 100, 266, 4, 0, 255); // the letters do not touch it
        for x in [225, 237, 249] {
            page.fill([x, 295, x + 5, 301], 0);
        }
        let expected = page.clone();
        page.fill([95, 301, 400, 303], 0);
        assert!(clean(&page, DPI) == expected);
    }

    #[test]
    fn a_circle_around_a_number() {
        // round, oval, and cut by the edge of the page
        for (centre, width) in [(300, 40.0), (300, 34.0), (570, 40.0)] {
            let mut page = Gray::new(600, 600, 255);
            for (x, y) in (0..600).flat_map(|x| (0..600).map(move |y| (x, y))) {
                let distance = (f64::from(x - centre) / width).hypot(f64::from(y - 300) / 40.0);
                if (0.95..1.05).contains(&distance) {
                    page.fill([x, y, x + 1, y + 1], 0);
                }
            }
            letters(&mut page, centre - 10, 284, 1, 0, 255);
            let mut expected = Gray::new(600, 600, 255);
            letters(&mut expected, centre - 10, 284, 1, 0, 255);
            assert!(clean(&page, DPI) == expected, "{centre} {width}");
        }
    }

    #[test]
    fn grey_paper_becomes_white() {
        let mut page = Gray::new(900, 900, 190);
        letters(&mut page, 200, 430, 10, 20, 190);
        let out = flatten(&page, DPI);
        assert!(out.crop([0, 50, 900, 200]).data.iter().all(|&v| v > 240));
        assert!(out.crop([200, 430, 450, 460]).data.iter().any(|&v| v < 60));
    }
}
