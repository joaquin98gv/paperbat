//! Drawing of new pages from scratch, for documents converted from other formats.

use crate::Result;
use crate::edit_in_place::standard_width;
use crate::page::encode_winansi_bytes;
use crate::sign::add_png_image;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use std::collections::HashMap;
use std::path::Path;

pub(crate) type Color = [f32; 3];

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TextStyle {
    pub(crate) size: f32,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) color: Color,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 11.0,
            bold: false,
            italic: false,
            color: [0.0; 3],
        }
    }
}

impl TextStyle {
    fn font(&self) -> (&'static str, &'static str) {
        match (self.bold, self.italic) {
            (false, false) => ("F1", "Helvetica"),
            (true, false) => ("F2", "Helvetica-Bold"),
            (false, true) => ("F3", "Helvetica-Oblique"),
            (true, true) => ("F4", "Helvetica-BoldOblique"),
        }
    }

    pub(crate) fn width(&self, text: &str) -> f32 {
        // Slanted letters are as wide as upright ones
        let font = if self.bold {
            "Helvetica-Bold"
        } else {
            "Helvetica"
        };
        let width = |c| standard_width(font, c).unwrap_or(560.0);
        text.chars().map(width).sum::<f32>() * self.size / 1000.0
    }
}

/// A new document, page by page.
pub(crate) struct Painter {
    doc: Document,
    tree: ObjectId,
    fonts: Dictionary,
    pages: Vec<Object>,
    /// Pictures already in the file, by content: logos are repeated on every page
    images: HashMap<Vec<u8>, (ObjectId, u32, u32)>,
}

/// One page. Positions are in points from its top left corner.
pub(crate) struct Canvas {
    pub(crate) width: f32,
    pub(crate) height: f32,
    ops: Vec<u8>,
    images: Dictionary,
}

impl Painter {
    pub(crate) fn new() -> Self {
        let mut doc = Document::with_version("1.7");
        let tree = doc.new_object_id();
        let mut fonts = Dictionary::new();
        for style in 0..4 {
            let style = TextStyle {
                bold: style & 1 == 1,
                italic: style & 2 == 2,
                ..TextStyle::default()
            };
            let (key, base) = style.font();
            let font = doc.add_object(dictionary! {
                "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base,
                "Encoding" => "WinAnsiEncoding",
            });
            fonts.set(key, font);
        }
        Self {
            doc,
            tree,
            fonts,
            pages: Vec::new(),
            images: HashMap::new(),
        }
    }

    pub(crate) fn add_page(&mut self, canvas: Canvas) {
        let mut content = Stream::new(Dictionary::new(), canvas.ops);
        // An uncompressed page is still a valid page
        let _ = content.compress();
        let content = self.doc.add_object(content);
        let page = self.doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => self.tree,
            "MediaBox" => vec![0.into(), 0.into(), canvas.width.into(), canvas.height.into()],
            "Resources" => dictionary! {
                "Font" => self.fonts.clone(),
                "XObject" => canvas.images,
            },
            "Contents" => content,
        });
        self.pages.push(page.into());
    }

    pub(crate) fn finish(mut self, title: &str, output: &Path) -> Result<u32> {
        let count = self.pages.len() as u32;
        let tree = dictionary! {
            "Type" => "Pages", "Count" => i64::from(count), "Kids" => self.pages,
        };
        self.doc.objects.insert(self.tree, tree.into());
        let info = self.doc.add_object(dictionary! {
            "Title" => lopdf::text_string(title),
            "Creator" => Object::string_literal("Quinti"),
        });
        let catalog = self.doc.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => self.tree,
        });
        self.doc.trailer.set("Root", catalog);
        self.doc.trailer.set("Info", info);
        crate::save_doc_atomic(&mut self.doc, output)?;
        Ok(count)
    }
}

