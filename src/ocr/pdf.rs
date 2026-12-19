//! Draws the pages of a PDF.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};

use crate::Error;
use crate::ocr::book::PageSource;
use crate::ocr::imaging::Gray;
use crate::ocr::layout::DPI;

/// Points of a PDF in an inch.
const POINTS: f64 = 72.0;

/// A PDF, open.
pub struct PdfBook {
    pdf: Pdf,
}

impl PdfBook {
    /// Opens a PDF from its bytes.
    ///
    /// # Errors
    ///
    /// When the file is damaged or has a password.
    pub fn new(bytes: Vec<u8>) -> Result<Self, Error> {
        Pdf::new(bytes).map(|pdf| Self { pdf }).map_err(|e| match e {
            LoadPdfError::Decryption(DecryptionError::PasswordProtected) => Error::Password,
            LoadPdfError::Decryption(e) => Error::Pdf(e.to_string()),
            LoadPdfError::Invalid => Error::Pdf("it is damaged, or is not a PDF".to_owned()),
        })
    }
}

impl PageSource for PdfBook {
    fn count(&self) -> u32 {
        self.pdf.pages().len() as u32
    }

    fn render(&self, number: u32) -> Result<Gray, Error> {
        let failed = |reason: &str| Error::Page { page: number, reason: reason.to_owned() };
        let pages = self.pdf.pages();
        let page = number.checked_sub(1).and_then(|i| pages.get(i as usize));
        let page = page.ok_or_else(|| failed("there is no such page"))?;
        let (width, height) = page.render_dimensions();
        let (width, height) = (f64::from(width), f64::from(height));
        // no book is taller than 14 inches: the scan was saved with the wrong size
        let dpi = if height > 14.0 * POINTS { (DPI * 9.0 * POINTS / height).round() } else { DPI };
        let scale = dpi / POINTS;
        let size = |points: f64| (points * scale - 0.01).ceil().clamp(1.0, f64::from(u16::MAX)) as u16;
        let mut context = RenderContext::new(size(width), size(height));
        let place = Affine::scale(scale) * page.initial_transform(true).to_kurbo();
        let settings = InterpreterSettings::default();
        // without it, a scan of almost the same resolution gets jagged letters
        let smooth = RenderSettings { force_image_interpolation: true, ..RenderSettings::default() };
        render_into(page, &RenderCache::new(), &settings, &smooth, &mut context, place);
        context.flush();
        let mut drawn = Pixmap::new(context.width(), context.height());
        let paper = RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..RasterizerSettings::default() };
        context.render_with(&mut drawn, &mut Resources::default(), paper);
        let data = drawn.data().iter().map(|p| lightness([p.r, p.g, p.b])).collect();
        Ok(Gray { width: usize::from(drawn.width()), height: usize::from(drawn.height()), data })
    }
}

/// How light a colour looks.
fn lightness([r, g, b]: [u8; 3]) -> u8 {
    ((u32::from(r) * 77 + u32::from(g) * 151 + u32::from(b) * 28 + 128) >> 8) as u8
}
