//! How much a page is turned.

use super::clean::ink_threshold;
use crate::ocr::imaging::{Gray, Plane, shrink};

/// The angle, in degrees, at which the horizontal text lines are sharpest; 0 if it makes no difference.
pub fn skew_angle(page: &Gray) -> f64 {
    let level = ink_threshold(page).ceil() as u8;
    let ink = Plane {
        width: page.width,
        height: page.height,
        data: page.data.iter().map(|&v| u8::from(v < level)).collect(),
    };
    let small = shrink(&ink, 0.33);
    let marks = Marks::of(&small);
    let best = sharpest(&marks, (0..17).map(|i| f64::from(i) * 0.25 - 2.0));
    let best = sharpest(&marks, (0..9).map(|i| best - 0.2 + 0.05 * f64::from(i)));
    if best.abs() < 0.1 || marks.sharpness(best) < 1.03 * marks.sharpness(0.0) { 0.0 } else { best }
}

fn sharpest(marks: &Marks, angles: impl Iterator<Item = f64>) -> f64 {
    let mut best = (f64::NEG_INFINITY, 0.0);
    for angle in angles {
        let value = marks.sharpness(angle);
        if value > best.0 {
            best = (value, angle);
        }
    }
    best.1
}

/// The inked pixels of a small page, measured from its centre.
struct Marks {
    height: usize,
    pixels: Vec<(f32, f32, f32)>,
}

impl Marks {
    fn of(page: &Plane<f32>) -> Self {
        let (cx, cy) = (page.width as f32 / 2.0, page.height as f32 / 2.0);
        let mut pixels = Vec::new();
        for y in 0..page.height {
            let inked = page.row(y).iter().enumerate().filter(|(_, v)| **v > 0.0);
            pixels.extend(inked.map(|(x, &v)| (x as f32 - cx, y as f32 - cy, v)));
        }
        Self { height: page.height, pixels }
    }

    /// How much the ink changes from one row to the next, when the page is turned: the most when the rows are the
    /// lines of the text.
    fn sharpness(&self, degrees: f64) -> f64 {
        let (sin, cos) = degrees.to_radians().sin_cos();
        // one more row at each end, for what leaves the page
        let mut rows = vec![0.0_f32; self.height + 3];
        let (sin, cos, centre) = (sin as f32, cos as f32, self.height as f32 / 2.0 + 1.0);
        let last = (self.height + 1) as f32;
        for &(x, y, ink) in &self.pixels {
            let at = (y * cos - x * sin + centre).clamp(0.0, last);
            let row = at as usize;
            let part = at - row as f32;
            rows[row] += ink * (1.0 - part);
            rows[row + 1] += ink * part;
        }
        rows[1..=self.height].windows(2).map(|w| f64::from(w[1] - w[0]).powi(2)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::imaging::rotate;

    #[test]
    fn the_angle_is_found() {
        let mut page = Gray::new(1200, 1500, 255);
        for (line, letter) in (0..25).flat_map(|l| (0..32).map(move |i| (l, i))) {
            page.fill([100 + 30 * letter, 100 + 50 * line, 120 + 30 * letter, 130 + 50 * line], 0);
        }
        assert_eq!(skew_angle(&page), 0.0);
        for angle in [1.0, -0.5] {
            assert!((skew_angle(&rotate(&page, angle)) + angle).abs() < 0.11);
        }
    }
}
