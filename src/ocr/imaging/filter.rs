//! Filters that look at the surroundings of each pixel.

use super::{Gray, Plane};

/// Removes everything dark that is thinner than `size`, an odd number: what is left is the paper.
pub fn close_square(page: &Gray, size: usize) -> Gray {
    let widest = extreme::<true>(page, size / 2);
    extreme::<false>(&widest, size / 2)
}

/// The lightest (or the darkest) pixel up to `reach` pixels away, in a square. The outside of the page does not count.
fn extreme<const LIGHTEST: bool>(page: &Gray, reach: usize) -> Gray {
    let pick = |a: u8, b: u8| if LIGHTEST { a.max(b) } else { a.min(b) };
    let neutral = if LIGHTEST { 0 } else { 255 };
    let (w, h, size) = (page.width, page.height, 2 * reach + 1);
    if w == 0 || h == 0 {
        return page.clone();
    }

    // van Herk's method: a window is the end of one block and the start of the next
    let mut across = Gray::new(w, h, neutral);
    let padded = w + 2 * reach;
    let (mut line, mut ahead, mut behind) = (vec![neutral; padded], vec![0; padded], vec![0; padded]);
    for y in 0..h {
        line[reach..reach + w].copy_from_slice(page.row(y));
        for i in 0..padded {
            ahead[i] = if i % size == 0 { line[i] } else { pick(ahead[i - 1], line[i]) };
        }
        for i in (0..padded).rev() {
            behind[i] = if i % size == size - 1 || i == padded - 1 { line[i] } else { pick(behind[i + 1], line[i]) };
        }
        for (x, v) in across.row_mut(y).iter_mut().enumerate() {
            *v = pick(behind[x], ahead[x + size - 1]);
        }
    }

    // the same for the columns, a whole row at a time
    let padded = h + 2 * reach;
    let row_at = |i: usize| (reach..reach + h).contains(&i).then(|| across.row(i - reach));
    let mut ahead = Gray::new(w, padded, neutral);
    let mut behind = Gray::new(w, padded, neutral);
    for i in 0..padded {
        let (done, rest) = ahead.data.split_at_mut(i * w);
        if let Some(row) = row_at(i) {
            rest[..w].copy_from_slice(row);
        }
        if i % size != 0 {
            rest[..w].iter_mut().zip(&done[(i - 1) * w..]).for_each(|(v, &p)| *v = pick(*v, p));
        }
    }
    for i in (0..padded).rev() {
        let (rest, done) = behind.data.split_at_mut((i + 1) * w);
        let here = &mut rest[i * w..];
        if let Some(row) = row_at(i) {
            here.copy_from_slice(row);
        }
        if i % size != size - 1 && i != padded - 1 {
            here.iter_mut().zip(&done[..w]).for_each(|(v, &p)| *v = pick(*v, p));
        }
    }
    let mut out = across;
    for y in 0..h {
        let (a, b) = (behind.row(y), ahead.row(y + size - 1));
        out.row_mut(y).iter_mut().zip(a.iter().zip(b)).for_each(|(v, (&a, &b))| *v = pick(a, b));
    }
    out
}

/// Weights of a Gaussian filter with an odd number of them.
pub fn gaussian_kernel(size: usize, sigma: f64) -> Vec<f32> {
    let centre = (size / 2) as f64;
    let weights: Vec<f64> = (0..size).map(|i| (-(i as f64 - centre).powi(2) / (2.0 * sigma * sigma)).exp()).collect();
    let total: f64 = weights.iter().sum();
    weights.iter().map(|w| (w / total) as f32).collect()
}

/// Softens an image. Outside it, the pixels are the ones inside, as in a mirror.
pub fn gaussian(page: &Gray, kernel: &[f32]) -> Gray {
    let (w, h, reach) = (page.width, page.height, kernel.len() / 2);
    if w == 0 || h == 0 {
        return page.clone();
    }
    let mut across = Plane::new(w, h, 0.0_f32);
    let mut line = vec![0.0_f32; w + 2 * reach];
    for y in 0..h {
        for (i, v) in line.iter_mut().enumerate() {
            *v = f32::from(page.row(y)[mirror(i as i32 - reach as i32, w)]);
        }
        let out = across.row_mut(y);
        for (k, &weight) in kernel.iter().enumerate() {
            out.iter_mut().zip(&line[k..]).for_each(|(o, &v)| *o += weight * v);
        }
    }
    let mut out = Gray::new(w, h, 0);
    let mut sum = vec![0.0_f32; w];
    for y in 0..h {
        sum.fill(0.0);
        for (k, &weight) in kernel.iter().enumerate() {
            let row = across.row(mirror(y as i32 + k as i32 - reach as i32, h));
            sum.iter_mut().zip(row).for_each(|(o, &v)| *o += weight * v);
        }
        out.row_mut(y).iter_mut().zip(&sum).for_each(|(o, &v)| *o = (v + 0.5) as u8);
    }
    out
}

