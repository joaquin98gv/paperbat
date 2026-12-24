//! Helpers shared by every operation that copies pages or draws on top of them.

use crate::Result;
use crate::edit_in_place::{page_rotation, page_visible_box, resolve_obj};
use lopdf::{
    Dictionary, Document, Object, ObjectId, StringFormat,
    content::{Content, Operation},
};

/// Attributes a page may inherit from its ancestors in the page tree.
const INHERITABLE: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

/// Copy of a page dictionary with its inherited attributes written into it, so that it can be
/// moved under a different parent.
pub(crate) fn standalone_page(doc: &Document, page_id: ObjectId) -> Result<Dictionary> {
    let mut page = doc.get_dictionary(page_id)?.clone();
    for key in INHERITABLE {
        let mut parent = page.get(b"Parent").and_then(Object::as_reference).ok();
        for _ in 0..64 {
            if page.has(key) {
                break;
            }
            let Some(Ok(node)) = parent.map(|id| doc.get_dictionary(id)) else {
                break;
            };
            if let Ok(value) = node.get(key) {
                page.set(key, value.clone());
            }
            parent = node.get(b"Parent").and_then(Object::as_reference).ok();
        }
    }
    Ok(page)
}

/// String operand for text shown with a `WinAnsiEncoding` font (accents included).
pub(crate) fn winansi(text: impl AsRef<str>) -> Object {
    Object::String(encode_winansi_bytes(text.as_ref()), StringFormat::Literal)
}

/// Letters of Windows Latin (`WinAnsiEncoding`) from 0x80 to 0x9F, where it is not Latin-1.
const WINANSI_HIGH: [(u8, char); 27] = [
    (0x80, '\u{20AC}'),
    (0x82, '\u{201A}'),
    (0x83, '\u{0192}'),
    (0x84, '\u{201E}'),
    (0x85, '\u{2026}'),
    (0x86, '\u{2020}'),
    (0x87, '\u{2021}'),
    (0x88, '\u{02C6}'),
    (0x89, '\u{2030}'),
    (0x8A, '\u{0160}'),
    (0x8B, '\u{2039}'),
    (0x8C, '\u{0152}'),
    (0x8E, '\u{017D}'),
    (0x91, '\u{2018}'),
    (0x92, '\u{2019}'),
    (0x93, '\u{201C}'),
    (0x94, '\u{201D}'),
    (0x95, '\u{2022}'),
    (0x96, '\u{2013}'),
    (0x97, '\u{2014}'),
    (0x98, '\u{02DC}'),
    (0x99, '\u{2122}'),
    (0x9A, '\u{0161}'),
    (0x9B, '\u{203A}'),
    (0x9C, '\u{0153}'),
    (0x9E, '\u{017E}'),
    (0x9F, '\u{0178}'),
];

/// Letter of a `WinAnsiEncoding` code.
pub(crate) fn winansi_char(code: u8) -> Option<char> {
    match code {
        0x20..=0x7E | 0xA0..=0xFF => Some(code as char),
        _ => WINANSI_HIGH.iter().find(|(c, _)| *c == code).map(|h| h.1),
    }
}

/// Text in the encoding of the standard fonts; what they do not have becomes a question mark.
pub(crate) fn encode_winansi_bytes(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| match c {
            '\u{0020}'..='\u{007E}' | '\u{00A0}'..='\u{00FF}' => c as u8,
            '\t' => b' ',
            _ => WINANSI_HIGH
                .iter()
                .find(|(_, high)| *high == c)
                .map_or(b'?', |h| h.0),
        })
        .collect()
}

