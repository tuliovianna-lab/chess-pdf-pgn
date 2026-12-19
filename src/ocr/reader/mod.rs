//! Reads the lines and the diagrams of a page.

mod alphabet;
mod network;
mod squares;
mod strips;
mod words;

use rayon::prelude::*;

use crate::ocr::imaging::Gray;
use crate::ocr::layout::{DPI, PageLayout, analyse};
use crate::ocr::page::{Diagram, Line, Page};
use crate::ocr::placement::{problems, to_placement};
use crate::ocr::reading_order::place_diagrams;

pub use alphabet::alphabet;
pub use network::{Network, NetworkError, Tensor};
pub use squares::{SQUARE, read_squares, squares_tensor};
pub use strips::{Strip, with_headroom};
pub use words::{Spelling, spell, split_words};

/// The networks that read, and how many lines they take at a time.
pub struct PageReader {
    text: Box<dyn Network>,
    squares: Box<dyn Network>,
    characters: Vec<char>,
    batching: Batching,
}

/// How the lines are grouped for the text network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batching {
    /// Most lines at a time.
    pub lines: usize,
    /// The width of a group is rounded up to a multiple of this, so that the network sees fewer different sizes.
    pub step: usize,
    /// Adds blank lines to a group that is not full, so that the network always sees the same number of lines.
    pub full: bool,
}

impl Batching {
    /// One line at a time: the best for a processor.
    pub const SINGLE: Self = Self { lines: 1, step: strips::STRIDE, full: false };
    /// The best for a graphics card.
    pub const GROUPED: Self = Self { lines: 16, step: 128, full: true };
}

/// A page with its lines ready for the network.
pub struct Prepared {
    layout: PageLayout,
    strips: Vec<Strip>,
}

impl Prepared {
    /// Finds what there is to read on a page of 300 dots per inch.
    pub fn new(page: Gray) -> Self {
        let layout = analyse(page, DPI);
        let strips = with_headroom(&layout.lines, &layout.clean)
            .into_iter()
            .map(|area| Strip::new(&layout.clean, area))
            .collect();
        Self { layout, strips }
    }
}

impl PageReader {
    /// A reader with a network for the text and another for the squares of the diagrams.
    pub fn new(text: Box<dyn Network>, squares: Box<dyn Network>, batching: Batching) -> Self {
        Self { text, squares, characters: alphabet(), batching }
    }

    /// How many pages are worth reading together, of the ones that are ready. Without groups of lines there is nothing
    /// to gain, and one page at a time tells sooner how far it is.
    pub fn pages_together(&self, ready: usize) -> usize {
        if self.batching.lines > 1 { ready } else { 1 }
    }

    /// Reads several pages together, which is faster than one at a time.
    ///
    /// # Errors
    ///
    /// When a network fails.
    pub fn read(&mut self, pages: &[(u32, Prepared)]) -> Result<Vec<Page>, NetworkError> {
        let spelled = self.spell(pages)?;
        let diagrams = self.diagrams(pages)?;
        let parts: Vec<_> = pages.iter().zip(spelled).zip(diagrams).collect();
        Ok(parts
            .into_par_iter()
            .map(|(((number, page), spelled), diagrams)| {
                let lines = lines(page, spelled);
                let (width, height) = (page.layout.raw.width as u32, page.layout.raw.height as u32);
                Page { number: *number, width, height, items: place_diagrams(lines, diagrams) }
            })
            .collect())
    }

    /// The text of every line of every page.
    fn spell(&mut self, pages: &[(u32, Prepared)]) -> Result<Vec<Vec<Spelling>>, NetworkError> {
        let images: Vec<&Gray> = pages.iter().flat_map(|(_, p)| p.strips.iter().map(|s| &s.image)).collect();
        let mut read = self.read_strips(&images)?.into_iter();
        Ok(pages.iter().map(|(_, p)| read.by_ref().take(p.strips.len()).collect()).collect())
    }

