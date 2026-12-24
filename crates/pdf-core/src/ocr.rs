//! Searchable text for scanned pages, using the recognizer built into Windows: it works offline
//! and with the languages installed in the system. Nothing leaves the computer.

use crate::annotate::ensure_helvetica_font;
use crate::edit_in_place::standard_width;
use crate::page::{begin_overlay, displayed_size, winansi};
use crate::redact::{DrawnImage, Rect, overlaps, page_layout};
use crate::{PdfError, Result};
use hayro::hayro_syntax::Pdf;
use lopdf::{Document, Object, content::Operation};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

/// Pages with fewer letters than this are treated as scanned: scanners and page numbering add
/// a few characters of real text on top of the image.
const FEW_LETTERS: usize = 40;

/// Smallest image worth reading, in points: anything below is an icon or a line.
const MIN_IMAGE: (f32, f32) = (30.0, 10.0);

/// 288 dpi: enough for small print
const FULL_DENSITY: f32 = 4.0;

/// Low resolution images are read enlarged up to this many pixels per point, and three times at
/// most: the recognizer misses small letters, and stretching further only slows it down.
const ENLARGED_DENSITY: f32 = 5.75;
const MAX_ENLARGE: f32 = 3.0;

/// Small letters are read several times, each one a little different, and the reading that
/// repeats the most is kept: size of the image, relative to the enlarged one, and whether its
/// edges are sharpened.
const READINGS: [(f32, bool); 3] = [(1.0, false), (0.83, true), (0.83, false)];

/// The images of a page that can hold text, cut to the page and with overlapping ones joined:
/// some programs slice a picture into strips, and a line of text may fall between two.
fn image_areas(images: &[DrawnImage], page_w: f32, page_h: f32) -> Vec<Rect> {
    let mut areas: Vec<Rect> = Vec::new();
    for DrawnImage { bbox: image, .. } in images {
        let mut area = [
            image[0].max(0.0),
            image[1].max(0.0),
            image[2].min(page_w),
            image[3].min(page_h),
        ];
        if area[0] >= area[2] || area[1] >= area[3] {
            continue;
        }
        while let Some(i) = areas.iter().position(|other| overlaps(*other, area)) {
            let other = areas.swap_remove(i);
            area = [
                area[0].min(other[0]),
                area[1].min(other[1]),
                area[2].max(other[2]),
                area[3].max(other[3]),
            ];
        }
        areas.push(area);
    }
    areas.retain(|a| a[2] - a[0] >= MIN_IMAGE.0 && a[3] - a[1] >= MIN_IMAGE.1);
    areas
}

/// Resolution of the sharpest image in the area, which is what there is to read.
fn density_of(images: &[DrawnImage], area: Rect) -> f32 {
    images
        .iter()
        .filter(|i| overlaps(i.bbox, area))
        .filter(|i| i.bbox[2] - i.bbox[0] >= MIN_IMAGE.0 && i.bbox[3] - i.bbox[1] >= MIN_IMAGE.1)
        .map(|i| i.density.unwrap_or(FULL_DENSITY))
        .reduce(f32::max)
        .unwrap_or(FULL_DENSITY)
        .clamp(1.0, FULL_DENSITY)
}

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

/// A recognized word, in displayed page space.
#[derive(Debug, Clone)]
struct Reading {
    text: String,
    area: Rect,
    /// Start of the baseline
    origin: (f32, f32),
    width: f32,
    size: f32,
    /// Clockwise, in degrees
    angle: f32,
}

/// Where the image that was read is on the page.
struct Place {
    left: f32,
    top: f32,
    /// Points per pixel
    scale: f32,
    page_h: f32,
}

fn readings(found: &Recognized, image: &image::RgbaImage, at: &Place) -> Vec<Reading> {
    let (iw, ih) = (image.width() as f32, image.height() as f32);
    let (sin, cos) = found.angle.to_radians().sin_cos();
    // From the deskewed image to the displayed page: turn around the centre and flip.
    let place = |x: f32, y: f32| {
        let (dx, dy) = (x - iw / 2.0, y - ih / 2.0);
        (
            (at.left + iw / 2.0 + dx * cos - dy * sin) * at.scale,
            at.page_h - (at.top + ih / 2.0 + dx * sin + dy * cos) * at.scale,
        )
    };
    let mut out = Vec::new();
    for line in &found.lines {
        let top = line.words.iter().map(|w| w.y).fold(f32::MAX, f32::min);
        let bottom = line.words.iter().map(|w| w.y + w.h).fold(0.0, f32::max);
        // The letter box (0.88 em above the baseline, 0.22 below) matches the line height.
        let size = ((bottom - top) * at.scale / 1.1).max(1.0);
        for word in &line.words {
            let origin = place(word.x, bottom - 0.22 * size / at.scale);
            let (x, y) = origin;
            let (x1, y1) = place(word.x + word.w, top);
            out.push(Reading {
                text: word.text.clone(),
                area: [x.min(x1), y.min(y1), x.max(x1), y.max(y1)],
                origin,
                width: word.w * at.scale,
                size,
                angle: found.angle,
            });
        }
    }
    out
}

