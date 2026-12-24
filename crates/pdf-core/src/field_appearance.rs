//! Visual appearance of filled text and choice fields.

use crate::edit_in_place::{num_from_obj, resolve_obj};
use crate::page::winansi;
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
    dictionary,
};

const MULTILINE: i64 = 1 << 12;
const PASSWORD: i64 = 1 << 13;
const PADDING: f32 = 2.0;

/// Field attribute, own or inherited from the parent fields or the form.
fn inherited(doc: &Document, widget: ObjectId, key: &[u8]) -> Option<Object> {
    let mut current = Some(widget);
    for _ in 0..32 {
        let Some(Ok(dict)) = current.map(|id| doc.get_dictionary(id)) else {
            break;
        };
        if let Ok(value) = dict.get(key) {
            return resolve_obj(doc, value).cloned();
        }
        current = dict.get(b"Parent").and_then(Object::as_reference).ok();
    }
    let form = doc.catalog().ok()?.get(b"AcroForm").ok()?;
    let form = resolve_obj(doc, form)?.as_dict().ok()?;
    resolve_obj(doc, form.get(key).ok()?).cloned()
}

fn numbers(doc: &Document, object: Option<&Object>) -> Vec<f32> {
    object
        .and_then(|o| resolve_obj(doc, o))
        .and_then(|o| o.as_array().ok())
        .map(|a| {
            a.iter()
                .filter_map(|o| resolve_obj(doc, o).and_then(num_from_obj))
                .collect()
        })
        .unwrap_or_default()
}

/// Colour operator for 1 (gray), 3 (RGB) or 4 (CMYK) components.
fn color_op(components: &[f32], stroke: bool) -> Option<Operation> {
    let operator = match (components.len(), stroke) {
        (1, false) => "g",
        (1, true) => "G",
        (3, false) => "rg",
        (3, true) => "RG",
        (4, false) => "k",
        (4, true) => "K",
        _ => return None,
    };
    let operands = components.iter().map(|v| (*v).into()).collect();
    Some(Operation::new(operator, operands))
}

/// Helvetica width estimate, enough to wrap and align form values.
fn text_width(text: &str, size: f32) -> f32 {
    let em: f32 = text
        .chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '|' | ' ' | 't' | 'f' => 0.28,
            'm' | 'M' | 'W' | '@' | '%' => 0.86,
            'w' => 0.72,
            c if c.is_uppercase() => 0.69,
            _ => 0.556,
        })
        .sum();
    em * size
}

fn wrap(text: &str, size: f32, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && text_width(&candidate, size) > width {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = candidate;
            }
        }
        lines.push(line);
    }
    lines
}

/// Draw `value` as the normal appearance of a widget. Without a usable rectangle the old
/// appearance is just dropped, so that a stale value is never shown.
pub(crate) fn write(doc: &mut Document, widget: ObjectId, value: &str) {
    let appearance = build(doc, widget, value);
    let appearance_id = appearance.map(|stream| doc.add_object(stream));
    if let Ok(dict) = doc.get_object_mut(widget).and_then(Object::as_dict_mut) {
        match appearance_id {
            Some(id) => dict.set("AP", dictionary! { "N" => id }),
            None => {
                dict.remove(b"AP");
            }
        }
    }
}

