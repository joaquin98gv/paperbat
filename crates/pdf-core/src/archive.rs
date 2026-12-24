//! PDF/A-2b: documents that will look the same in many years, with everything they need inside.
//!
//! Fonts that are missing are taken from the system. Pages that cannot meet the standard as they
//! are (fonts that are nowhere, inks of a printing press) are drawn as an image with their text
//! under it.

use crate::annots::{annots_of, iso_date, pdf_date_now, set_annots};
use crate::edit_in_place::{page_resources, resolve_obj};
use crate::forms_bookmarks::{decode_pdf_string, is_font_embedded};
use crate::page::{displayed_size, displayed_to_user, winansi, winansi_char};
use crate::paragraphs::split_lines;
use crate::redact::{Glyph, page_layout, transformed_bbox};
use crate::render::page_image;
use crate::truetype::Font;
use crate::{PdfError, Result};
use hayro::hayro_syntax::Pdf;
use image::{DynamicImage, codecs::jpeg::JpegEncoder};
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream, StringFormat,
    content::{Content, Operation},
    dictionary,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ArchiveReport {
    pub pages: u32,
    /// Fonts taken from the system
    pub embedded_fonts: Vec<String>,
    /// Pages that had to become an image, with their text under it
    pub drawn_pages: Vec<u32>,
    /// What the standard does not allow and was taken out
    pub removed: Vec<String>,
}

fn name_of<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> &'a [u8] {
    dict.get(key)
        .ok()
        .and_then(|o| resolve_obj(doc, o)?.as_name().ok())
        .unwrap_or_default()
}

