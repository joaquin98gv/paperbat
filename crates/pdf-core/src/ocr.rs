//! Searchable text for scanned pages, using the recognizer built into Windows: it works offline
//! and with the languages installed in the system. Nothing leaves the computer.

use crate::annotate::ensure_helvetica_font;
use crate::edit_in_place::standard_width;
use crate::page::{begin_overlay, displayed_size, winansi};
use crate::redact::{overlaps, page_layout};
use crate::{PdfError, Result};
use hayro::hayro_syntax::Pdf;
use lopdf::{Document, Object, content::Operation};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

/// Pages with fewer letters than this are treated as scanned: scanners and page numbering add
/// a few characters of real text on top of the image.
const FEW_LETTERS: usize = 40;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OcrReport {
    /// Pages that got a text layer
    pub pages: Vec<u32>,
    pub words: usize,
    pub language: String,
}

/// A recognized line, in pixels from the top left corner of the deskewed image.
#[derive(Debug)]
struct Line {
    words: Vec<Word>,
}

#[derive(Debug)]
struct Word {
    text: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Debug)]
struct Recognized {
    lines: Vec<Line>,
    /// Clockwise skew of the page, in degrees
    angle: f32,
}

#[cfg(windows)]
mod engine {
    use super::{Line, Recognized, Word};
    use crate::{PdfError, Result};
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    use windows::core::HSTRING;

    fn error(e: windows::core::Error) -> PdfError {
        PdfError::Ocr(e.to_string())
    }

    pub(super) fn languages() -> Result<Vec<String>> {
        let list = OcrEngine::AvailableRecognizerLanguages().map_err(error)?;
        list.into_iter()
            .map(|l| Ok(l.LanguageTag().map_err(error)?.to_string()))
            .collect()
    }

    pub(super) struct Engine(OcrEngine);

    impl Engine {
        pub(super) fn new(tag: &str) -> Result<Self> {
            let language = Language::CreateLanguage(&HSTRING::from(tag)).map_err(error)?;
            let engine = OcrEngine::TryCreateFromLanguage(&language).map_err(error)?;
            Ok(Self(engine))
        }

        pub(super) fn max_side() -> u32 {
            OcrEngine::MaxImageDimension().unwrap_or(2600)
        }

        pub(super) fn recognize(&self, image: &image::RgbaImage) -> Result<Recognized> {
            let mut bgra = image.as_raw().clone();
            for px in bgra.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            let run = || -> windows::core::Result<Recognized> {
                let writer = DataWriter::new()?;
                writer.WriteBytes(&bgra)?;
                let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
                    &writer.DetachBuffer()?,
                    BitmapPixelFormat::Bgra8,
                    image.width() as i32,
                    image.height() as i32,
                )?;
                let result = self.0.RecognizeAsync(&bitmap)?.join()?;
                let mut lines = Vec::new();
                for line in result.Lines()? {
                    let mut words = Vec::new();
                    for word in line.Words()? {
                        let r = word.BoundingRect()?;
                        words.push(Word {
                            text: word.Text()?.to_string(),
                            x: r.X,
                            y: r.Y,
                            w: r.Width,
                            h: r.Height,
                        });
                    }
                    lines.push(Line { words });
                }
                // Null when no angle was detected
                let angle = result.TextAngle().and_then(|a| a.Value()).unwrap_or(0.0) as f32;
                Ok(Recognized { lines, angle })
            };
            run().map_err(error)
        }
    }
}

#[cfg(not(windows))]
mod engine {
    use super::Recognized;
    use crate::{PdfError, Result};

    pub(super) fn languages() -> Result<Vec<String>> {
        Err(PdfError::Ocr(
            "Text recognition is only available on Windows".into(),
        ))
    }

    pub(super) struct Engine;

    impl Engine {
        pub(super) fn new(_tag: &str) -> Result<Self> {
            languages().map(|_| Self)
        }

        pub(super) fn max_side() -> u32 {
            0
        }

        pub(super) fn recognize(&self, _image: &image::RgbaImage) -> Result<Recognized> {
            Err(PdfError::Ocr(
                "Text recognition is only available on Windows".into(),
            ))
        }
    }
}

/// Languages the system can recognize, such as `es-MX`.
pub fn ocr_languages() -> Result<Vec<String>> {
    engine::languages()
}

/// The installed language that best fits: same tag, or same language from another country.
fn pick_language(wanted: &str) -> Result<String> {
    let installed = ocr_languages()?;
    let base = |tag: &str| tag.split('-').next().unwrap_or(tag).to_lowercase();
    installed
        .iter()
        .find(|tag| tag.eq_ignore_ascii_case(wanted))
        .or_else(|| installed.iter().find(|tag| base(tag) == base(wanted)))
        .cloned()
        .ok_or_else(|| {
            PdfError::Ocr(format!(
                "Windows has no text recognition for \"{wanted}\" (installed: {}). Add it in \
                 Settings > Time & language > Language",
                installed.join(", ")
            ))
        })
}