/// The pixel inside the image that corresponds to one outside; the edge is not repeated.
fn mirror(at: i32, size: usize) -> usize {
    let last = size as i32 - 1;
    if last == 0 {
        return 0;
    }
    let at = at.rem_euclid(2 * last);
    at.min(2 * last - at) as usize
}

/// How much each point looks like a corner of four squares: one diagonal pair dark, the other light.
///
/// Each square is compared over `arm` pixels; the outside of the image counts as zero.
pub fn checker_corners(dark: &Plane<f32>, arm: usize) -> Plane<f32> {
    let (w, h) = (dark.width, dark.height);
    // in a row: the `arm` pixels to the left less the `arm` pixels to the right
    let mut across = Plane::new(w, h, 0.0_f32);
    let mut sums = vec![0.0_f32; w + 2 * arm + 1];
    for y in 0..h {
        let mut total = 0.0;
        for (x, &v) in dark.row(y).iter().enumerate() {
            total += v;
            sums[arm + x + 1] = total;
        }
        sums[arm + w..].fill(total);
        let at = |from: usize| &sums[from..from + w];
        let (left, here, next, right) = (at(0), at(arm), at(arm + 1), at(2 * arm + 1));
        for (x, o) in across.row_mut(y).iter_mut().enumerate() {
            *o = (here[x] - left[x]) - (right[x] - next[x]);
        }
    }
    // the same for the columns, with sums that move down one row at a time
    let scale = 1.0 / (2 * arm * arm) as f32;
    let mut out = Plane::new(w, h, 0.0_f32);
    let (mut above, mut below) = (vec![0.0_f32; w], vec![0.0_f32; w]);
    let add = |sum: &mut [f32], y: usize, sign: f32| {
        if y < h {
            sum.iter_mut().zip(across.row(y)).for_each(|(s, &v)| *s += sign * v);
        }
    };
    for y in 1..=arm {
        add(&mut below, y, 1.0);
    }
    for y in 0..h {
        for (x, o) in out.row_mut(y).iter_mut().enumerate() {
            *o = (above[x] - below[x]) * scale;
        }
        add(&mut above, y, 1.0);
        if y >= arm {
            add(&mut above, y - arm, -1.0);
        }
        add(&mut below, y + 1, -1.0);
        add(&mut below, y + 1 + arm, 1.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_removes_thin_ink_only() {
        let mut page = Gray::new(60, 50, 200);
        page.fill([10, 5, 13, 45], 0); // 3 pixels wide
        page.fill([30, 10, 50, 40], 0);
        let mut expected = Gray::new(60, 50, 200);
        expected.fill([30, 10, 50, 40], 0);
        assert_eq!(close_square(&page, 9), expected);
    }

    #[test]
    fn softening_keeps_a_flat_image() {
        let kernel = gaussian_kernel(13, 2.3);
        let page = Gray::new(40, 5, 137);
        assert_eq!(gaussian(&page, &kernel), page);
    }

    #[test]
    fn corners_of_squares_answer_most() {
        let mut dark = Plane::new(40, 40, 0.0);
        dark.fill([0, 0, 20, 20], 1.0);
        dark.fill([20, 20, 40, 40], 1.0);
        let found = checker_corners(&dark, 6);
        let slow = |x: i32, y: i32| {
            let mut sum = 0.0;
            for (dx, dy) in (-6..=6).flat_map(|dx| (-6..=6).map(move |dy| (dx, dy))) {
                if (0..40).contains(&(x + dx)) && (0..40).contains(&(y + dy)) {
                    sum += (dx * dy).signum() as f32 * dark.at((x + dx) as usize, (y + dy) as usize);
                }
            }
            sum / 72.0
        };
        for (x, y) in (0..40).flat_map(|x| (0..40).map(move |y| (x, y))) {
            assert!((found.at(x, y) - slow(x as i32, y as i32)).abs() < 1e-4, "{x} {y}");
        }
        assert!(found.at(20, 20) > 0.7 && found.at(10, 20).abs() < 0.2);
    }
}
