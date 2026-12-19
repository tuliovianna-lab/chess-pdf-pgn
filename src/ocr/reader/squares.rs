//! The squares of a diagram as their network sees them, and what it answers.

use super::network::{NetworkError, Tensor, best};
use crate::ocr::imaging::Gray;

/// Side of a square, in pixels.
pub const SQUARE: usize = 64;
/// What the network receives for a board: its squares, each with an empty one beside it.
pub const BOARD_SHAPE: [usize; 4] = [64, 2, SQUARE, SQUARE];
/// The answers, as in a FEN; a space is an empty square.
const CLASSES: [char; 13] = [' ', 'K', 'Q', 'R', 'B', 'N', 'P', 'k', 'q', 'r', 'b', 'n', 'p'];

/// Prepares a board of 8 by 8 squares for the network.
///
/// Beside each square goes what an empty one of the same colour looks like in this very diagram: the median of the
/// 32 squares. The network sees the piece and not the shading, which changes from book to book.
pub fn squares_tensor(board: &Gray) -> Tensor {
    let darkness = darkness(board);
    let empty = [empty_square(board, 0), empty_square(board, 1)];
    let mut data = Vec::with_capacity(BOARD_SHAPE.iter().product());
    for (row, column) in (0..8).flat_map(|r| (0..8).map(move |c| (r, c))) {
        for y in 0..SQUARE {
            let line = &board.row(row * SQUARE + y)[column * SQUARE..(column + 1) * SQUARE];
            data.extend(line.iter().map(|&v| darkness[usize::from(v)]));
        }
        data.extend(empty[(row + column) % 2].iter().map(|&v| darkness[usize::from(v)]));
    }
    Tensor { shape: BOARD_SHAPE.to_vec(), data }
}

/// From 0 for the paper of the board to 1 for its ink, for each grey level.
fn darkness(board: &Gray) -> [f32; 256] {
    let mut sample: Vec<u8> = board.data.iter().step_by(16).map(|v| 255 - v).collect();
    sample.sort_unstable();
    let quantile = |fraction: f32| {
        let at = fraction * (sample.len() - 1) as f32;
        let (low, high) = (f32::from(sample[at.floor() as usize]), f32::from(sample[at.ceil() as usize]));
        (low + (high - low) * at.fract()) / 255.0
    };
    let (paper, ink) = (quantile(0.02), quantile(0.995));
    let range = (ink - paper).max(0.2);
    std::array::from_fn(|v| (((255 - v) as f32 / 255.0 - paper) / range).clamp(0.0, 1.0))
}

/// The median of the 32 squares of a colour, pixel by pixel.
fn empty_square(board: &Gray, colour: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(SQUARE * SQUARE);
    let mut values = [0_u8; 32];
    for y in 0..SQUARE {
        let rows: [&[u8]; 8] = std::array::from_fn(|row| board.row(row * SQUARE + y));
        for x in 0..SQUARE {
            for (i, v) in values.iter_mut().enumerate() {
                let row = i / 4;
                *v = rows[row][(2 * (i % 4) + (row + colour) % 2) * SQUARE + x];
            }
            // of the two in the middle, the lighter one
            out.push(*values.select_nth_unstable(16).1);
        }
    }
    out
}

/// The 64 pieces in reading order, and the confidence of the worst square.
///
/// # Errors
///
/// When the network does not give 13 scores for each of the 64 squares.
pub fn read_squares(scores: &Tensor) -> Result<([char; 64], f64), NetworkError> {
    if scores.data.len() != 64 * CLASSES.len() {
        return Err(NetworkError::new("the network of the diagrams gives an unexpected shape"));
    }
    let mut out = [' '; 64];
    let mut confidence = 1.0_f64;
    for (square, scores) in out.iter_mut().zip(scores.data.as_chunks::<{ CLASSES.len() }>().0) {
        let (at, probability) = best(scores);
        *square = CLASSES[at];
        confidence = confidence.min(probability);
    }
    Ok((out, confidence))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_square_comes_with_an_empty_one() {
        let side = SQUARE as i32;
        let mut board = Gray::new(8 * SQUARE, 8 * SQUARE, 255);
        for (row, column) in (0..8).flat_map(|r| (0..8).map(move |c| (r, c))).filter(|(r, c)| (r + c) % 2 == 1) {
            board.fill([column * side, row * side, (column + 1) * side, (row + 1) * side], 155);
        }
        board.fill([64 + 10, 10, 64 + 50, 50], 0); // a piece on b8
        let tensor = squares_tensor(&board);
        assert_eq!(tensor.shape, BOARD_SHAPE);
        let part = |square: usize, channel: usize| &tensor.data[(2 * square + channel) * SQUARE * SQUARE..][..4096];
        assert!(part(0, 0).iter().chain(part(0, 1)).all(|&v| v == 0.0));
        assert!((part(1, 0)[20 * SQUARE + 20] - 1.0).abs() < 1e-6);
        assert!(part(1, 1).iter().all(|v| (v - 100.0 / 255.0).abs() < 1e-5));
    }

    #[test]
    fn scores_become_pieces() {
        let mut data = vec![0.0; 64 * 13];
        data[4 * 13 + 7] = 12.0;
        let (squares, confidence) = read_squares(&Tensor { shape: vec![64, 13], data }).expect("a board");
        assert_eq!((squares[4], squares[0]), ('k', ' '));
        assert!((confidence - 1.0 / 13.0).abs() < 1e-6);
        assert!(read_squares(&Tensor::default()).is_err());
    }
}
