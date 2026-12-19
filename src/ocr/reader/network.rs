//! What the reader asks of a neural network, whatever runs it.

use std::fmt;

/// Numbers in several dimensions, the last one running fastest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tensor {
    /// Size of each dimension.
    pub shape: Vec<usize>,
    /// The numbers.
    pub data: Vec<f32>,
}

/// A trained network with one input and one output.
pub trait Network: Send {
    /// Gives the scores for an input.
    ///
    /// # Errors
    ///
    /// When the program that runs the network fails.
    fn run(&mut self, input: Tensor) -> Result<Tensor, NetworkError>;
}

/// Why a network could not be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkError(String);

impl NetworkError {
    /// An error with its explanation.
    pub fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

impl fmt::Display for NetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NetworkError {}

impl From<NetworkError> for crate::Error {
    fn from(error: NetworkError) -> Self {
        Self::Engine(error.0)
    }
}

/// The best score of a list: its place and its probability.
pub(super) fn best(scores: &[f32]) -> (usize, f64) {
    let top = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let at = scores.iter().position(|&s| s == top).unwrap_or(0);
    let total: f32 = scores.iter().map(|s| (s - top).exp()).sum();
    (at, f64::from(1.0 / total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_score() {
        let (at, probability) = best(&[0.0, 3.0_f32.ln(), 0.0]);
        assert!(at == 1 && (probability - 0.6).abs() < 1e-6);
    }
}