/// Whether two readings are of the same place.
fn is_same_place(a: Rect, b: Rect) -> bool {
    let common = |i: usize| a[i + 2].min(b[i + 2]) - a[i].max(b[i]);
    let least = |i: usize| (a[i + 2] - a[i]).min(b[i + 2] - b[i]);
    common(1) > least(1) * 0.4 && common(0) > least(0) * 0.25
}

/// Signs that seldom appear in a text, and digits stuck to letters: likely mistakes.
fn oddities(text: &str) -> usize {
    let strange = text
        .chars()
        .filter(|c| !c.is_alphanumeric() && !" .,-@/()%:$#".contains(*c))
        .count();
    let mixed = text
        .chars()
        .zip(text.chars().skip(1))
        .filter(|(a, b)| {
            a.is_alphanumeric() && b.is_alphanumeric() && a.is_numeric() != b.is_numeric()
        })
        .count();
    strange + mixed
}

/// The most repeated reading of each place; when they all differ, the cleanest one.
fn agree(several: Vec<Vec<Reading>>) -> Vec<Reading> {
    let all: Vec<(usize, Reading)> = several
        .into_iter()
        .enumerate()
        .flat_map(|(pass, words)| words.into_iter().map(move |w| (pass, w)))
        .collect();
    // Words of a pass may be split differently in another, so places are joined in groups
    let mut group: Vec<usize> = (0..all.len()).collect();
    for i in 0..all.len() {
        for j in 0..i {
            let joined = group[i] == group[j] || all[i].0 == all[j].0;
            if !joined && is_same_place(all[i].1.area, all[j].1.area) {
                let (from, to) = (group[i], group[j]);
                group
                    .iter_mut()
                    .filter(|g| **g == from)
                    .for_each(|g| *g = to);
            }
        }
    }
    let mut out = Vec::new();
    for own in 0..all.len() {
        let members: Vec<&(usize, Reading)> = all
            .iter()
            .zip(&group)
            .filter(|(_, g)| **g == own)
            .map(|(word, _)| word)
            .collect();
        let texts: Vec<(usize, String)> = (0..READINGS.len())
            .map(|pass| {
                let mut words: Vec<&Reading> = members
                    .iter()
                    .filter(|(p, _)| *p == pass)
                    .map(|(_, w)| w)
                    .collect();
                words.sort_by(|a, b| a.area[0].total_cmp(&b.area[0]));
                let words: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
                (pass, words.join(" "))
            })
            .filter(|(_, text)| !text.is_empty())
            .collect();
        let best = texts.iter().max_by_key(|(pass, text)| {
            let votes = texts.iter().filter(|(_, other)| other == text).count();
            let odd = std::cmp::Reverse(oddities(text));
            (votes, odd, text.chars().count(), std::cmp::Reverse(*pass))
        });
        if let Some((best, _)) = best {
            let chosen = members.iter().filter(|(pass, _)| pass == best);
            out.extend(chosen.map(|(_, word)| word.clone()));
        }
    }
    out
}