impl Canvas {
    pub(crate) fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            ops: Vec::new(),
            images: Dictionary::new(),
        }
    }

    pub(crate) fn op(&mut self, text: &str) {
        self.ops.extend_from_slice(text.as_bytes());
        self.ops.push(b'\n');
    }

    pub(crate) fn save(&mut self) {
        self.op("q");
    }

    pub(crate) fn restore(&mut self) {
        self.op("Q");
    }

    /// Turn what follows `degrees` clockwise around a point.
    pub(crate) fn rotate(&mut self, degrees: f32, (cx, cy): (f32, f32)) {
        let (sin, cos) = (-degrees).to_radians().sin_cos();
        let cy = self.height - cy;
        let (dx, dy) = (cx - cx * cos + cy * sin, cy - cx * sin - cy * cos);
        self.op(&format!("{cos} {sin} {} {cos} {dx} {dy} cm", -sin));
    }

    pub(crate) fn clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let y = self.height - y - h;
        self.op(&format!("{x} {y} {w} {h} re W n"));
    }

    pub(crate) fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, [r, g, b]: Color) {
        let y = self.height - y - h;
        self.op(&format!("{r} {g} {b} rg {x} {y} {w} {h} re f"));
    }

    pub(crate) fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, [r, g, b]: Color) {
        let h = self.height;
        self.op(&format!(
            "{r} {g} {b} RG {width} w {} {} m {} {} l S",
            from.0,
            h - from.1,
            to.0,
            h - to.1
        ));
    }

    /// A closed shape made of curves: its first point, then three points per curve.
    pub(crate) fn shape(
        &mut self,
        points: &[(f32, f32)],
        fill: Option<Color>,
        stroke: Option<(Color, f32)>,
    ) {
        let how = match (fill, stroke) {
            (Some(_), Some(_)) => "b",
            (Some(_), None) => "f",
            (None, Some(_)) => "s",
            (None, None) => return,
        };
        let mut ops = String::new();
        if let Some([r, g, b]) = fill {
            ops.push_str(&format!("{r} {g} {b} rg "));
        }
        if let Some(([r, g, b], width)) = stroke {
            ops.push_str(&format!("{r} {g} {b} RG {width} w "));
        }
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        ops.push_str(&format!("{} {} m ", first.0, self.height - first.1));
        for curve in rest.as_chunks::<3>().0 {
            for (x, y) in curve {
                ops.push_str(&format!("{x} {} ", self.height - y));
            }
            ops.push_str("c ");
        }
        ops.push_str(how);
        self.op(&ops);
    }

    /// Text whose baseline starts at the given point.
    pub(crate) fn text(&mut self, x: f32, baseline: f32, text: &str, style: &TextStyle) {
        if text.trim().is_empty() {
            return;
        }
        let [r, g, b] = style.color;
        let y = self.height - baseline;
        let (font, _) = style.font();
        let head = format!("BT {r} {g} {b} rg /{font} {} Tf {x} {y} Td (", style.size);
        self.ops.extend_from_slice(head.as_bytes());
        for byte in encode_winansi_bytes(text) {
            if matches!(byte, b'(' | b')' | b'\\') {
                self.ops.push(b'\\');
            }
            self.ops.push(byte);
        }
        self.op(") Tj ET");
    }

    /// A picture filling the rectangle. Formats that cannot be read are left out.
    pub(crate) fn image(
        &mut self,
        painter: &mut Painter,
        bytes: &[u8],
        [x, y, w, h]: [f32; 4],
        // Parts of the picture cut away at the left, top, right and bottom, from 0 to 1
        [left, top, right, bottom]: [f32; 4],
    ) -> bool {
        let known = painter.images.get(bytes).copied();
        let Some(image) = known.or_else(|| add_picture(&mut painter.doc, bytes)) else {
            return false;
        };
        if known.is_none() {
            painter.images.insert(bytes.to_vec(), image);
        }
        let key = format!("I{}", image.0.0);
        self.images.set(key.as_bytes().to_vec(), image.0);
        self.save();
        let cut = [left, top, right, bottom].iter().any(|c| c.abs() > 0.0001);
        let (mut ix, mut iy, mut iw, mut ih) = (x, y, w, h);
        if cut {
            self.clip(x, y, w, h);
            iw = w / (1.0 - left - right).max(0.01);
            ih = h / (1.0 - top - bottom).max(0.01);
            ix = x - iw * left;
            iy = y - ih * top;
        }
        let iy = self.height - iy - ih;
        self.op(&format!("{iw} 0 0 {ih} {ix} {iy} cm /{key} Do"));
        self.restore();
        true
    }
}

/// JPEG pictures are stored as they are; the others are decoded.
fn add_picture(doc: &mut Document, bytes: &[u8]) -> Option<(ObjectId, u32, u32)> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let image = image::load_from_memory(bytes).ok()?;
        let space = match image.color() {
            image::ColorType::L8 => Some("DeviceGray"),
            image::ColorType::Rgb8 => Some("DeviceRGB"),
            _ => None,
        };
        // Four channels decode to RGB too, but their data is not
        let channels = jpeg_channels(bytes);
        if let Some(space) = space.filter(|_| channels != Some(4)) {
            let (w, h) = (image.width(), image.height());
            let id = doc.add_object(Stream::new(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Image",
                    "Width" => i64::from(w), "Height" => i64::from(h),
                    "ColorSpace" => space, "BitsPerComponent" => 8, "Filter" => "DCTDecode",
                },
                bytes.to_vec(),
            ));
            return Some((id, w, h));
        }
    }
    add_png_image(doc, bytes).ok()
}

fn jpeg_channels(bytes: &[u8]) -> Option<u8> {
    let mut at = 2;
    while at + 9 < bytes.len() {
        if bytes[at] != 0xFF {
            return None;
        }
        let marker = bytes[at + 1];
        if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            return bytes.get(at + 9).copied();
        }
        at += 2 + u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]) as usize;
    }
    None
}

/// Split text into lines no wider than `width`. Words that do not fit alone are cut.
pub(crate) fn wrap(text: &str, style: &TextStyle, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_inclusive(' ') {
            if !line.is_empty()
                && style.width(line.trim_end()) + style.width(word.trim_end()) > width
            {
                lines.push(std::mem::take(&mut line).trim_end().to_string());
            }
            if style.width(word.trim_end()) <= width {
                line.push_str(word);
                continue;
            }
            for c in word.chars() {
                line.push(c);
                if style.width(&line) > width && line.chars().count() > 1 {
                    line.pop();
                    lines.push(std::mem::take(&mut line));
                    line.push(c);
                }
            }
        }
        lines.push(line.trim_end().to_string());
    }
    lines
}