/// Every dictionary inside an object, from the inside out.
fn visit(object: &mut Object, change: &mut impl FnMut(&mut Dictionary)) {
    match object {
        Object::Array(items) => items.iter_mut().for_each(|o| visit(o, change)),
        Object::Dictionary(dict) => {
            dict.iter_mut().for_each(|(_, o)| visit(o, change));
            change(dict);
        }
        Object::Stream(stream) => {
            stream.dict.iter_mut().for_each(|(_, o)| visit(o, change));
            change(&mut stream.dict);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

fn is_font(dict: &Dictionary) -> bool {
    let simple = [b"Type1".as_slice(), b"TrueType", b"MMType1", b"Type0"];
    dict.has(b"BaseFont")
        && dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .is_ok_and(|s| simple.contains(&s))
}

/// File of the system with the font a document asks for.
fn system_font(base: &str) -> Option<PathBuf> {
    let name: String = base
        .rsplit('+')
        .next()?
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let others = ["narrow", "black", "light", "condensed", "semi", "rounded"];
    if others.iter().any(|o| name.contains(o)) {
        return None;
    }
    // Regular, bold, italic, bold italic
    let families: [(&str, [&str; 4]); 10] = [
        ("helvetica", ["arial", "arialbd", "ariali", "arialbi"]),
        ("arial", ["arial", "arialbd", "ariali", "arialbi"]),
        ("times", ["times", "timesbd", "timesi", "timesbi"]),
        ("courier", ["cour", "courbd", "couri", "courbi"]),
        ("calibri", ["calibri", "calibrib", "calibrii", "calibriz"]),
        ("verdana", ["verdana", "verdanab", "verdanai", "verdanaz"]),
        ("georgia", ["georgia", "georgiab", "georgiai", "georgiaz"]),
        ("tahoma", ["tahoma", "tahomabd", "", ""]),
        ("trebuchet", ["trebuc", "trebucbd", "trebucit", "trebucbi"]),
        ("segoeui", ["segoeui", "segoeuib", "segoeuii", "segoeuiz"]),
    ];
    let (_, files) = families.iter().find(|(f, _)| name.starts_with(f))?;
    let bold = usize::from(name.contains("bold"));
    let italic = usize::from(name.contains("italic") || name.contains("oblique"));
    let file = files[bold + italic * 2];
    let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    let path = PathBuf::from(windows)
        .join("Fonts")
        .join(format!("{file}.ttf"));
    (!file.is_empty() && path.is_file()).then_some(path)
}

/// Letters of a simple font by code, if all of them are in Windows Latin.
fn letters_of(doc: &Document, font: &Dictionary) -> Option<BTreeMap<u8, char>> {
    let mut letters: BTreeMap<u8, char> = (32..=255)
        .filter_map(|code| Some((code, winansi_char(code)?)))
        .collect();
    let encoding = font.get(b"Encoding").ok().and_then(|o| resolve_obj(doc, o));
    let (base, differences) = match encoding {
        Some(Object::Name(name)) => (name.as_slice(), None),
        Some(Object::Dictionary(d)) => (
            name_of(doc, d, b"BaseEncoding"),
            d.get(b"Differences").ok().and_then(|o| resolve_obj(doc, o)),
        ),
        _ => (b"".as_slice(), None),
    };
    if base != b"WinAnsiEncoding" {
        // The other encodings match it in the plain letters only
        if name_of(doc, font, b"Subtype") != b"TrueType" {
            letters.insert(39, '\u{2019}');
            letters.insert(96, '\u{2018}');
        }
        letters.retain(|code, _| *code < 127);
    }
    if let Some(Object::Array(items)) = differences {
        let mut code = 0u16;
        for item in items {
            match item {
                Object::Name(name) => {
                    let own = u8::try_from(code).ok()?;
                    let name = std::str::from_utf8(name).ok()?;
                    if name == ".notdef" {
                        letters.remove(&own);
                    } else {
                        letters.insert(own, crate::page::glyph_char(name)?);
                    }
                    code += 1;
                }
                other => code = u16::try_from(other.as_i64().ok()?).ok()?,
            }
        }
    }
    Some(letters)
}

/// The same font with its program inside, taken from the system.
fn complete_font(doc: &mut Document, font: &Dictionary) -> Option<Dictionary> {
    if name_of(doc, font, b"Subtype") == b"Type0" {
        return None;
    }
    let base = String::from_utf8_lossy(name_of(doc, font, b"BaseFont")).to_string();
    let program = Font::parse(std::fs::read(system_font(&base)?).ok()?)?;
    let letters = letters_of(doc, font)?;
    if !program.can_embed() {
        return None;
    }
    let width = |code: u8| {
        let glyph = letters.get(&code).and_then(|c| program.glyph(*c));
        program.width(glyph.unwrap_or(0)).round()
    };
    // Letters placed for a font of other widths would not fit
    let first = font.get(b"FirstChar").and_then(Object::as_i64).unwrap_or(0);
    let widths = font
        .get(b"Widths")
        .ok()
        .and_then(|o| resolve_obj(doc, o)?.as_array().ok());
    for (i, own) in widths.into_iter().flatten().enumerate() {
        let own = resolve_obj(doc, own)?.as_float().ok()?;
        let Ok(code) = u8::try_from(first + i as i64) else {
            continue;
        };
        if own > 0.0 && letters.contains_key(&code) && (own - width(code)).abs() > 12.0 {
            return None;
        }
    }

    let subset = program.subset(&letters.values().copied().collect())?;
    let (bbox, ascent, descent, slant) = program.shape()?;
    let name = format!("QUINTI+{}", base.rsplit('+').next()?.replace(' ', ""));
    let mut file = Stream::new(dictionary! { "Length1" => subset.len() as i64 }, subset);
    file.compress().ok()?;
    let file = doc.add_object(file);
    let descriptor = doc.add_object(dictionary! {
        "Type" => "FontDescriptor",
        "FontName" => name.as_str(),
        "Flags" => 32,
        "FontBBox" => bbox.map(|v| Object::from(v.round())).to_vec(),
        "ItalicAngle" => slant,
        "Ascent" => ascent.round(),
        "Descent" => descent.round(),
        "CapHeight" => (ascent * 0.79).round(),
        "StemV" => 80,
        "FontFile2" => file,
    });
    // Only the letters that differ from Windows Latin have to be told
    let mut differences = Vec::new();
    for (code, letter) in &letters {
        if winansi_char(*code) != Some(*letter) {
            differences.push(Object::from(i64::from(*code)));
            differences.push(Object::Name(crate::page::char_glyph(*letter)?.into()));
        }
    }
    let encoding = if differences.is_empty() {
        Object::Name(b"WinAnsiEncoding".to_vec())
    } else {
        Object::Dictionary(dictionary! {
            "Type" => "Encoding",
            "BaseEncoding" => "WinAnsiEncoding",
            "Differences" => differences,
        })
    };
    let mut out = dictionary! {
        "Type" => "Font",
        "Subtype" => "TrueType",
        "BaseFont" => name.as_str(),
        "FirstChar" => 32,
        "LastChar" => 255,
        "Widths" => (32..=255).map(|c| Object::from(width(c))).collect::<Vec<_>>(),
        "Encoding" => encoding,
        "FontDescriptor" => descriptor,
    };
    if let Ok(map) = font.get(b"ToUnicode") {
        out.set("ToUnicode", map.clone());
    }
    Some(out)
}

/// Put inside the document the fonts it only mentions. Returns their names.
fn complete_fonts(doc: &mut Document) -> Vec<String> {
    let mut missing: Vec<Dictionary> = Vec::new();
    for object in doc.objects.values() {
        // Fonts written inside other objects are visited too
        visit(&mut object.clone(), &mut |dict| {
            if is_font(dict) && !missing.contains(dict) {
                missing.push(dict.clone());
            }
        });
    }
    missing.retain(|font| !is_font_embedded(doc, font));
    let mut names = BTreeSet::new();
    let ready: Vec<(Dictionary, Dictionary)> = missing
        .into_iter()
        .filter_map(|font| {
            let new = complete_font(doc, &font)?;
            let name = name_of(doc, &font, b"BaseFont");
            names.insert(String::from_utf8_lossy(name).to_string());
            Some((font, new))
        })
        .collect();
    for object in doc.objects.values_mut() {
        visit(object, &mut |dict| {
            if is_font(dict)
                && let Some((_, new)) = ready.iter().find(|(old, _)| old == dict)
            {
                *dict = new.clone();
            }
        });
    }
    names.into_iter().collect()
}

// ---------------------------------------------------------------------------
// Pages that cannot stay as they are
// ---------------------------------------------------------------------------

/// Looks for what the standard does not allow in what a page uses.
struct Search<'a> {
    doc: &'a Document,
    seen: HashSet<ObjectId>,
    /// Text that is not drawn needs no font
    ignore_fonts: bool,
}

impl Search<'_> {
    fn ink(content: &[u8]) -> bool {
        Content::decode(content).is_ok_and(|c| {
            c.operations.iter().any(|op| match op.operator.as_str() {
                "k" | "K" => true,
                "cs" | "CS" => op
                    .operands
                    .first()
                    .is_some_and(|o| o.as_name().is_ok_and(|n| n == b"DeviceCMYK")),
                // Images written in the content
                "BI" => op.operands.iter().any(|o| {
                    matches!(o, Object::Stream(s) if s.dict.iter().any(|(_, v)| {
                        v.as_name().is_ok_and(|n| matches!(n, b"CMYK" | b"DeviceCMYK" | b"LZW" | b"LZWDecode"))
                    }))
                }),
                _ => false,
            })
        })
    }

    fn is_wrong(&mut self, object: &Object) -> bool {
        match object {
            Object::Reference(id) => {
                let doc = self.doc;
                self.seen.insert(*id) && doc.get_object(*id).is_ok_and(|o| self.is_wrong(o))
            }
            Object::Name(name) => name == b"DeviceCMYK",
            Object::Array(items) => items.iter().any(|o| self.is_wrong(o)),
            Object::Dictionary(dict) => self.is_wrong_dict(dict),
            Object::Stream(stream) => {
                let subtype = stream.dict.get(b"Subtype").and_then(Object::as_name).ok();
                let drawing = subtype == Some(b"Form") || stream.dict.has(b"PatternType");
                let content = || {
                    stream
                        .decompressed_content()
                        .unwrap_or_else(|_| stream.content.clone())
                };
                (drawing && Self::ink(&content())) || self.is_wrong_dict(&stream.dict)
            }
            _ => false,
        }
    }

    fn is_wrong_dict(&mut self, dict: &Dictionary) -> bool {
        if is_font(dict) {
            return !self.ignore_fonts && !is_font_embedded(self.doc, dict);
        }
        // Up the tree there are other pages
        let up: [&[u8]; 6] = [b"Parent", b"P", b"Dest", b"A", b"StructParent", b"Popup"];
        dict.iter()
            .any(|(key, value)| !up.contains(&key.as_slice()) && self.is_wrong(value))
    }
}

fn cannot_stay(doc: &Document, page: ObjectId, glyphs: &[Glyph]) -> bool {
    let mut search = Search {
        doc,
        seen: HashSet::new(),
        ignore_fonts: glyphs.iter().all(|g| g.invisible),
    };
    Search::ink(&doc.get_page_content(page))
        || search.is_wrong_dict(&page_resources(doc, page))
        || annots_of(doc, page).iter().any(|a| search.is_wrong(a))
}

/// Text that is read and searched, but not seen: the page is already drawn under it.
fn hidden_text(glyphs: &[Glyph], width: impl Fn(char) -> f32) -> Vec<Operation> {
    let mut ops = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tr", vec![3.into()]),
    ];
    for line in split_lines_with_hidden(glyphs) {
        let em: f32 = line.text.chars().map(&width).sum();
        let (sin, cos) = line.angle.to_radians().sin_cos();
        let [x0, y0, x1, y1] = line.bbox;
        let long = if sin.abs() > cos.abs() {
            y1 - y0
        } else {
            x1 - x0
        };
        if em <= 0.0 || long <= 0.0 {
            continue;
        }
        let stretch = long / (em / 1000.0 * line.size) * 100.0;
        ops.push(Operation::new("Tf", vec!["F0".into(), line.size.into()]));
        ops.push(Operation::new("Tz", vec![stretch.into()]));
        let (x, y) = line.origin;
        ops.push(Operation::new(
            "Tm",
            [cos, sin, -sin, cos, x, y].map(Object::from).to_vec(),
        ));
        ops.push(Operation::new("Tj", vec![winansi(&line.text)]));
    }
    ops.push(Operation::new("ET", vec![]));
    ops
}