/// Names that fonts give to the signs and accented letters of Windows Latin.
const GLYPH_NAMES: [(char, &str); 166] = [
    ('\u{0020}', "space"),
    ('\u{0021}', "exclam"),
    ('\u{0022}', "quotedbl"),
    ('\u{0023}', "numbersign"),
    ('\u{0024}', "dollar"),
    ('\u{0025}', "percent"),
    ('\u{0026}', "ampersand"),
    ('\u{0027}', "quotesingle"),
    ('\u{0028}', "parenleft"),
    ('\u{0029}', "parenright"),
    ('\u{002A}', "asterisk"),
    ('\u{002B}', "plus"),
    ('\u{002C}', "comma"),
    ('\u{002D}', "hyphen"),
    ('\u{002E}', "period"),
    ('\u{002F}', "slash"),
    ('\u{0030}', "zero"),
    ('\u{0031}', "one"),
    ('\u{0032}', "two"),
    ('\u{0033}', "three"),
    ('\u{0034}', "four"),
    ('\u{0035}', "five"),
    ('\u{0036}', "six"),
    ('\u{0037}', "seven"),
    ('\u{0038}', "eight"),
    ('\u{0039}', "nine"),
    ('\u{003A}', "colon"),
    ('\u{003B}', "semicolon"),
    ('\u{003C}', "less"),
    ('\u{003D}', "equal"),
    ('\u{003E}', "greater"),
    ('\u{003F}', "question"),
    ('\u{0040}', "at"),
    ('\u{005B}', "bracketleft"),
    ('\u{005C}', "backslash"),
    ('\u{005D}', "bracketright"),
    ('\u{005E}', "asciicircum"),
    ('\u{005F}', "underscore"),
    ('\u{0060}', "grave"),
    ('\u{007B}', "braceleft"),
    ('\u{007C}', "bar"),
    ('\u{007D}', "braceright"),
    ('\u{007E}', "asciitilde"),
    ('\u{20AC}', "Euro"),
    ('\u{201A}', "quotesinglbase"),
    ('\u{0192}', "florin"),
    ('\u{201E}', "quotedblbase"),
    ('\u{2026}', "ellipsis"),
    ('\u{2020}', "dagger"),
    ('\u{2021}', "daggerdbl"),
    ('\u{02C6}', "circumflex"),
    ('\u{2030}', "perthousand"),
    ('\u{0160}', "Scaron"),
    ('\u{2039}', "guilsinglleft"),
    ('\u{0152}', "OE"),
    ('\u{017D}', "Zcaron"),
    ('\u{2018}', "quoteleft"),
    ('\u{2019}', "quoteright"),
    ('\u{201C}', "quotedblleft"),
    ('\u{201D}', "quotedblright"),
    ('\u{2022}', "bullet"),
    ('\u{2013}', "endash"),
    ('\u{2014}', "emdash"),
    ('\u{02DC}', "tilde"),
    ('\u{2122}', "trademark"),
    ('\u{0161}', "scaron"),
    ('\u{203A}', "guilsinglright"),
    ('\u{0153}', "oe"),
    ('\u{017E}', "zcaron"),
    ('\u{0178}', "Ydieresis"),
    ('\u{00A0}', "nbspace"),
    ('\u{00A1}', "exclamdown"),
    ('\u{00A2}', "cent"),
    ('\u{00A3}', "sterling"),
    ('\u{00A4}', "currency"),
    ('\u{00A5}', "yen"),
    ('\u{00A6}', "brokenbar"),
    ('\u{00A7}', "section"),
    ('\u{00A8}', "dieresis"),
    ('\u{00A9}', "copyright"),
    ('\u{00AA}', "ordfeminine"),
    ('\u{00AB}', "guillemotleft"),
    ('\u{00AC}', "logicalnot"),
    ('\u{00AD}', "sfthyphen"),
    ('\u{00AE}', "registered"),
    ('\u{00AF}', "macron"),
    ('\u{00B0}', "degree"),
    ('\u{00B1}', "plusminus"),
    ('\u{00B2}', "twosuperior"),
    ('\u{00B3}', "threesuperior"),
    ('\u{00B4}', "acute"),
    ('\u{00B5}', "mu"),
    ('\u{00B6}', "paragraph"),
    ('\u{00B7}', "periodcentered"),
    ('\u{00B8}', "cedilla"),
    ('\u{00B9}', "onesuperior"),
    ('\u{00BA}', "ordmasculine"),
    ('\u{00BB}', "guillemotright"),
    ('\u{00BC}', "onequarter"),
    ('\u{00BD}', "onehalf"),
    ('\u{00BE}', "threequarters"),
    ('\u{00BF}', "questiondown"),
    ('\u{00C0}', "Agrave"),
    ('\u{00C1}', "Aacute"),
    ('\u{00C2}', "Acircumflex"),
    ('\u{00C3}', "Atilde"),
    ('\u{00C4}', "Adieresis"),
    ('\u{00C5}', "Aring"),
    ('\u{00C6}', "AE"),
    ('\u{00C7}', "Ccedilla"),
    ('\u{00C8}', "Egrave"),
    ('\u{00C9}', "Eacute"),
    ('\u{00CA}', "Ecircumflex"),
    ('\u{00CB}', "Edieresis"),
    ('\u{00CC}', "Igrave"),
    ('\u{00CD}', "Iacute"),
    ('\u{00CE}', "Icircumflex"),
    ('\u{00CF}', "Idieresis"),
    ('\u{00D0}', "Eth"),
    ('\u{00D1}', "Ntilde"),
    ('\u{00D2}', "Ograve"),
    ('\u{00D3}', "Oacute"),
    ('\u{00D4}', "Ocircumflex"),
    ('\u{00D5}', "Otilde"),
    ('\u{00D6}', "Odieresis"),
    ('\u{00D7}', "multiply"),
    ('\u{00D8}', "Oslash"),
    ('\u{00D9}', "Ugrave"),
    ('\u{00DA}', "Uacute"),
    ('\u{00DB}', "Ucircumflex"),
    ('\u{00DC}', "Udieresis"),
    ('\u{00DD}', "Yacute"),
    ('\u{00DE}', "Thorn"),
    ('\u{00DF}', "germandbls"),
    ('\u{00E0}', "agrave"),
    ('\u{00E1}', "aacute"),
    ('\u{00E2}', "acircumflex"),
    ('\u{00E3}', "atilde"),
    ('\u{00E4}', "adieresis"),
    ('\u{00E5}', "aring"),
    ('\u{00E6}', "ae"),
    ('\u{00E7}', "ccedilla"),
    ('\u{00E8}', "egrave"),
    ('\u{00E9}', "eacute"),
    ('\u{00EA}', "ecircumflex"),
    ('\u{00EB}', "edieresis"),
    ('\u{00EC}', "igrave"),
    ('\u{00ED}', "iacute"),
    ('\u{00EE}', "icircumflex"),
    ('\u{00EF}', "idieresis"),
    ('\u{00F0}', "eth"),
    ('\u{00F1}', "ntilde"),
    ('\u{00F2}', "ograve"),
    ('\u{00F3}', "oacute"),
    ('\u{00F4}', "ocircumflex"),
    ('\u{00F5}', "otilde"),
    ('\u{00F6}', "odieresis"),
    ('\u{00F7}', "divide"),
    ('\u{00F8}', "oslash"),
    ('\u{00F9}', "ugrave"),
    ('\u{00FA}', "uacute"),
    ('\u{00FB}', "ucircumflex"),
    ('\u{00FC}', "udieresis"),
    ('\u{00FD}', "yacute"),
    ('\u{00FE}', "thorn"),
    ('\u{00FF}', "ydieresis"),
];

