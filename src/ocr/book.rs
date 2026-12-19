//! Reads a whole book: some pages are prepared while the networks read the ones before them.

use std::ops::ControlFlow;
use std::sync::mpsc::sync_channel;
use std::thread;

use crate::book::{Book, PageSize};
use rayon::prelude::*;

use crate::ocr::imaging::Gray;
use crate::ocr::page::Page;
use crate::ocr::reader::{PageReader, Prepared};
use crate::ocr::structure::build;
use crate::{Error, VERSION};

/// Pages that are prepared together.
const GROUP: usize = 16;

/// Where the pages come from.
pub trait PageSource: Sync {
    /// Number of pages.
    fn count(&self) -> u32;

    /// Draws a page, counted from 1, with 300 dots per inch.
    ///
    /// # Errors
    ///
    /// When the page cannot be drawn.
    fn render(&self, number: u32) -> Result<Gray, Error>;
}

/// Reads the given pages. `progress` receives how many are ready, the first time before any is, and may stop.
///
/// # Errors
///
/// When a page cannot be drawn, a network fails or `progress` stops.
pub fn read_pages(
    source: &dyn PageSource,
    numbers: &[u32],
    reader: &mut PageReader,
    mut progress: impl FnMut(usize) -> ControlFlow<()>,
) -> Result<Vec<Page>, Error> {
    let together = reader.pages_together(GROUP);
    thread::scope(|scope| {
        let (sender, receiver) = sync_channel(1);
        scope.spawn(move || {
            for group in numbers.chunks(GROUP) {
                let prepare = |&number: &u32| Ok((number, Prepared::new(source.render(number)?)));
                let ready: Result<Vec<(u32, Prepared)>, Error> = group.par_iter().map(prepare).collect();
                let failed = ready.is_err();
                if sender.send(ready).is_err() || failed {
                    return;
                }
            }
        });
        let mut pages = Vec::with_capacity(numbers.len());
        let mut tell = |done| if progress(done).is_break() { Err(Error::Cancelled) } else { Ok(()) };
        tell(0)?;
        for group in receiver {
            for some in group?.chunks(together) {
                pages.extend(reader.read(some)?);
                tell(pages.len())?;
            }
        }
        Ok(pages)
    })
}

/// Puts the pages that were read together in a book. `source` is the name of the file they came from.
pub fn to_book(pages: &[Page], source: &str) -> Book {
    let sizes = pages.iter().map(|p| PageSize { page: p.number, width: p.width, height: p.height }).collect();
    Book::new(format!("chess-pdf-pgn {VERSION}"), source.to_owned(), sizes, build(pages))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::reader::{Batching, Network, NetworkError, Tensor};

    struct Blank;

    impl PageSource for Blank {
        fn count(&self) -> u32 {
            40
        }

        fn render(&self, number: u32) -> Result<Gray, Error> {
            if number > self.count() {
                return Err(Error::Page { page: number, reason: "there is no such page".to_owned() });
            }
            Ok(Gray::new(600, 800 + number as usize, 255))
        }
    }

    struct Unused;

    impl Network for Unused {
        fn run(&mut self, _input: Tensor) -> Result<Tensor, NetworkError> {
            Err(NetworkError::new("there is nothing to read"))
        }
    }

    fn reader(batching: Batching) -> PageReader {
        PageReader::new(Box::new(Unused), Box::new(Unused), batching)
    }

    #[test]
    fn pages_come_in_order() {
        let numbers: Vec<u32> = (1..=40).collect();
        let mut seen = Vec::new();
        let pages = read_pages(&Blank, &numbers, &mut reader(Batching::GROUPED), |n| {
            seen.push(n);
            ControlFlow::Continue(())
        });
        let pages = pages.expect("40 pages");
        assert_eq!(seen, [0, 16, 32, 40]);
        assert!(pages.iter().zip(1..).all(|(p, n)| p.number == n && p.height == 800 + n));
        let book = to_book(&pages, "blank.pdf");
        assert_eq!((book.pages.len(), book.blocks.len(), book.source.as_str()), (40, 0, "blank.pdf"));
    }

    #[test]
    fn a_bad_page_is_reported() {
        let go_on = |_| ControlFlow::Continue(());
        let error = read_pages(&Blank, &[1, 41], &mut reader(Batching::GROUPED), go_on).expect_err("no page 41");
        assert_eq!(error.to_string(), "page 41: there is no such page");
    }

    #[test]
    fn it_stops_when_asked() {
        // a processor reads page by page, so it stops sooner
        for (batching, last) in [(Batching::SINGLE, 5), (Batching::GROUPED, 16)] {
            let mut seen = 0;
            let numbers: Vec<u32> = (1..=40).collect();
            let stopped = read_pages(&Blank, &numbers, &mut reader(batching), |n| {
                seen = n;
                if n >= 5 { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
            });
            assert!(matches!(stopped, Err(Error::Cancelled)));
            assert_eq!(seen, last);
        }
    }
}