    /// Reads lines that are already 48 pixels high, as the ones of a [`Strip`].
    ///
    /// # Errors
    ///
    /// When the network fails.
    pub fn read_strips(&mut self, images: &[&Gray]) -> Result<Vec<Spelling>, NetworkError> {
        let mut out = vec![Spelling::default(); images.len()];
        let mut order: Vec<usize> = (0..images.len()).collect();
        order.sort_by_key(|&i| images[i].width);
        for group in order.chunks(self.batching.lines) {
            let images: Vec<&Gray> = group.iter().map(|&i| images[i]).collect();
            let scores = self.text.run(strips::batch(&images, self.batching))?;
            let [lines, steps, characters] = scores.shape[..] else {
                return Err(NetworkError::new("the text network gives an unexpected shape"));
            };
            if lines < group.len() || characters != self.characters.len() + 1 || steps == 0 {
                return Err(NetworkError::new("the text network does not match the alphabet of this version"));
            }
            let each: Vec<Spelling> = scores
                .data
                .par_chunks_exact(steps * characters)
                .map(|scores| spell(scores, &self.characters))
                .collect();
            for (&i, spelling) in group.iter().zip(each) {
                out[i] = spelling;
            }
        }
        Ok(out)
    }

    fn diagrams(&mut self, pages: &[(u32, Prepared)]) -> Result<Vec<Vec<Diagram>>, NetworkError> {
        let mut out = Vec::with_capacity(pages.len());
        for (_, page) in pages {
            let mut diagrams = Vec::new();
            for (board, side) in page.layout.boards.iter().zip(&page.layout.to_move) {
                let scores = self.squares.run(squares_tensor(&board.cut(&page.layout.raw, SQUARE)))?;
                let (squares, confidence) = read_squares(&scores)?;
                let placement = to_placement(&squares);
                let warnings = problems(&placement);
                diagrams.push(Diagram { placement, to_move: *side, confidence, area: board.area(), warnings });
            }
            out.push(diagrams);
        }
        Ok(out)
    }
}

/// Puts the text of the lines of a page in its place.
fn lines(page: &Prepared, spelled: Vec<Spelling>) -> Vec<Line> {
    let clean = &page.layout.clean;
    page.layout
        .lines
        .iter()
        .zip(&page.strips)
        .zip(spelled)
        .filter(|(_, spelling)| !spelling.text.trim().is_empty())
        .map(|((&area, strip), spelling)| {
            let centres: Vec<f64> = spelling.steps.iter().map(|&step| strip.column(step)).collect();
            let (words, size) = split_words(&spelling.text, &centres, area, clean);
            Line { text: spelling.text.trim().to_owned(), confidence: spelling.confidence, area, words, size }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Always reads the same letter in the middle of the line, and an empty board.
    struct Fake;

    impl Network for Fake {
        fn run(&mut self, input: Tensor) -> Result<Tensor, NetworkError> {
            if input.shape[1] == 2 {
                let mut data = vec![0.0; 64 * 13];
                data.iter_mut().step_by(13).for_each(|v| *v = 9.0);
                return Ok(Tensor { shape: vec![64, 13], data });
            }
            let (lines, steps) = (input.shape[0], input.shape[3] / 8);
            let count = alphabet().len() + 1;
            let mut data = vec![0.0; lines * steps * count];
            for (i, scores) in data.chunks_mut(count).enumerate() {
                scores[if i % steps == 1 { 12 } else { 0 }] = 20.0;
            }
            Ok(Tensor { shape: vec![lines, steps, count], data })
        }
    }

    #[test]
    fn pages_are_read_together() {
        let mut page = Gray::new(1200, 1500, 255);
        for (line, i) in (0..3).flat_map(|l| (0..30).map(move |i| (l, i))) {
            page.fill([100 + 30 * i, 200 + 60 * line, 120 + 30 * i, 230 + 60 * line], 0);
        }
        let mut reader = PageReader::new(Box::new(Fake), Box::new(Fake), Batching { lines: 2, step: 64, full: true });
        let blank = Gray::new(1200, 1500, 255);
        let pages = [(7, Prepared::new(page)), (8, Prepared::new(blank))];
        let read = reader.read(&pages).expect("two pages");
        assert_eq!((read[0].number, read[0].lines().count(), read[1].items.len()), (7, 3, 0));
        let line = read[0].lines().next().expect("a line");
        assert_eq!((line.text.as_str(), line.words.len(), line.area), ("a", 1, [100, 200, 990, 230]));
        assert!(line.confidence > 0.99);
    }
}