pub(crate) fn glyph_char(name: &str) -> Option<char> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphabetic()
    {
        return Some(c);
    }
    GLYPH_NAMES.iter().find(|(_, n)| *n == name).map(|g| g.0)
}

pub(crate) fn char_glyph(c: char) -> Option<String> {
    if c.is_ascii_alphabetic() {
        return Some(c.to_string());
    }
    let found = GLYPH_NAMES.iter().find(|(own, _)| *own == c);
    found.map(|g| g.1.to_string())
}

/// Size of the page as displayed: cropped and rotated.
pub(crate) fn displayed_size(doc: &Document, page_id: ObjectId) -> (f32, f32) {
    let b = page_visible_box(doc, page_id);
    let (w, h) = ((b[2] - b[0]).max(1.0), (b[3] - b[1]).max(1.0));
    match page_rotation(doc, page_id) {
        90 | 270 => (h, w),
        _ => (w, h),
    }
}

/// Matrix from displayed page space (origin at the visible bottom-left corner, y up) to PDF user
/// space.
pub(crate) fn displayed_to_user(doc: &Document, page_id: ObjectId) -> [f32; 6] {
    let b = page_visible_box(doc, page_id);
    match page_rotation(doc, page_id) {
        90 => [0.0, 1.0, -1.0, 0.0, b[2], b[1]],
        180 => [-1.0, 0.0, 0.0, -1.0, b[2], b[3]],
        270 => [0.0, -1.0, 1.0, 0.0, b[0], b[3]],
        _ => [1.0, 0.0, 0.0, 1.0, b[0], b[1]],
    }
}

/// Page content ready to be drawn on: the original is isolated, a `q` is open and coordinates
/// are in displayed page space. The caller appends its operations and one closing `Q`.
pub(crate) fn begin_overlay(doc: &Document, page_id: ObjectId) -> Result<Content<Vec<Operation>>> {
    let original = doc.get_and_decode_page_content(page_id)?.operations;
    Ok(overlay_on(doc, page_id, original))
}

/// Same as [`begin_overlay`] over already modified page operations.
pub(crate) fn overlay_on(
    doc: &Document,
    page_id: ObjectId,
    original: Vec<Operation>,
) -> Content<Vec<Operation>> {
    let mut operations = Vec::with_capacity(original.len() + 8);
    operations.push(Operation::new("q", vec![]));
    let mut depth = 0usize;
    for op in original {
        match op.operator.as_str() {
            "q" => depth += 1,
            // Unbalanced `Q`: it would close the isolating `q`.
            "Q" if depth == 0 => continue,
            "Q" => depth -= 1,
            _ => {}
        }
        operations.push(op);
    }
    operations.extend((0..=depth).map(|_| Operation::new("Q", vec![])));
    operations.push(Operation::new("q", vec![]));
    let matrix = displayed_to_user(doc, page_id);
    operations.push(Operation::new(
        "cm",
        matrix.iter().map(|v| (*v).into()).collect(),
    ));
    Content { operations }
}

/// Matrix from PDF user space to displayed page space.
pub(crate) fn user_to_displayed(doc: &Document, page_id: ObjectId) -> [f32; 6] {
    // `displayed_to_user` is always a rotation plus a translation, so its transpose inverts it.
    let [a, b, c, d, e, f] = displayed_to_user(doc, page_id);
    [a, c, b, d, -(a * e + b * f), -(c * e + d * f)]
}

/// Names of the appearance states of a widget other than `Off`.
pub(crate) fn on_states(doc: &Document, widget: &Dictionary) -> Vec<Vec<u8>> {
    let dict = |d: &Dictionary, key: &[u8]| {
        d.get(key)
            .ok()
            .and_then(|o| resolve_obj(doc, o))
            .and_then(|o| o.as_dict().ok())
            .cloned()
    };
    dict(widget, b"AP")
        .and_then(|ap| dict(&ap, b"N"))
        .map(|normal| {
            normal
                .iter()
                .map(|(name, _)| name.clone())
                .filter(|name| name != b"Off")
                .collect()
        })
        .unwrap_or_default()
}