/// Darker edges, for letters that were blurred when enlarging them.
fn sharpened(image: &image::RgbaImage) -> image::RgbaImage {
    let blurred = image::imageops::fast_blur(image, 2.0);
    let mut out = image.clone();
    for (px, soft) in out.pixels_mut().zip(blurred.pixels()) {
        for i in 0..3 {
            let (own, soft) = (f32::from(px.0[i]), f32::from(soft.0[i]));
            px.0[i] = (own + (own - soft) * 1.5).clamp(0.0, 255.0) as u8;
        }
    }
    out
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

/// Recognize the scanned pages, and the images of pages that also have text, and add what they
/// say as an invisible layer, so that it can be searched, copied, exported and redacted. Text
/// that is already there is left as it is.
pub fn ocr_pdf(input: &Path, language: &str, output: &Path) -> Result<OcrReport> {
    let mut doc = Document::load(input)?;
    if doc.is_encrypted() {
        return Err(PdfError::InvalidInput(
            "Document is password-protected; unlock it first".into(),
        ));
    }
    let mut scanned = Vec::new();
    for (number, page_id) in doc.get_pages() {
        let layout = page_layout(&doc, page_id)?;
        let glyphs = layout.glyphs;
        let letters = glyphs
            .iter()
            .filter(|g| g.text.contains(char::is_alphanumeric))
            .count();
        let (page_w, page_h) = displayed_size(&doc, page_id);
        let areas = if letters < FEW_LETTERS {
            vec![[0.0, 0.0, page_w, page_h]]
        } else {
            image_areas(&layout.images, page_w, page_h)
        };
        if !areas.is_empty() {
            let areas: Vec<_> = areas
                .into_iter()
                .map(|area| (area, density_of(&layout.images, area)))
                .collect();
            scanned.push((number, page_id, glyphs, areas));
        }
    }
    if scanned.is_empty() {
        return Err(PdfError::InvalidInput(
            "Every page already has text and there are no images to recognize".into(),
        ));
    }

    let mut report = OcrReport {
        language: pick_language(language)?,
        ..Default::default()
    };
    let recognizer = engine::Engine::new(&report.language)?;
    let pdf = Pdf::new(Arc::new(std::fs::read(input)?))
        .map_err(|e| PdfError::Render(format!("Could not parse PDF for rendering: {e:?}")))?;

    for (number, page_id, existing, areas) in scanned {
        let (page_w, page_h) = displayed_size(&doc, page_id);
        let max_side = engine::Engine::max_side() as f32;
        let mut drawn = None;

        let font = ensure_helvetica_font(&mut doc, page_id, false)?;
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tr", vec![3.into()]),
        ];
        let mut words = 0;
        for (area, density) in areas {
            // Drawn at its own resolution and then enlarged smoothly: letters read much better
            // than when the page is drawn bigger, which leaves the pixels as blocks.
            let density = density.min(max_side / page_w.max(page_h));
            let image = match drawn.take() {
                Some((d, image)) if d == density => image,
                _ => crate::render::page_image(&pdf, number, density)?,
            };
            let native = page_w / image.width() as f32;
            let (left, top) = (
                (area[0] / native).floor(),
                ((page_h - area[3]) / native).floor(),
            );
            let part = image::imageops::crop_imm(
                &image,
                left as u32,
                top as u32,
                ((area[2] - area[0]) / native).ceil() as u32,
                ((area[3] - area[1]) / native).ceil() as u32,
            )
            .to_image();
            drawn = Some((density, image));
            let look = |part: &image::RgbaImage, enlarge: f32| -> Result<Vec<Reading>> {
                let place = Place {
                    left: left * enlarge,
                    top: top * enlarge,
                    scale: native / enlarge,
                    page_h,
                };
                Ok(readings(&recognizer.recognize(part)?, part, &place))
            };
            let mut found = Vec::new();
            if density < FULL_DENSITY {
                let side = part.width().max(part.height()) as f32;
                let enlarge = (ENLARGED_DENSITY / density)
                    .min(MAX_ENLARGE)
                    .min(max_side / side)
                    .max(1.0);
                let mut several = Vec::new();
                for (relative, sharpen) in READINGS {
                    let enlarge = (enlarge * relative).max(1.0);
                    let mut enlarged = image::imageops::resize(
                        &part,
                        (part.width() as f32 * enlarge) as u32,
                        (part.height() as f32 * enlarge) as u32,
                        image::imageops::FilterType::Lanczos3,
                    );
                    if sharpen {
                        enlarged = sharpened(&enlarged);
                    }
                    several.push(look(&enlarged, enlarge)?);
                }
                found = agree(several);
            }
            // Large letters may be missed when enlarged: a second look adds what is missing
            let missing: Vec<Reading> = look(&part, 1.0)?
                .into_iter()
                .filter(|word| !found.iter().any(|f| overlaps(f.area, word.area)))
                .collect();
            found.extend(missing);

            for word in found {
                let em: f32 = word
                    .text
                    .chars()
                    .map(|c| standard_width("Helvetica", c).unwrap_or(556.0))
                    .sum();
                let repeated = existing
                    .iter()
                    .any(|g| !g.text.trim().is_empty() && overlaps(g.bbox, word.area));
                if em <= 0.0 || repeated {
                    continue;
                }
                let stretch = word.width / (em / 1000.0 * word.size) * 100.0;
                let (sin, cos) = word.angle.to_radians().sin_cos();
                let (x, y) = word.origin;
                ops.push(Operation::new(
                    "Tf",
                    vec![font.as_str().into(), word.size.into()],
                ));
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
            "No new text was recognized in the images".into(),
        ));
    }
    crate::save_doc_atomic(&mut doc, output)?;
    Ok(report)
}
