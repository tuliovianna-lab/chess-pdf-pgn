//! The image processing that the reader needs, in plain Rust.

mod components;
mod contour;
mod filter;
mod resize;
mod warp;

pub use components::{Component, Components};
pub use contour::Contour;
pub use filter::{checker_corners, close_square, gaussian, gaussian_kernel};
pub use resize::{reduce, resize_area, resize_linear, shrink};
pub use warp::{Interpolation, rotate, sample_board};

/// An image of one channel.
#[derive(Clone, Debug, PartialEq)]
pub struct Plane<T> {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// The rows, one after the other.
    pub data: Vec<T>,
}

/// A grey image: 0 is black and 255 is white.
pub type Gray = Plane<u8>;

impl<T: Copy> Plane<T> {
    /// An image of one colour.
    pub fn new(width: usize, height: usize, value: T) -> Self {
        Self { width, height, data: vec![value; width * height] }
    }

    /// A row of pixels.
    pub fn row(&self, y: usize) -> &[T] {
        &self.data[y * self.width..(y + 1) * self.width]
    }

    /// A row of pixels, to change.
    pub fn row_mut(&mut self, y: usize) -> &mut [T] {
        &mut self.data[y * self.width..(y + 1) * self.width]
    }

    /// The pixel of column `x` and row `y`.
    pub fn at(&self, x: usize, y: usize) -> T {
        self.data[y * self.width + x]
    }

    /// Paints a rectangle, from left, top to right, bottom. What is outside the image is ignored.
    pub fn fill(&mut self, [x0, y0, x1, y1]: [i32; 4], value: T) {
        let (x0, x1) = (clip(x0, self.width), clip(x1, self.width));
        let (y0, y1) = (clip(y0, self.height), clip(y1, self.height));
        if x0 < x1 {
            for y in y0..y1 {
                self.row_mut(y)[x0..x1].fill(value);
            }
        }
    }

    /// The part inside a rectangle.
    pub fn crop(&self, [x0, y0, x1, y1]: [i32; 4]) -> Self {
        let (x0, x1) = (clip(x0, self.width), clip(x1, self.width));
        let (y0, y1) = (clip(y0, self.height), clip(y1, self.height));
        let width = x1.saturating_sub(x0);
        let mut data = Vec::with_capacity(width * y1.saturating_sub(y0));
        if width > 0 {
            for y in y0..y1 {
                data.extend_from_slice(&self.row(y)[x0..x1]);
            }
        }
        Self { width, height: data.len().checked_div(width).unwrap_or(0), data }
    }
}

fn clip(at: i32, size: usize) -> usize {
    (at.max(0) as usize).min(size)
}

impl Gray {
    /// The grey level that best separates ink from paper (Otsu's method).
    pub fn ink_level(&self) -> u8 {
        let mut histogram = [0_u64; 256];
        for &v in &self.data {
            histogram[usize::from(v)] += 1;
        }
        let total = self.data.len().max(1) as f64;
        let mean = histogram.iter().enumerate().map(|(v, &n)| v as f64 * n as f64).sum::<f64>() / total;
        let (mut weight, mut sum) = (0.0, 0.0);
        let (mut best, mut level) = (0.0, 0);
        for (v, &n) in histogram.iter().enumerate() {
            weight += n as f64 / total;
            sum += v as f64 * n as f64 / total;
            let rest = 1.0 - weight;
            if weight.min(rest) < f64::from(f32::EPSILON) {
                continue;
            }
            let between = sum / weight - (mean - sum) / rest;
            let variance = weight * rest * between * between;
            if variance > best {
                (best, level) = (variance, v as u8);
            }
        }
        level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ink_level_is_between_ink_and_paper() {
        let mut page = Gray::new(100, 100, 240);
        page.fill([10, 10, 40, 40], 20);
        page.fill([50, 10, 60, 40], 40);
        assert!((40..240).contains(&page.ink_level()));
        assert_eq!(Gray::new(5, 5, 255).ink_level(), 0);
    }

    #[test]
    fn rectangles_are_clipped() {
        let mut page = Gray::new(10, 10, 255);
        page.fill([-5, 8, 3, 20], 0);
        assert_eq!(page.data.iter().filter(|&&v| v == 0).count(), 6);
        let part = page.crop([-5, 7, 4, 20]);
        assert_eq!((part.width, part.height), (4, 3));
        assert_eq!(part.row(1), [0, 0, 0, 255]);
        assert_eq!(page.crop([20, 0, 30, 5]).height, 0);
    }
}
