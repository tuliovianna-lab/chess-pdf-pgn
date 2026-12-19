//! Chess diagrams: finding them by their checkered pattern, with or without a frame, erasing them and cutting them out.

mod erase;
mod find;

use crate::ocr::imaging::{Gray, Interpolation, gaussian, gaussian_kernel, sample_board};
use crate::ocr::page::Area;

pub use erase::erase_boards;
pub use find::find_boards;

/// Left top corner and size of a square, in pixels of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Board {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width of a square.
    pub sx: f64,
    /// Height of a square.
    pub sy: f64,
    /// How regular it is: the higher, the surer.
    pub score: f64,
}

impl Board {
    /// The whole board: left, top, right and bottom.
    pub fn area(&self) -> Area {
        [self.x as i32, self.y as i32, self.right() as i32, self.bottom() as i32]
    }

    fn right(&self) -> f64 {
        self.x + 8.0 * self.sx
    }

    fn bottom(&self) -> f64 {
        self.y + 8.0 * self.sy
    }

    /// Mean size of a square.
    fn square(&self) -> f64 {
        (self.sx + self.sy) / 2.0
    }

    /// Area shared with a rectangle, as a fraction of the smaller one.
    fn overlap(&self, x: f64, y: f64, w: f64, h: f64) -> f64 {
        let a = self.right().min(x + w) - self.x.max(x);
        let b = self.bottom().min(y + h) - self.y.max(y);
        a.max(0.0) * b.max(0.0) / (64.0 * self.sx * self.sy).min(w * h)
    }

    /// The board alone, straightened, with squares of `size` pixels.
    pub fn cut(&self, page: &Gray, size: usize) -> Gray {
        let step = (self.sx / size as f64, self.sy / size as f64);
        let sampled = if self.sx > 1.5 * size as f64 {
            let sigma = step.0 / 3.0;
            let kernel = gaussian_kernel((sigma * 6.0 + 1.0).round_ties_even() as usize | 1, sigma);
            // only the surroundings of the board have to be softened
            let margin = kernel.len() as i32 + 4;
            let [x0, y0, x1, y1] = self.area();
            let (x0, y0) = ((x0 - margin).max(0), (y0 - margin).max(0));
            let around = gaussian(&page.crop([x0, y0, x1 + margin, y1 + margin]), &kernel);
            let corner = (self.x - f64::from(x0), self.y - f64::from(y0));
            sample_board(&around, corner, step, 8 * size, Interpolation::Cubic, 255.0)
        } else {
            sample_board(page, (self.x, self.y), step, 8 * size, Interpolation::Cubic, 255.0)
        };
        let data = sampled.data.iter().map(|v| v.round_ties_even() as u8).collect();
        Gray { width: sampled.width, height: sampled.height, data }
    }
}

#[cfg(test)]
mod tests;
