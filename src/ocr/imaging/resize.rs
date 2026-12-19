//! Changing the size of an image.

use super::{Gray, Plane};

/// For each pixel of the result, the pixels it comes from and their weights.
type Taps = Vec<(usize, Vec<f32>)>;

/// Each pixel is the mean of the area that it covers; `scale` is the size of that area.
fn area_taps(from: usize, to: usize, scale: f64) -> Taps {
    (0..to)
        .map(|i| {
            let start = i as f64 * scale;
            let end = (start + scale).min(from as f64);
            let first = (start.floor() as usize).min(from - 1);
            let last = (end.ceil() as usize).clamp(first + 1, from);
            let covered = |p: usize| ((p + 1) as f64).min(end) - (p as f64).max(start);
            // a tiny share of a pixel comes from rounding
            let shares: Vec<f64> =
                (first..last).map(covered).map(|share| if share > 1e-3 { share } else { 0.0 }).collect();
            let total: f64 = shares.iter().sum();
            (first, shares.iter().map(|s| (s / total) as f32).collect())
        })
        .collect()
}

/// Straight lines between the centres of the pixels.
fn linear_taps(from: usize, to: usize) -> Taps {
    let scale = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            let at = ((i as f64 + 0.5) * scale - 0.5).clamp(0.0, (from - 1) as f64);
            let first = (at.floor() as usize).min(from.saturating_sub(2));
            let part = (at - first as f64) as f32;
            (first, if from == 1 { vec![1.0] } else { vec![1.0 - part, part] })
        })
        .collect()
}

fn resample<T: Copy + Into<f32>>(image: &Plane<T>, across: &Taps, down: &Taps) -> Plane<f32> {
    let mut out = Plane::new(across.len(), down.len(), 0.0_f32);
    let mut sum = vec![0.0_f32; image.width];
    for (y, (first, weights)) in down.iter().enumerate() {
        sum.fill(0.0);
        for (i, &weight) in weights.iter().enumerate().filter(|(_, w)| **w > 0.0) {
            sum.iter_mut().zip(image.row(first + i)).for_each(|(s, &v)| *s += weight * v.into());
        }
        for (o, (first, weights)) in out.row_mut(y).iter_mut().zip(across) {
            *o = weights.iter().zip(&sum[*first..]).map(|(w, v)| w * v).sum();
        }
    }
    out
}

fn rounded(image: &Plane<f32>) -> Gray {
    let data = image.data.iter().map(|v| v.round_ties_even() as u8).collect();
    Gray { width: image.width, height: image.height, data }
}

/// Makes an image smaller, to the given size.
pub fn resize_area(image: &Gray, width: usize, height: usize) -> Gray {
    let across = area_taps(image.width, width, image.width as f64 / width as f64);
    let down = area_taps(image.height, height, image.height as f64 / height as f64);
    rounded(&resample(image, &across, &down))
}

/// Makes an image larger, to the given size.
pub fn resize_linear(image: &Gray, width: usize, height: usize) -> Gray {
    rounded(&resample(image, &linear_taps(image.width, width), &linear_taps(image.height, height)))
}

/// Makes an image smaller by a factor below 1.
pub fn shrink<T: Copy + Into<f32>>(image: &Plane<T>, factor: f64) -> Plane<f32> {
    let size = |n: usize| ((n as f64 * factor).round_ties_even() as usize).max(1);
    let taps = |n: usize| area_taps(n, size(n), 1.0 / factor);
    resample(image, &taps(image.width), &taps(image.height))
}

/// Makes an image `times` smaller: each pixel is the mean of a square.
pub fn reduce(image: &Gray, times: usize) -> Gray {
    let size = |n: usize| ((n as f64 / times as f64).round_ties_even() as usize).max(1);
    let (w, h) = (size(image.width), size(image.height));
    let mut out = Gray::new(w, h, 0);
    let mut sums = vec![0_u32; w];
    let whole = image.width / times; // the last column may have less than a square
    for y in 0..h {
        sums.fill(0);
        let rows = y * times..((y + 1) * times).min(image.height);
        for row in rows.clone().map(|r| image.row(r)) {
            for (s, part) in sums.iter_mut().zip(row.chunks(times)) {
                *s += part.iter().map(|&v| u32::from(v)).sum::<u32>();
            }
        }
        for (x, (o, &sum)) in out.row_mut(y).iter_mut().zip(&sums).enumerate() {
            let columns = if x < whole { times } else { image.width - whole * times };
            let count = (rows.len() * columns) as u32;
            *o = ((sum + count / 2) / count) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_the_size() {
        let image = Gray { width: 4, height: 2, data: vec![0, 10, 20, 30, 40, 50, 60, 70] };
        assert_eq!(reduce(&image, 2).data, [25, 45]);
        assert_eq!(resize_area(&image, 2, 1).data, [25, 45]);
        assert_eq!(shrink(&image, 0.5).data, [25.0, 45.0]);
    }

    #[test]
    fn a_flat_image_stays_flat() {
        let image = Gray::new(101, 57, 123);
        assert!(resize_area(&image, 33, 20).data.iter().all(|&v| v == 123));
        assert!(resize_linear(&image, 250, 99).data.iter().all(|&v| v == 123));
        assert!(reduce(&image, 4).data.iter().all(|&v| v == 123));
        assert!(shrink(&image, 0.33).data.iter().all(|&v| (v - 123.0).abs() < 1e-3));
    }

    #[test]
    fn between_two_pixels_the_change_is_even() {
        let image = Gray { width: 2, height: 1, data: vec![0, 100] };
        assert_eq!(resize_linear(&image, 4, 1).data, [0, 25, 75, 100]);
    }
}
