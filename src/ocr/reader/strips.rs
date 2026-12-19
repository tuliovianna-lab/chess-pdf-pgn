//! The lines as the text network sees them.

use super::Batching;
use super::network::Tensor;
use crate::ocr::imaging::{Gray, resize_area, resize_linear};
use crate::ocr::page::Area;
use crate::ocr::structure::median;

/// Height of every line, in pixels.
const HEIGHT: usize = 48;
/// The network gives one answer for this many columns.
pub(super) const STRIDE: usize = 8;

/// A line cut out of the page, with the height that the network expects.
#[derive(Clone, Debug)]
pub struct Strip {
    /// The line, dark on light.
    pub image: Gray,
    left: i32,
    scale: f64,
}

impl Strip {
    /// Cuts a line out of a page, with a little of what is around it.
    pub fn new(page: &Gray, [x0, y0, x1, y1]: Area) -> Self {
        let margin = (f64::from(y1 - y0) * 0.12).max(3.0) as i32;
        let part = page.crop([x0 - margin, y0 - margin, x1 + margin, y1 + margin]);
        let scale = part.height as f64 / HEIGHT as f64;
        let width = ((part.width * HEIGHT) as f64 / part.height as f64).round_ties_even() as usize;
        let width = width.max(2 * STRIDE);
        let image =
            if part.height > HEIGHT { resize_area(&part, width, HEIGHT) } else { resize_linear(&part, width, HEIGHT) };
        Self { image, left: (x0 - margin).max(0), scale }
    }

    /// The column of the page in the middle of an answer of the network.
    pub fn column(&self, step: usize) -> f64 {
        f64::from(self.left) + (step as f64 + 0.5) * STRIDE as f64 * self.scale
    }
}

/// Puts lines of different widths together, filling them with white, from -1 for black to 1 for white.
pub(super) fn batch(images: &[&Gray], batching: Batching) -> Tensor {
    let widest = images.iter().map(|i| i.width).max().unwrap_or(STRIDE);
    let width = widest.next_multiple_of(batching.step);
    let lines = if batching.full { batching.lines.max(images.len()) } else { images.len() };
    let mut data = Vec::with_capacity(lines * HEIGHT * width);
    for image in images {
        for y in 0..HEIGHT {
            data.extend(image.row(y).iter().map(|&v| f32::from(v) / 127.5 - 1.0));
            data.resize(data.len() + width - image.width, 1.0);
        }
    }
    data.resize(lines * HEIGHT * width, 1.0);
    Tensor { shape: vec![lines, 1, HEIGHT, width], data }
}

/// A line without tall letters ("now...") is low, and would be read enlarged: gives it the usual height.
pub fn with_headroom(lines: &[Area], page: &Gray) -> Vec<Area> {
    let Some(usual) = median(lines.iter().map(|l| f64::from(l[3] - l[1])).collect()) else { return Vec::new() };
    lines
        .iter()
        .map(|&[x0, mut y0, x1, y1]| {
            let height = f64::from(y1 - y0);
            // a longer one is just smaller print
            if 0.4 * usual < height && height < 0.85 * usual && f64::from(x1 - x0) < 5.0 * usual {
                let goal = (y1 - usual as i32).max(0);
                let above = page.crop([x0, goal, x1, y0]);
                let inked = (0..above.height).rev().find(|&y| above.row(y).iter().any(|&v| v < 160));
                y0 = inked.map_or(goal, |y| goal + y as i32 + 2);
            }
            [x0, y0, x1, y1]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_lines_get_the_usual_height() {
        let mut page = Gray::new(800, 400, 255);
        let lines = [[10, 10, 700, 40], [10, 60, 700, 90], [10, 120, 80, 136]];
        assert_eq!(with_headroom(&lines, &page)[2], [10, 106, 80, 136]);
        page.fill([20, 100, 30, 110], 0); // the tail of a letter of the line above
        assert_eq!(with_headroom(&lines, &page), [lines[0], lines[1], [10, 111, 80, 136]]);
    }

    #[test]
    fn lines_are_batched_with_white() {
        let page = Gray::new(300, 100, 0);
        let (short, long) = (Strip::new(&page, [10, 10, 60, 50]), Strip::new(&page, [10, 10, 110, 50]));
        assert_eq!((short.image.width, short.image.height), (58, 48));
        let batch = batch(&[&short.image, &long.image], Batching { lines: 3, step: 64, full: true });
        assert_eq!(batch.shape, [3, 1, 48, 128]);
        assert_eq!((batch.data[0], batch.data[57], batch.data[58]), (-1.0, -1.0, 1.0));
        assert_eq!((short.column(0), short.left), (6.0 + 4.0 * 48.0 / 48.0, 6));
    }
}
