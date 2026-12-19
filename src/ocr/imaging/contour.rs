//! The outline of a mark, to tell triangles, squares and discs apart.

use super::Gray;

type Point = (i32, i32);

/// The outer border of a mark, through the centres of its pixels.
#[derive(Clone, Debug)]
pub struct Contour(Vec<Point>);

/// The eight neighbours of a pixel, clockwise from the right.
const AROUND: [Point; 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

impl Contour {
    /// Walks around the first mark of a mask, which has 1 for ink.
    pub fn of(mask: &Gray) -> Self {
        let inked = |(x, y): Point| {
            x >= 0
                && y >= 0
                && (x as usize) < mask.width
                && (y as usize) < mask.height
                && mask.at(x as usize, y as usize) != 0
        };
        let Some(first) = mask.data.iter().position(|&v| v != 0) else { return Self(Vec::new()) };
        let start = ((first % mask.width) as i32, (first / mask.width) as i32);
        // from a pixel reached by walking in `heading`, the next one is the first found clockwise from the left-hand side
        let next = |(x, y): Point, heading: usize| {
            (0..8)
                .map(|turn| (heading + 5 + turn) % 8)
                .map(|d| (d, (x + AROUND[d].0, y + AROUND[d].1)))
                .find(|&(_, p)| inked(p))
        };
        let mut points = vec![start];
        // the pixels above and to the left of the first one are white
        let Some((mut heading, mut at)) = next(start, 0) else { return Self(points) };
        let second = at;
        while let Some((turned, after)) = next(at, heading) {
            if at == start && after == second {
                break;
            }
            points.push(at);
            (heading, at) = (turned, after);
        }
        Self(points)
    }

    /// Area inside the line.
    pub fn area(&self) -> f64 {
        area(&self.0)
    }

    /// Length of the line.
    pub fn length(&self) -> f64 {
        sides(&self.0).map(|(a, b)| f64::from((b.0 - a.0).pow(2) + (b.1 - a.1).pow(2)).sqrt()).sum()
    }

    /// Area of the smallest convex shape around it.
    pub fn hull_area(&self) -> f64 {
        let mut points = self.0.clone();
        points.sort_unstable();
        points.dedup();
        let half = |points: &mut dyn Iterator<Item = Point>| {
            let mut out: Vec<Point> = Vec::new();
            for p in points {
                while out.len() > 1 && cross(out[out.len() - 2], out[out.len() - 1], p) <= 0 {
                    out.pop();
                }
                out.push(p);
            }
            out.pop();
            out
        };
        let mut hull = half(&mut points.iter().copied());
        hull.extend(half(&mut points.iter().rev().copied()));
        area(&hull)
    }

    /// Number of corners of the polygon that follows it without going further than `tolerance` (Douglas-Peucker).
    pub fn corners(&self, tolerance: f64) -> usize {
        let points = &self.0;
        let farthest = |from: Point| {
            (0..points.len())
                .max_by_key(|&i| ((points[i].0 - from.0).pow(2) + (points[i].1 - from.1).pow(2), std::cmp::Reverse(i)))
                .unwrap_or(0)
        };
        if points.is_empty() {
            return 0;
        }
        // two opposite corners, and from them the rest
        let a = farthest(points[farthest(points[0])]);
        let b = farthest(points[a]);
        let distance = |p: Point, q: Point| f64::from((p.0 - q.0).pow(2) + (p.1 - q.1).pow(2)).sqrt();
        if distance(points[a], points[b]) <= tolerance {
            return 1;
        }
        let arc = |from: usize, to: usize| -> Vec<Point> {
            let n = (to + points.len() - from) % points.len();
            (0..=n).map(|i| points[(from + i) % points.len()]).collect()
        };
        let mut corners = vec![points[a]];
        split(&arc(a, b), tolerance, &mut corners);
        corners.push(points[b]);
        split(&arc(b, a), tolerance, &mut corners);
        // the first two corners may stand in the middle of a side
        let mut i = 0;
        while i < corners.len() && corners.len() > 2 {
            let n = corners.len();
            let (before, after) = (corners[(i + n - 1) % n], corners[(i + 1) % n]);
            if from_line(corners[i], before, after) <= tolerance / std::f64::consts::SQRT_2 {
                corners.remove(i);
            } else {
                i += 1;
            }
        }
        corners.len()
    }
}

fn split(arc: &[Point], tolerance: f64, corners: &mut Vec<Point>) {
    let (Some(&first), Some(&last)) = (arc.first(), arc.last()) else { return };
    let mut worst = (0.0, 0);
    for (i, &p) in arc.iter().enumerate() {
        let d = from_line(p, first, last);
        if d > worst.0 {
            worst = (d, i);
        }
    }
    if worst.0 > tolerance {
        split(&arc[..=worst.1], tolerance, corners);
        corners.push(arc[worst.1]);
        split(&arc[worst.1..], tolerance, corners);
    }
}

/// Distance from a point to the line through `a` and `b`.
fn from_line(p: Point, a: Point, b: Point) -> f64 {
    let length = f64::from((b.0 - a.0).pow(2) + (b.1 - a.1).pow(2)).sqrt();
    if length == 0.0 {
        f64::from((p.0 - a.0).pow(2) + (p.1 - a.1).pow(2)).sqrt()
    } else {
        f64::from(cross(a, b, p).abs()) / length
    }
}

fn cross(a: Point, b: Point, c: Point) -> i32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

fn sides(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points.iter().copied().zip(points.iter().copied().cycle().skip(1))
}

fn area(points: &[Point]) -> f64 {
    sides(points).map(|(a, b)| f64::from(a.0) * f64::from(b.1) - f64::from(b.0) * f64::from(a.1)).sum::<f64>().abs()
        / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(size: usize, inked: impl Fn(f64, f64) -> bool) -> Contour {
        let at = |i: usize| ((i % size) as f64, (i / size) as f64);
        let data = (0..size * size).map(|i| u8::from(inked(at(i).0, at(i).1))).collect();
        Contour::of(&Gray { width: size, height: size, data })
    }

    #[test]
    fn a_square() {
        let square = shape(30, |_, _| true);
        assert_eq!((square.area(), square.length(), square.hull_area()), (841.0, 116.0, 841.0));
        assert_eq!(square.corners(0.06 * square.length()), 4);
    }

    #[test]
    fn a_triangle() {
        for points_up in [true, false] {
            let triangle = shape(31, |x, y| (x - 15.0).abs() <= if points_up { y } else { 30.0 - y } / 2.0);
            assert_eq!(triangle.corners(0.06 * triangle.length()), 3);
            assert!((triangle.area() / (31.0 * 31.0) - 0.47).abs() < 0.03);
        }
    }

    #[test]
    fn a_disc() {
        let disc = shape(31, |x, y| (x - 15.0).hypot(y - 15.0) <= 15.0);
        assert!(disc.corners(0.03 * disc.length()) > 4);
        assert!(disc.area() / disc.hull_area() > 0.94);
    }

    #[test]
    fn thin_marks_do_not_stop_the_walk() {
        let cross = shape(9, |x, y| x == 4.0 || y == 4.0);
        assert_eq!(cross.area(), 2.0); // only the diamond around the crossing
        assert_eq!(shape(1, |_, _| true).area(), 0.0);
    }
}
