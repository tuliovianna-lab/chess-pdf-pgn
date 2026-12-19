//! The whole way, from the PDF to the games.

use std::{
    fs,
    ops::{ControlFlow, RangeInclusive},
    path::Path,
};

use crate::{
    Error, Model,
    book::Book,
    convert::{Conversion, Options, convert},
    ocr::{
        book::{PageSource, read_pages, to_book},
        onnx::{Device, Runtime},
        pdf::PdfBook,
        reader::PageReader,
    },
};

/// Reads chess books in PDF. Opening it takes a while, so use the same one for several books.
///
/// It runs on ONNX Runtime, which can be started only once in a program: one that also uses `ort` by itself cannot
/// open a reader after starting it.
pub struct Reader {
    pages: PageReader,
    no_graphics: Option<String>,
}

impl Reader {
    /// Opens the networks in the graphics card or, when it cannot be used, in the processor.
    ///
    /// # Errors
    ///
    /// When the model is not the right one.
    pub fn open(model: Model) -> Result<Self, Error> {
        let runtime = Runtime::start()?;
        match runtime.reader(model.0.clone(), Device::Graphics) {
            Ok(pages) => Ok(Self { pages, no_graphics: None }),
            Err(why) => {
                let pages = runtime.reader(model.0, Device::Processor)?;
                Ok(Self { pages, no_graphics: Some(why.to_string()) })
            }
        }
    }

    /// Opens the networks in one device only.
    ///
    /// # Errors
    ///
    /// When the model is not the right one, or the device cannot be used.
    pub fn open_in(model: Model, device: Device) -> Result<Self, Error> {
        Ok(Self { pages: Runtime::start()?.reader(model.0, device)?, no_graphics: None })
    }

    /// Why [`Reader::open`] did not use the graphics card: reading will be slower.
    pub fn no_graphics(&self) -> Option<&str> {
        self.no_graphics.as_deref()
    }

    /// From the PDF to the games. The title is the name of the file, if `options` has none.
    ///
    /// # Errors
    ///
    /// When the PDF cannot be opened or a page cannot be read.
    pub fn convert(&mut self, pdf: impl AsRef<Path>, options: &Options) -> Result<Conversion, Error> {
        self.convert_with(pdf, options, |_, _| ControlFlow::Continue(()))
    }

    /// The same as [`Reader::convert`], telling how far it is. `progress` works as in [`Reader::read`].
    ///
    /// # Errors
    ///
    /// When the PDF cannot be opened, a page cannot be read or `progress` stops it.
    pub fn convert_with(
        &mut self,
        pdf: impl AsRef<Path>,
        options: &Options,
        progress: impl FnMut(usize, usize) -> ControlFlow<()>,
    ) -> Result<Conversion, Error> {
        let pdf = pdf.as_ref();
        let book = self.read(pdf, &[], progress)?;
        let mut options = options.clone();
        if options.title.is_empty() {
            options.title = pdf.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        }
        Ok(convert(book, &options))
    }

    /// Only reads the PDF: [`convert()`](crate::convert()) turns the result into games.
    ///
    /// `pages` are counted from 1, and none means all of them. `progress` receives how many are ready and how many
    /// there are, the first time before any is read. [`ControlFlow::Break`] stops.
    ///
    /// # Errors
    ///
    /// When the PDF cannot be opened, a page cannot be read or `progress` stops it.
    pub fn read(
        &mut self,
        pdf: impl AsRef<Path>,
        pages: &[RangeInclusive<u32>],
        mut progress: impl FnMut(usize, usize) -> ControlFlow<()>,
    ) -> Result<Book, Error> {
        let pdf = pdf.as_ref();
        let bytes = fs::read(pdf).map_err(|source| Error::File { path: pdf.to_owned(), source })?;
        let source = PdfBook::new(bytes)?;
        let numbers = numbers(pages, source.count())?;
        let ready = read_pages(&source, &numbers, &mut self.pages, |done| progress(done, numbers.len()))?;
        Ok(to_book(&ready, &pdf.file_name().unwrap_or_default().to_string_lossy()))
    }
}

/// The pages one by one, all of them inside a book with `count` pages.
fn numbers(pages: &[RangeInclusive<u32>], count: u32) -> Result<Vec<u32>, Error> {
    if pages.is_empty() {
        return Ok((1..=count).collect());
    }
    for page in pages.iter().flat_map(|r| [*r.start(), *r.end()]) {
        if !(1..=count).contains(&page) {
            return Err(Error::NoSuchPage { page, count });
        }
    }
    Ok(pages.iter().cloned().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_model_is_refused() {
        assert!(matches!(Model::from_file("no-such-file.onnx"), Err(Error::File { .. })));
        let wrong = || Model::from_bytes(b"not a network".to_vec());
        // twice: a program may open another reader after a mistake, or have several
        for _ in 0..2 {
            let error = Reader::open_in(wrong(), Device::Processor).err().expect("not a network");
            assert!(matches!(error, Error::Engine(_)) && error.to_string().contains("network"), "{error}");
        }
    }

    #[test]
    fn the_pages() {
        assert_eq!(numbers(&[], 3).expect("all"), [1, 2, 3]);
        assert_eq!(numbers(&[3..=5, 9..=9], 10).expect("some"), [3, 4, 5, 9]);
        assert!(matches!(numbers(&[0..=2, 4..=5], 10), Err(Error::NoSuchPage { page: 0, count: 10 })));
        assert!(matches!(numbers(&[1..=1, 9..=11], 10), Err(Error::NoSuchPage { page: 11, count: 10 })));
    }
}