/// Recognize the scanned pages and add their text as an invisible layer, so that it can be
/// searched, copied, exported and redacted. Pages that already have text are left as they are.
pub fn ocr_pdf(input: &Path, language: &str, output: &Path) -> Result<OcrReport> {
    let mut doc = Document::load(input)?;
    if doc.is_encrypted() {
        return Err(PdfError::InvalidInput(
            "Document is password-protected; unlock it first".into(),
        ));
    }
    let mut scanned = Vec::new();
    for (number, page_id) in doc.get_pages() {
        let glyphs = page_layout(&doc, page_id)?.glyphs;
        let letters = glyphs
            .iter()
            .filter(|g| g.text.contains(char::is_alphanumeric))
            .count();
        if letters < FEW_LETTERS {
            scanned.push((number, page_id, glyphs));
        }
    }
    if scanned.is_empty() {
        return Err(PdfError::InvalidInput(
            "Every page already has text; there is nothing to recognize".into(),
        ));
    }

    let mut report = OcrReport {
        language: pick_language(language)?,
        ..Default::default()
    };
    let recognizer = engine::Engine::new(&report.language)?;
    let pdf = Pdf::new(Arc::new(std::fs::read(input)?))
        .map_err(|e| PdfError::Render(format!("Could not parse PDF for rendering: {e:?}")))?;

    for (number, page_id, existing) in scanned {
        let (page_w, page_h) = displayed_size(&doc, page_id);
        let limit = engine::Engine::max_side() as f32 / page_w.max(page_h);
        // 288 dpi: enough for small print
        let image = crate::render::page_image(&pdf, number, limit.min(4.0))?;
        let found = recognizer.recognize(&image)?;
        let (iw, ih) = (image.width() as f32, image.height() as f32);
        let scale = page_w / iw;
        let (sin, cos) = found.angle.to_radians().sin_cos();
        // From the deskewed image to the displayed page: turn around the centre and flip.
        let place = |x: f32, y: f32| {
            let (dx, dy) = (x - iw / 2.0, y - ih / 2.0);
            (
                (iw / 2.0 + dx * cos - dy * sin) * scale,
                page_h - (ih / 2.0 + dx * sin + dy * cos) * scale,
            )
        };

        let font = ensure_helvetica_font(&mut doc, page_id, false)?;
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tr", vec![3.into()]),
        ];
        let mut words = 0;
        for line in &found.lines {
            let top = line.words.iter().map(|w| w.y).fold(f32::MAX, f32::min);
            let bottom = line.words.iter().map(|w| w.y + w.h).fold(0.0, f32::max);
            // The letter box (0.88 em above the baseline, 0.22 below) matches the line height.
            let size = ((bottom - top) * scale / 1.1).max(1.0);
            ops.push(Operation::new(
                "Tf",
                vec![font.as_str().into(), size.into()],
            ));
            for word in &line.words {
                let em: f32 = word
                    .text
                    .chars()
                    .map(|c| standard_width("Helvetica", c).unwrap_or(556.0))
                    .sum();
                let (x, y) = place(word.x, bottom - 0.22 * size / scale);
                let (x1, y1) = place(word.x + word.w, top);
                let area = [x.min(x1), y.min(y1), x.max(x1), y.max(y1)];
                let repeated = existing
                    .iter()
                    .any(|g| !g.text.trim().is_empty() && overlaps(g.bbox, area));
                if em <= 0.0 || repeated {
                    continue;
                }
                let stretch = word.w * scale / (em / 1000.0 * size) * 100.0;
                ops.push(Operation::new("Tz", vec![stretch.into()]));
                ops.push(Operation::new(
                    "Tm",
                    [cos, -sin, sin, cos, x, y].map(Object::from).to_vec(),
                ));
                ops.push(Operation::new(
                    "Tj",
                    vec![winansi(format!("{} ", word.text))],
                ));
                words += 1;
            }
        }
        if words == 0 {
            continue;
        }
        ops.push(Operation::new("ET", vec![]));
        ops.push(Operation::new("Q", vec![]));
        let mut content = begin_overlay(&doc, page_id)?;
        content.operations.extend(ops);
        doc.change_page_content(page_id, content.encode()?)?;
        report.pages.push(number);
        report.words += words;
    }
    if report.pages.is_empty() {
        return Err(PdfError::Ocr(
            "No text was recognized in the scanned pages".into(),
        ));
    }
    crate::save_doc_atomic(&mut doc, output)?;
    Ok(report)
}