fn split_lines_with_hidden(glyphs: &[Glyph]) -> Vec<crate::paragraphs::Line> {
    let mut all = glyphs.to_vec();
    all.iter_mut().for_each(|g| g.invisible = false);
    split_lines(&all)
}

/// Replace the page by its drawing, at 200 dpi.
fn draw_page(
    doc: &mut Document,
    page: ObjectId,
    number: u32,
    drawn: &Pdf,
    glyphs: &[Glyph],
) -> Result<()> {
    const SCALE: f32 = 200.0 / 72.0;
    let (w, h) = displayed_size(doc, page);
    let image = DynamicImage::ImageRgba8(page_image(drawn, number, SCALE.min(5000.0 / w.max(h)))?);
    let image = image.to_rgb8();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&image)?;
    let picture = doc.add_object(
        Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => i64::from(image.width()),
                "Height" => i64::from(image.height()),
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpeg,
        )
        .with_compression(false),
    );
    let font = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let mut operations = vec![
        Operation::new("q", vec![]),
        Operation::new("cm", [w, 0.0, 0.0, h, 0.0, 0.0].map(Object::from).to_vec()),
        Operation::new("Do", vec!["Im0".into()]),
        Operation::new("Q", vec![]),
    ];
    operations.extend(hidden_text(glyphs, |c| {
        crate::edit_in_place::standard_width("Helvetica", c).unwrap_or(556.0)
    }));
    let content = doc.add_object(Stream::new(
        dictionary! {},
        Content { operations }.encode()?,
    ));

    // Links go on working: they are moved to the new page, which is not turned
    let [a, b, c, d, e, f] = displayed_to_user(doc, page);
    let back = [a, c, b, d, -(a * e + b * f), -(c * e + d * f)];
    let mut links = Vec::new();
    for annot in annots_of(doc, page) {
        let Some(Ok(dict)) = resolve_obj(doc, &annot).map(Object::as_dict) else {
            continue;
        };
        if name_of(doc, dict, b"Subtype") != b"Link" {
            continue;
        }
        let rect: Vec<f32> = dict
            .get(b"Rect")
            .ok()
            .and_then(|o| resolve_obj(doc, o)?.as_array().ok())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_float().ok())
            .collect();
        let Ok(rect) = <[f32; 4]>::try_from(rect) else {
            continue;
        };
        let mut link = dict.clone();
        let rect = transformed_bbox(back, rect).map(Object::from).to_vec();
        link.set("Rect", rect);
        link.remove(b"QuadPoints");
        links.push(link);
    }
    let links: Vec<Object> = links
        .into_iter()
        .map(|link| Object::Reference(doc.add_object(link)))
        .collect();

    let parent = doc.get_dictionary(page)?.get(b"Parent")?.clone();
    doc.set_object(
        page,
        dictionary! {
            "Type" => "Page",
            "Parent" => parent,
            "MediaBox" => vec![0.into(), 0.into(), w.into(), h.into()],
            "CropBox" => vec![0.into(), 0.into(), w.into(), h.into()],
            "Rotate" => 0,
            "Resources" => dictionary! {
                "XObject" => dictionary! { "Im0" => picture },
                "Font" => dictionary! { "F0" => font },
            },
            "Contents" => content,
            "Annots" => links,
        },
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// What is not allowed
// ---------------------------------------------------------------------------

/// Whether an action only moves around the document or opens a page of the internet.
fn is_plain_action(doc: &Document, action: &Object) -> bool {
    match resolve_obj(doc, action) {
        Some(Object::Dictionary(d)) => matches!(
            name_of(doc, d, b"S"),
            b"GoTo" | b"GoToR" | b"URI" | b"Named" | b"SubmitForm" | b"Thread"
        ),
        // A destination
        Some(Object::Array(_) | Object::Name(_) | Object::String(..)) => true,
        _ => false,
    }
}

fn clean_annotations(
    doc: &mut Document,
    page: ObjectId,
    removed: &mut BTreeSet<&'static str>,
) -> Result<()> {
    const HIDDEN: i64 = 1 << 1;
    const PRINT: i64 = 1 << 2;
    /// Invisible, not shown on screen, shown on hover
    const NOT_ALLOWED: i64 = 1 | (1 << 5) | (1 << 8);
    let mut kept = Vec::new();
    for annot in annots_of(doc, page) {
        let Some(Ok(mut dict)) = resolve_obj(doc, &annot).map(|o| o.as_dict().cloned()) else {
            continue;
        };
        let kind = name_of(doc, &dict, b"Subtype").to_vec();
        let flags = dict.get(b"F").and_then(Object::as_i64).unwrap_or(0);
        if flags & HIDDEN != 0 {
            removed.insert("hidden annotations");
            continue;
        }
        if matches!(
            kind.as_slice(),
            b"3D" | b"Sound" | b"Screen" | b"Movie" | b"RichMedia" | b"FileAttachment"
        ) {
            removed.insert("sound, video and attached files");
            continue;
        }
        dict.set("F", (flags | PRINT) & !NOT_ALLOWED);
        if dict.remove(b"AA").is_some() {
            removed.insert("automatic actions");
        }
        if dict.get(b"A").is_ok_and(|a| !is_plain_action(doc, a)) {
            dict.remove(b"A");
            removed.insert("automatic actions");
        }
        if kind != b"Popup" && kind != b"Link" {
            let normal = dict
                .get(b"AP")
                .ok()
                .and_then(|o| resolve_obj(doc, o)?.as_dict().ok()?.get(b"N").ok())
                .filter(|n| resolve_obj(doc, n).is_some_and(|o| !o.is_null()))
                .cloned();
            let normal = normal.unwrap_or_else(|| {
                let empty = dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Form",
                    "BBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
                };
                Object::Reference(doc.add_object(Stream::new(empty, Vec::new())))
            });
            dict.set("AP", dictionary! { "N" => normal });
        }
        kept.push(match annot {
            Object::Reference(id) => {
                doc.set_object(id, dict);
                annot
            }
            _ => Object::Dictionary(dict),
        });
    }
    if kept.is_empty() {
        doc.get_object_mut(page)?.as_dict_mut()?.remove(b"Annots");
        return Ok(());
    }
    set_annots(doc, page, kept)
}

