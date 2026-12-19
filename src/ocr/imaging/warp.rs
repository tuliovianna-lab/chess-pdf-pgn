//! Turning a page and cutting a board out of it.

use super::{Gray, Plane};

/// How the value between pixels is found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    /// From the 4 nearest pixels.
    Linear,
    /// From the 16 nearest pixels, sharper.
    Cubic,
}

/// Turns an image around its centre, counterclockwise, by an angle in degrees. The new corners are white.
pub fn rotate(page: &Gray, degrees: f64) -> Gray {
    let (w, h) = (page.width, page.height);
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let mut out = Gray::new(w, h, 255);
    let fixed = |v: f64| (v * 65536.0).round() as i64;
    let pixel = |x: i64, y: i64| {
        if x >= 0 && y >= 0 && x < w as i64 && y < h as i64 { i64::from(page.at(x as usize, y as usize)) } else { 255 }
    };
    for y in 0..h {
        // where each pixel of the row comes from, in 1/65536 of a pixel
        let dy = y as f64 - cy;
        let (mut sx, mut sy) = (fixed(cx - cos * cx - sin * dy), fixed(cy - sin * cx + cos * dy));
        let (step_x, step_y) = (fixed(cos), fixed(sin));
        for o in out.row_mut(y) {
            let (x0, y0) = (sx >> 16, sy >> 16);
            let (fx, fy) = ((sx & 0xffff) >> 5, (sy & 0xffff) >> 5); // 11 bits
            let (a, b, c, d) = if x0 >= 0 && y0 >= 0 && x0 + 1 < w as i64 && y0 + 1 < h as i64 {
                let at = y0 as usize * w + x0 as usize;
                let (above, below) = (&page.data[at..at + 2], &page.data[at + w..at + w + 2]);
                (i64::from(above[0]), i64::from(above[1]), i64::from(below[0]), i64::from(below[1]))
            } else {
                (pixel(x0, y0), pixel(x0 + 1, y0), pixel(x0, y0 + 1), pixel(x0 + 1, y0 + 1))
            };
            let above = a * (2048 - fx) + b * fx;
            let below = c * (2048 - fx) + d * fx;
            *o = ((above * (2048 - fy) + below * fy + (1 << 21)) >> 22) as u8;
            sx += step_x;
            sy += step_y;
        }
    }
    out
}

/// Weights of the 4 pixels around a point that is `part` of the way between the two in the middle.
fn cubic(part: f32) -> [f32; 4] {
    const A: f32 = -0.75;
    let near = |d: f32| ((A + 2.0) * d - (A + 3.0)) * d * d + 1.0;
    let far = |d: f32| ((A * d - 5.0 * A) * d + 8.0 * A) * d - 4.0 * A;
    [far(part + 1.0), near(part), near(1.0 - part), far(2.0 - part)]
}

/// Cuts out a square of `size` pixels, whose left top corner is at `(x, y)` and whose pixels are `step` apart in the
/// image. Outside the image everything is `outside`.
pub fn sample_board<T: Copy + Into<f32>>(
    image: &Plane<T>,
    (x, y): (f64, f64),
    step: (f64, f64),
    size: usize,
    how: Interpolation,
    outside: f32,
) -> Plane<f32> {
    // the axes are independent: first all the columns of the rows that are needed, then the rows
    let taps = |start: f64, step: f64| -> Vec<(i32, [f32; 4])> {
        (0..size)
            .map(|i| {
                let at = start + i as f64 * step;
                let part = (at - at.floor()) as f32;
                let weights = match how {
                    Interpolation::Linear => [0.0, 1.0 - part, part, 0.0],
                    Interpolation::Cubic => cubic(part),
                };
                (at.floor() as i32 - 1, weights)
            })
            .collect()
    };
    let (across, down) = (taps(x, step.0), taps(y, step.1));
    let (first, last) = (down[0].0, down[size - 1].0 + 4);
    let mut rows = Plane::new(size, (last - first) as usize, outside);
    for (i, y) in (first..last).enumerate() {
        if y < 0 || y as usize >= image.height {
            continue;
        }
        let row = image.row(y as usize);
        for (o, (start, weights)) in rows.row_mut(i).iter_mut().zip(&across) {
            let value = |x: i32| row.get(x.max(0) as usize).filter(|_| x >= 0).map_or(outside, |&v| v.into());
            *o = weights.iter().zip(*start..).map(|(w, x)| w * value(x)).sum();
        }
    }
    let mut out = Plane::new(size, size, 0.0);
    for (y, (start, weights)) in down.iter().enumerate() {
        for (weight, from) in weights.iter().zip((start - first) as usize..) {
            out.row_mut(y).iter_mut().zip(rows.row(from)).for_each(|(o, &v)| *o += weight * v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_turn_moves_the_sides() {
        let mut page = Gray::new(201, 101, 255);
        page.fill([0, 49, 201, 52], 0);
        assert_eq!(rotate(&page, 0.0), page);
        let turned = rotate(&page, 2.0); // counterclockwise: the right side goes up
        let middle = |x: usize| {
            let dark: Vec<usize> = (0..101).filter(|&y| turned.at(x, y) < 128).collect();
            dark.iter().sum::<usize>() as f64 / dark.len() as f64
        };
        assert!(middle(190) < 48.5 && middle(10) > 51.5 && (middle(100) - 50.0).abs() < 0.6);
    }

    #[test]
    fn a_board_is_cut_out() {
        let mut page = Gray::new(50, 50, 200);
        page.fill([8, 8, 28, 28], 40);
        for how in [Interpolation::Linear, Interpolation::Cubic] {
            let board = sample_board(&page, (10.0, 10.0), (0.5, 0.5), 30, how, 255.0);
            assert!(board.data.iter().all(|v| (v - 40.0).abs() < 1e-3));
            let edge = sample_board(&page, (45.0, 45.0), (1.0, 1.0), 10, how, 255.0);
            assert!((edge.at(0, 0) - 200.0).abs() < 1e-3 && edge.at(9, 9) == 255.0);
        }
    }
}