fn build(doc: &Document, widget: ObjectId, value: &str) -> Option<Stream> {
    let dict = doc.get_dictionary(widget).ok()?;
    let rect = numbers(doc, dict.get(b"Rect").ok());
    let [x0, y0, x1, y1] = rect[..] else {
        return None;
    };
    let mk = dict
        .get(b"MK")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let rotation = mk
        .get(b"R")
        .ok()
        .and_then(num_from_obj)
        .map_or(0, |r| (r as i32).rem_euclid(360));
    let (rw, rh) = ((x1 - x0).abs(), (y1 - y0).abs());
    let (w, h) = if rotation % 180 == 90 {
        (rh, rw)
    } else {
        (rw, rh)
    };
    if w < 1.0 || h < 1.0 {
        return None;
    }

    let flags = inherited(doc, widget, b"Ff")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let multiline = flags & MULTILINE != 0;
    let value = if flags & PASSWORD != 0 {
        "*".repeat(value.chars().count())
    } else {
        value.to_string()
    };
    let align = inherited(doc, widget, b"Q")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);

    // Default appearance: "/Helv 12 Tf 0 g"; size 0 means automatic.
    let default = inherited(doc, widget, b"DA")
        .and_then(|o| o.as_str().map(<[u8]>::to_vec).ok())
        .and_then(|bytes| Content::decode(&bytes).ok())
        .map(|c| c.operations)
        .unwrap_or_default();
    let mut size = default
        .iter()
        .find(|op| op.operator == "Tf")
        .and_then(|op| op.operands.get(1))
        .and_then(num_from_obj)
        .unwrap_or(0.0);
    let inner = (w - 2.0 * PADDING).max(1.0);
    if size <= 0.0 {
        size = if multiline {
            10.0
        } else {
            (h * 0.7).clamp(4.0, 12.0)
        };
        if !multiline {
            size *= (inner / text_width(&value, size).max(1.0)).clamp(0.4, 1.0);
        }
    }

    let mut ops = Vec::new();
    let frame = |op: &str, inset: f32| {
        [
            Operation::new(
                "re",
                [inset, inset, w - 2.0 * inset, h - 2.0 * inset]
                    .map(Object::from)
                    .to_vec(),
            ),
            Operation::new(op, vec![]),
        ]
    };
    if let Some(color) = color_op(&numbers(doc, mk.get(b"BG").ok()), false) {
        ops.push(color);
        ops.extend(frame("f", 0.0));
    }
    if let Some(color) = color_op(&numbers(doc, mk.get(b"BC").ok()), true) {
        ops.push(color);
        ops.extend(frame("S", 0.5));
    }
    ops.push(Operation::new("BMC", vec!["Tx".into()]));
    ops.push(Operation::new("q", vec![]));
    ops.extend(frame("W", 1.0));
    ops.push(Operation::new("n", vec![]));
    ops.push(Operation::new("BT", vec![]));
    let color = default
        .iter()
        .find(|op| matches!(op.operator.as_str(), "g" | "rg" | "k"))
        .cloned()
        .unwrap_or_else(|| Operation::new("g", vec![0.into()]));
    ops.push(color);
    ops.push(Operation::new("Tf", vec!["Helv".into(), size.into()]));
    let (lines, mut y) = if multiline {
        (wrap(&value, size, inner), h - PADDING - size)
    } else {
        (
            vec![value.replace(['\r', '\n'], " ")],
            (h - size * 0.72) / 2.0,
        )
    };
    for line in lines {
        let slack = inner - text_width(&line, size);
        let x = PADDING
            + match align {
                1 => slack / 2.0,
                2 => slack,
                _ => 0.0,
            }
            .max(0.0);
        ops.push(Operation::new(
            "Tm",
            [1.0, 0.0, 0.0, 1.0, x, y].map(Object::from).to_vec(),
        ));
        ops.push(Operation::new("Tj", vec![winansi(line)]));
        y -= size * 1.15;
    }
    ops.push(Operation::new("ET", vec![]));
    ops.push(Operation::new("Q", vec![]));
    ops.push(Operation::new("EMC", vec![]));

    let matrix: [f32; 6] = match rotation {
        90 => [0.0, 1.0, -1.0, 0.0, h, 0.0],
        180 => [-1.0, 0.0, 0.0, -1.0, w, h],
        270 => [0.0, -1.0, 1.0, 0.0, 0.0, w],
        _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };
    let fonts: Dictionary = dictionary! {
        "Helv" => dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        },
    };
    let content = Content { operations: ops }.encode().ok()?;
    Some(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => [0.0, 0.0, w, h].map(Object::from).to_vec(),
            "Matrix" => matrix.map(Object::from).to_vec(),
            "Resources" => dictionary! { "Font" => fonts },
        },
        content,
    ))
}