fn clean_catalog(doc: &mut Document, removed: &mut BTreeSet<&'static str>) -> Result<Dictionary> {
    let mut catalog = doc.catalog()?.clone();
    if catalog
        .get(b"OpenAction")
        .is_ok_and(|a| !is_plain_action(doc, a))
    {
        catalog.remove(b"OpenAction");
        removed.insert("automatic actions");
    }
    if catalog.remove(b"AA").is_some() {
        removed.insert("automatic actions");
    }
    for key in [b"Requirements".as_slice(), b"Collection", b"Perms", b"AF"] {
        catalog.remove(key);
    }
    let inner = |doc: &Document, dict: &Dictionary, key: &[u8]| {
        dict.get(key)
            .ok()
            .and_then(|o| resolve_obj(doc, o)?.as_dict().ok())
            .cloned()
    };
    if let Some(mut names) = inner(doc, &catalog, b"Names") {
        if names.remove(b"JavaScript").is_some() {
            removed.insert("automatic actions");
        }
        if names.remove(b"EmbeddedFiles").is_some() {
            removed.insert("sound, video and attached files");
        }
        names.remove(b"AlternatePresentations");
        catalog.set("Names", names);
    }
    if let Some(mut form) = inner(doc, &catalog, b"AcroForm") {
        form.remove(b"NeedAppearances");
        form.remove(b"XFA");
        catalog.set("AcroForm", form);
    }
    if let Some(mut layers) = inner(doc, &catalog, b"OCProperties") {
        let tidy = |config: &mut Dictionary, name: String| {
            config.remove(b"AS");
            if !config.has(b"Name") {
                config.set("Name", lopdf::text_string(&name));
            }
        };
        if let Some(mut main) = inner(doc, &layers, b"D") {
            tidy(&mut main, "Quinti".into());
            layers.set("D", main);
        }
        layers.remove(b"Configs");
        catalog.set("OCProperties", layers);
    }
    Ok(catalog)
}

/// Details inside fonts, images and drawings.
fn clean_details(doc: &mut Document, catalog: ObjectId) -> Result<()> {
    for (id, object) in &mut doc.objects {
        visit(object, &mut |dict| {
            let is = |key: &[u8], value: &[u8]| {
                dict.get(key)
                    .and_then(Object::as_name)
                    .is_ok_and(|n| n == value)
            };
            if is(b"Type", b"FontDescriptor") {
                dict.remove(b"CharSet");
                dict.remove(b"CIDSet");
            } else if is(b"Subtype", b"CIDFontType2") && !dict.has(b"CIDToGIDMap") {
                dict.set("CIDToGIDMap", "Identity");
            } else if is(b"Subtype", b"Image") {
                for key in [b"Interpolate".as_slice(), b"Alternates", b"OPI"] {
                    dict.remove(key);
                }
            } else if is(b"Subtype", b"Form") {
                for key in [b"OPI".as_slice(), b"PS", b"Ref", b"Subtype2"] {
                    dict.remove(key);
                }
            } else if is(b"Type", b"ExtGState") {
                for key in [b"TR".as_slice(), b"TR2", b"HTP", b"HTO"] {
                    dict.remove(key);
                }
            }
            if *id != catalog
                && dict
                    .get(b"Metadata")
                    .is_ok_and(|m| m.as_reference().is_ok())
            {
                dict.remove(b"Metadata");
            }
        });
        // An old compression that is not allowed
        if let Object::Stream(stream) = object {
            let old = |f: &Object| f.as_name().is_ok_and(|n| n == b"LZWDecode");
            let uses_old = stream
                .dict
                .get(b"Filter")
                .is_ok_and(|f| old(f) || f.as_array().is_ok_and(|list| list.iter().any(old)));
            if uses_old {
                let plain = stream.decompressed_content()?;
                stream.dict.remove(b"DecodeParms");
                stream.dict.remove(b"Filter");
                stream.set_content(plain);
                stream.compress()?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Colours and description of the document
// ---------------------------------------------------------------------------

/// Colour profile of screens (sRGB), written from its public definition.
fn srgb_profile() -> Vec<u8> {
    let number = |v: f64| ((v * 65_536.0).round() as i32).to_be_bytes();
    let point = |xyz: [f64; 3]| {
        let mut tag = b"XYZ \0\0\0\0".to_vec();
        xyz.iter().for_each(|v| tag.extend(number(*v)));
        tag
    };
    let mut curve = b"curv\0\0\0\0".to_vec();
    curve.extend(1024u32.to_be_bytes());
    for i in 0..1024 {
        let v = f64::from(i) / 1023.0;
        let light = if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
        curve.extend(((light * 65_535.0).round() as u16).to_be_bytes());
    }
    let mut title = b"desc\0\0\0\0\0\0\0\x05sRGB\0".to_vec();
    title.resize(title.len() + 78, 0);
    let tags: [(&[u8; 4], Vec<u8>); 7] = [
        (b"desc", title),
        (b"cprt", b"text\0\0\0\0Public domain\0".to_vec()),
        (b"wtpt", point([0.9642, 1.0, 0.8249])),
        (b"rXYZ", point([0.436_07, 0.222_49, 0.013_92])),
        (b"gXYZ", point([0.385_15, 0.716_87, 0.097_08])),
        (b"bXYZ", point([0.143_07, 0.060_61, 0.714_10])),
        (b"rTRC", curve),
    ];
    let count = tags.len() + 2;
    let mut table = (count as u32).to_be_bytes().to_vec();
    let mut data = Vec::new();
    let start = 128 + 4 + count * 12;
    for (tag, content) in &tags {
        let entry = [(start + data.len()) as u32, content.len() as u32];
        // The three colours share the curve
        let names: &[&[u8; 4]] = if *tag == b"rTRC" {
            &[b"rTRC", b"gTRC", b"bTRC"]
        } else {
            &[tag]
        };
        for name in names {
            table.extend(*name);
            entry.iter().for_each(|v| table.extend(v.to_be_bytes()));
        }
        data.extend(content);
        data.resize(data.len().next_multiple_of(4), 0);
    }
    let mut out = ((start + data.len()) as u32).to_be_bytes().to_vec();
    out.extend([0, 0, 0, 0, 2, 0x10, 0, 0]);
    out.extend(b"mntrRGB XYZ ");
    for v in [2026u16, 1, 1, 0, 0, 0] {
        out.extend(v.to_be_bytes());
    }
    out.extend(b"acsp");
    out.resize(68, 0);
    [0.9642, 1.0, 0.8249]
        .iter()
        .for_each(|v| out.extend(number(*v)));
    out.resize(128, 0);
    out.extend(table);
    out.extend(data);
    out
}

fn xml(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Description of the document, in both forms the standard asks for.
pub(crate) fn describe(doc: &mut Document, extra: &str) -> Vec<u8> {
    let old = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| resolve_obj(doc, o)?.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let text = |key: &[u8]| match old.get(key).ok().and_then(|o| resolve_obj(doc, o)) {
        Some(Object::String(bytes, _)) => decode_pdf_string(bytes).trim().to_string(),
        _ => String::new(),
    };
    let now = pdf_date_now();
    let now_iso = now
        .as_str()
        .ok()
        .and_then(|d| iso_date(&String::from_utf8_lossy(d)))
        .unwrap_or_default();
    let created = text(b"CreationDate");
    let (created, created_iso) = match iso_date(&created) {
        Some(iso) => (Object::string_literal(created), iso),
        None => (now.clone(), now_iso.clone()),
    };
    let [title, author, subject, keywords, creator] = [
        b"Title".as_slice(),
        b"Author",
        b"Subject",
        b"Keywords",
        b"Creator",
    ]
    .map(text);
    let mut info = dictionary! {
        "Producer" => lopdf::text_string("Quinti"),
        "CreationDate" => created,
        "ModDate" => now,
    };
    let mut parts = String::new();
    let mut put = |key: &str, value: &str, before: &str, after: &str| {
        if !value.is_empty() {
            info.set(key, lopdf::text_string(value));
            parts.push_str(&format!("{before}{}{after}", xml(value)));
        }
    };
    let lang = r#"<rdf:Alt><rdf:li xml:lang="x-default">"#;
    put(
        "Title",
        &title,
        &format!("<dc:title>{lang}"),
        "</rdf:li></rdf:Alt></dc:title>",
    );
    put(
        "Author",
        &author,
        "<dc:creator><rdf:Seq><rdf:li>",
        "</rdf:li></rdf:Seq></dc:creator>",
    );
    put(
        "Subject",
        &subject,
        &format!("<dc:description>{lang}"),
        "</rdf:li></rdf:Alt></dc:description>",
    );
    put("Keywords", &keywords, "<pdf:Keywords>", "</pdf:Keywords>");
    put(
        "Creator",
        &creator,
        "<xmp:CreatorTool>",
        "</xmp:CreatorTool>",
    );
    let info = doc.add_object(info);
    doc.trailer.set("Info", info);
    format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
         <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" \
         xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\
         {parts}<pdf:Producer>Quinti</pdf:Producer><xmp:CreateDate>{created_iso}</xmp:CreateDate>\
         <xmp:ModifyDate>{now_iso}</xmp:ModifyDate>{extra}</rdf:Description></rdf:RDF></x:xmpmeta>\n\
         <?xpacket end=\"w\"?>"
    )
    .into_bytes()
}

/// Convert a PDF to PDF/A-2b, the format for keeping documents.
pub fn convert_to_pdfa(input: &Path, output: &Path) -> Result<ArchiveReport> {
    let bytes = std::fs::read(input)?;
    let mut doc = Document::load_mem(&bytes)?;
    if doc.is_encrypted() || doc.encryption_state.is_some() {
        return Err(PdfError::InvalidInput(
            "Document is password-protected; unlock it first".into(),
        ));
    }
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let mut report = ArchiveReport {
        pages: pages.len() as u32,
        ..Default::default()
    };
    let mut removed = BTreeSet::new();
    let mut layouts: HashMap<ObjectId, Vec<Glyph>> = HashMap::new();
    for page in &pages {
        layouts.insert(*page, page_layout(&doc, *page)?.glyphs);
    }
    for page in &pages {
        clean_annotations(&mut doc, *page, &mut removed)?;
        let dict = doc.get_object_mut(*page)?.as_dict_mut()?;
        dict.remove(b"AA");
        dict.remove(b"PresSteps");
    }
    report.embedded_fonts = complete_fonts(&mut doc);

    let mut drawn = None;
    for (at, page) in pages.iter().enumerate() {
        let glyphs = &layouts[page];
        if !cannot_stay(&doc, *page, glyphs) {
            continue;
        }
        let pdf = match &drawn {
            Some(pdf) => pdf,
            None => drawn.insert(
                Pdf::new(Arc::new(bytes.clone()))
                    .map_err(|e| PdfError::Render(format!("{e:?}")))?,
            ),
        };
        let number = at as u32 + 1;
        draw_page(&mut doc, *page, number, pdf, glyphs)?;
        report.drawn_pages.push(number);
    }

    let root = doc.trailer.get(b"Root")?.as_reference()?;
    let mut catalog = clean_catalog(&mut doc, &mut removed)?;
    clean_details(&mut doc, root)?;
    let description = describe(
        &mut doc,
        "<pdfaid:part>2</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance>",
    );
    let description = Stream::new(
        dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
        description,
    );
    catalog.set(
        "Metadata",
        doc.add_object(description.with_compression(false)),
    );
    let mut profile = Stream::new(dictionary! { "N" => 3 }, srgb_profile());
    profile.compress()?;
    let profile = doc.add_object(profile);
    let intent = dictionary! {
        "Type" => "OutputIntent",
        "S" => "GTS_PDFA1",
        "OutputConditionIdentifier" => Object::string_literal("sRGB"),
        "Info" => Object::string_literal("sRGB"),
        "DestOutputProfile" => profile,
    };
    catalog.set("OutputIntents", vec![Object::Dictionary(intent)]);
    catalog.remove(b"Version");
    doc.set_object(root, catalog);

    let id = Object::String(
        {
            use sha2::Digest;
            sha2::Sha256::digest(&bytes)[..16].to_vec()
        },
        StringFormat::Hexadecimal,
    );
    doc.trailer.set("ID", vec![id.clone(), id]);
    doc.version = "1.7".into();
    doc.prune_objects();
    crate::save_doc_atomic(&mut doc, output)?;
    report.removed = removed.into_iter().map(str::to_string).collect();
    Ok(report)
}
