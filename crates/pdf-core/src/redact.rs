//! Permanent redaction.
//!
//! Drawing a black box is the easy part; what matters is that nothing underneath survives in the
//! saved file. This module rewrites the page content stream (and any Form XObject it draws),
//! drops whatever intersects the region, and removes the orphaned objects. When something cannot
//! be analysed it is removed or an error is returned: a box is never drawn over intact content.
//!
//! Known limits: a vector path is only removed when it lies fully inside the region, and content
//! painted through a tiling pattern is covered but not rewritten. Text is removed letter by
//! letter when the font declares its widths; otherwise the whole drawing operator goes.

use crate::document::walk;
use crate::edit_in_place::{
    Code, FontMetrics, decode_bytes_with_enc, fold_char, mat_mul, mat_point,
    measure_and_decode_text_op, norm_rect_to_pdf, num_from_obj, page_resources, page_rotation,
    page_visible_box, resolve_obj,
};
use crate::forms_bookmarks::decode_pdf_string;
use crate::layout::is_apart;
use crate::page::{displayed_to_user, user_to_displayed};
use crate::{NormalizedRect, PdfError, Result};
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
    dictionary,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
/// Images are drawn on the unit square
const UNIT: Rect = [0.0, 0.0, 1.0, 1.0];
const MAX_FORM_DEPTH: usize = 16;
/// Dictionary keys that carry a textual copy of the content they describe.
const TEXT_COPY_KEYS: [&[u8]; 3] = [b"ActualText", b"Alt", b"E"];

/// Axis-aligned rectangle `[x0, y0, x1, y1]` in PDF user space.
pub(crate) type Rect = [f32; 4];

pub(crate) fn overlaps(a: Rect, b: Rect) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner[0] >= outer[0] && inner[1] >= outer[1] && inner[2] <= outer[2] && inner[3] <= outer[3]
}

/// Bounding box of `rect` after transforming its four corners (correct for rotation and skew).
pub(crate) fn transformed_bbox(m: [f32; 6], rect: Rect) -> Rect {
    let mut out = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (x, y) in [
        (rect[0], rect[1]),
        (rect[2], rect[1]),
        (rect[2], rect[3]),
        (rect[0], rect[3]),
    ] {
        grow(&mut out, mat_point(m, x, y));
    }
    out
}

fn grow(bbox: &mut Rect, (x, y): (f32, f32)) {
    bbox[0] = bbox[0].min(x);
    bbox[1] = bbox[1].min(y);
    bbox[2] = bbox[2].max(x);
    bbox[3] = bbox[3].max(y);
}

fn numbers(doc: &Document, operands: &[Object]) -> Vec<f32> {
    operands
        .iter()
        .filter_map(|o| resolve_obj(doc, o).and_then(num_from_obj))
        .collect()
}

fn rect_entry(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<Rect> {
    let arr = resolve_obj(doc, dict.get(key).ok()?)?.as_array().ok()?;
    let n = numbers(doc, arr);
    (arr.len() == 4 && n.len() == 4).then(|| {
        [
            n[0].min(n[2]),
            n[1].min(n[3]),
            n[0].max(n[2]),
            n[1].max(n[3]),
        ]
    })
}

fn matrix_entry(doc: &Document, dict: &Dictionary) -> [f32; 6] {
    dict.get(b"Matrix")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(|o| o.as_array().ok())
        .map(|a| numbers(doc, a))
        .and_then(|n| <[f32; 6]>::try_from(n).ok())
        .unwrap_or(IDENTITY)
}

pub(crate) fn sub_dict(doc: &Document, dict: &Dictionary, key: &[u8]) -> Dictionary {
    dict.get(key)
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default()
}

/// Decoded stream bytes. Unlike `Document::get_page_content`, an undecodable stream is an error
/// instead of being silently passed through as raw bytes.
fn decoded_stream(stream: &Stream) -> Result<Vec<u8>> {
    if stream.dict.has(b"Filter") {
        Ok(stream.decompressed_content()?)
    } else {
        Ok(stream.content.clone())
    }
}

fn page_operations(doc: &Document, page_id: ObjectId) -> Result<Vec<Operation>> {
    let mut bytes = Vec::new();
    for id in doc.get_page_contents(page_id) {
        if let Ok(stream) = doc.get_object(id).and_then(Object::as_stream) {
            bytes.extend(decoded_stream(stream)?);
            bytes.push(b'\n');
        }
    }
    Ok(Content::decode(&bytes)?.operations)
}

fn is_form(dict: &Dictionary) -> bool {
    matches!(dict.get(b"Subtype").and_then(Object::as_name), Ok(b"Form"))
}

/// A character as drawn on the page.
#[derive(Debug, Clone)]
pub(crate) struct Glyph {
    pub(crate) text: String,
    pub(crate) bbox: Rect,
    /// Start of the baseline
    pub(crate) origin: (f32, f32),
    pub(crate) size: f32,
    /// Direction of the text, in degrees
    pub(crate) angle: f32,
    pub(crate) bold: bool,
    /// Text layer of a scanned page: its position over the image is approximate
    pub(crate) invisible: bool,
}

/// Text, straight lines and images of a page.
#[derive(Debug, Default)]
pub(crate) struct Layout {
    pub(crate) glyphs: Vec<Glyph>,
    /// Horizontal and vertical segments (table borders among them)
    pub(crate) rules: Vec<Rect>,
    pub(crate) images: Vec<DrawnImage>,
}

/// An image as drawn on the page.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DrawnImage {
    pub(crate) bbox: Rect,
    /// Pixels per point, if the image says its size
    pub(crate) density: Option<f32>,
}

impl DrawnImage {
    fn new(ctm: [f32; 6], pixels: Option<i64>) -> Self {
        let width = (ctm[0] * ctm[0] + ctm[1] * ctm[1]).sqrt();
        Self {
            bbox: transformed_bbox(ctm, UNIT),
            density: pixels.filter(|_| width > 0.0).map(|px| px as f32 / width),
        }
    }
}

/// What to remove from a page, in PDF user space.
#[derive(Debug, Default)]
struct Areas {
    /// Letters touched by these go
    text: Vec<Rect>,
    /// Images, paths and annotations under these go
    content: Vec<Rect>,
    /// Black boxes to paint
    boxes: Vec<Rect>,
}

/// Whether a meaningful part of the letter is inside `area`. Touching edges do not count:
/// neighbouring letters share theirs.
fn covers(area: Rect, glyph: Rect) -> bool {
    let enough = |axis: usize| {
        let length = glyph[axis + 2] - glyph[axis];
        let common = area[axis + 2].min(glyph[axis + 2]) - area[axis].max(glyph[axis]);
        common > length * 0.1 || (length < 0.01 && common >= 0.0)
    };
    enough(0) && enough(1)
}

#[derive(Clone)]
struct State {
    ctm: [f32; 6],
    tc: f32,
    tw: f32,
    tz: f32,
    ts: f32,
    leading: f32,
    font: Vec<u8>,
    size: f32,
    invisible: bool,
}

impl State {
    fn new() -> Self {
        Self {
            ctm: IDENTITY,
            tc: 0.0,
            tw: 0.0,
            tz: 1.0,
            ts: 0.0,
            leading: 0.0,
            font: Vec::new(),
            size: 12.0,
            invisible: false,
        }
    }
}

struct Scrubber<'a> {
    doc: &'a Document,
    areas: &'a Areas,
    /// Collect the layout instead of removing anything
    layout: Option<Layout>,
    next_id: u32,
    new_objects: Vec<(ObjectId, Object)>,
    /// XObjects at least one of whose drawings was dropped or rewritten.
    replaced: HashSet<ObjectId>,
}

impl<'a> Scrubber<'a> {
    fn new(doc: &'a Document, areas: &'a Areas, layout: Option<Layout>) -> Self {
        Self {
            doc,
            areas,
            layout,
            next_id: doc.max_id + 1,
            new_objects: Vec::new(),
            replaced: HashSet::new(),
        }
    }

    fn touches(&self, bbox: Rect) -> bool {
        self.areas.content.iter().any(|area| overlaps(bbox, *area))
    }

    /// Filter a content stream. Returns the operations to keep and whether anything was removed.
    fn scrub(
        &mut self,
        ops: Vec<Operation>,
        resources: &mut Dictionary,
        initial: State,
        depth: usize,
    ) -> Result<(Vec<Operation>, bool)> {
        let doc = self.doc;
        let mut fonts: BTreeMap<Vec<u8>, FontMetrics> = BTreeMap::new();
        let mut encodings = BTreeMap::new();
        let font_dict = sub_dict(doc, resources, b"Font");
        for (name, value) in font_dict.iter() {
            if let Some(Ok(dict)) = resolve_obj(doc, value).map(Object::as_dict) {
                let key = String::from_utf8_lossy(name);
                fonts.insert(name.clone(), FontMetrics::from_dict(doc, dict, &key));
                if let Ok(enc) = dict.get_font_encoding(doc) {
                    encodings.insert(name.clone(), enc);
                }
            }
        }
        let default_font = FontMetrics::default();
        let graphics_states = sub_dict(doc, resources, b"ExtGState");
        let mut xobjects = sub_dict(doc, resources, b"XObject");
        let mut dropped_names: HashSet<Vec<u8>> = HashSet::new();

        let mut out: Vec<Operation> = Vec::with_capacity(ops.len() + 8);
        let mut changed = false;
        let mut st = initial;
        let mut stack: Vec<State> = Vec::new();
        let mut tm = IDENTITY;
        let mut tlm = IDENTITY;
        let mut in_text = false;
        // Current path: index of its first operator in `out`, bounding box, used as a clip.
        let mut path: Option<(usize, Rect)> = None;
        let mut clip = false;
        let mut segments: Vec<Rect> = Vec::new();
        let mut pen = (0.0_f32, 0.0_f32);

        for mut op in ops {
            let n = numbers(doc, &op.operands);
            match op.operator.as_str() {
                "q" => stack.push(st.clone()),
                "Q" => match stack.pop() {
                    Some(prev) => st = prev,
                    // Unbalanced: would pop the state saved around the original content.
                    None => continue,
                },
                "cm" => {
                    if let Ok(m) = <[f32; 6]>::try_from(n) {
                        st.ctm = mat_mul(st.ctm, m);
                    }
                }
                "BT" => {
                    in_text = true;
                    tm = IDENTITY;
                    tlm = IDENTITY;
                }
                "ET" => in_text = false,
                "Tf" => {
                    if let Some(Ok(name)) = op.operands.first().map(Object::as_name) {
                        st.font = name.to_vec();
                    }
                    if let Some(size) = n.last() {
                        st.size = *size;
                    }
                }
                // An ExtGState may select the font by reference, bypassing /Font names.
                "gs" => {
                    let state = op.operands.first().and_then(|o| o.as_name().ok());
                    if let Some(name) = state
                        && let Some(Ok(font)) = sub_dict(doc, &graphics_states, name)
                            .get(b"Font")
                            .ok()
                            .and_then(|o| resolve_obj(doc, o))
                            .map(Object::as_array)
                        && let [font, size] = font.as_slice()
                        && let Some(Ok(dict)) = resolve_obj(doc, font).map(Object::as_dict)
                    {
                        st.font = [b"\0gs ", name].concat();
                        st.size = num_from_obj(size).unwrap_or(st.size);
                        fonts.insert(st.font.clone(), FontMetrics::from_dict(doc, dict, "gs"));
                    }
                }
                "Tc" => st.tc = n.first().copied().unwrap_or(st.tc),
                "Tw" => st.tw = n.first().copied().unwrap_or(st.tw),
                "Tz" => st.tz = n.first().map_or(st.tz, |v| v / 100.0),
                "Tr" => st.invisible = n.first() == Some(&3.0),
                "Ts" => st.ts = n.first().copied().unwrap_or(st.ts),
                "TL" => st.leading = n.first().copied().unwrap_or(st.leading),
                "Tm" => {
                    if let Ok(m) = <[f32; 6]>::try_from(n) {
                        tm = m;
                        tlm = m;
                    }
                }
                "Td" | "TD" if n.len() == 2 => {
                    if op.operator == "TD" {
                        st.leading = -n[1];
                    }
                    tlm = mat_mul(tlm, [1.0, 0.0, 0.0, 1.0, n[0], n[1]]);
                    tm = tlm;
                }
                "T*" => {
                    tlm = mat_mul(tlm, [1.0, 0.0, 0.0, 1.0, 0.0, -st.leading]);
                    tm = tlm;
                }
                "Tj" | "TJ" | "'" | "\"" => {
                    if op.operator == "\"" && n.len() >= 2 {
                        st.tw = n[0];
                        st.tc = n[1];
                    }
                    if op.operator == "'" || op.operator == "\"" {
                        tlm = mat_mul(tlm, [1.0, 0.0, 0.0, 1.0, 0.0, -st.leading]);
                        tm = tlm;
                    }
                    let metrics = fonts.get(&st.font).unwrap_or(&default_font);
                    let run = TextRun::new(&op, encodings.get(&st.font), metrics, &st);
                    let matrix = mat_mul(st.ctm, tm);
                    if let Some(layout) = &mut self.layout {
                        let encoding = encodings.get(&st.font);
                        layout
                            .glyphs
                            .extend(run.glyphs(encoding, metrics, &st, matrix));
                    }
                    let areas = &self.areas.text;
                    let advance;
                    if run.exact {
                        advance = run.advance;
                        let hit = |x0: f32, x1: f32| {
                            let bbox = transformed_bbox(matrix, glyph_box(metrics, &st, x0, x1));
                            areas.iter().any(|area| covers(*area, bbox))
                        };
                        if let Some(items) = run.without(&st, hit) {
                            changed = true;
                            push_text_prefix(&mut out, &op, &st);
                            out.push(Operation::new("TJ", vec![Object::Array(items)]));
                            tm = mat_mul(tm, [1.0, 0.0, 0.0, 1.0, advance, 0.0]);
                            continue;
                        }
                    } else {
                        let encoding = encodings.get(&st.font);
                        let (bbox, estimated) = text_extent(&op, encoding, metrics, &st);
                        advance = estimated;
                        let bbox = transformed_bbox(matrix, bbox);
                        if areas.iter().any(|area| overlaps(bbox, *area)) {
                            changed = true;
                            push_blank_text(&mut out, &op, advance, &st);
                            tm = mat_mul(tm, [1.0, 0.0, 0.0, 1.0, advance, 0.0]);
                            continue;
                        }
                    }
                    tm = mat_mul(tm, [1.0, 0.0, 0.0, 1.0, advance, 0.0]);
                }
                "BI" => {
                    let bbox = transformed_bbox(st.ctm, UNIT);
                    if let Some(layout) = &mut self.layout {
                        layout.images.push(DrawnImage::new(st.ctm, None));
                    }
                    if self.touches(bbox) {
                        changed = true;
                        continue;
                    }
                }
                "Do" => {
                    let name = op
                        .operands
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .unwrap_or_default()
                        .to_vec();
                    if let Ok(id) = xobjects.get(&name).and_then(Object::as_reference)
                        && let Ok(stream) = doc.get_object(id).and_then(Object::as_stream)
                    {
                        if is_form(&stream.dict) {
                            match self.scrub_form(stream, resources, &st, depth) {
                                FormResult::Untouched => {}
                                FormResult::Drop => {
                                    changed = true;
                                    self.replaced.insert(id);
                                    dropped_names.insert(name);
                                    continue;
                                }
                                FormResult::Rewritten(new_id) => {
                                    changed = true;
                                    self.replaced.insert(id);
                                    dropped_names.insert(name);
                                    let new_name = format!("PBRedact{}", new_id.0).into_bytes();
                                    xobjects.set(new_name.clone(), Object::Reference(new_id));
                                    op.operands = vec![Object::Name(new_name)];
                                }
                            }
                        } else if let Some(layout) = &mut self.layout {
                            let pixels = stream.dict.get(b"Width").and_then(Object::as_i64).ok();
                            layout.images.push(DrawnImage::new(st.ctm, pixels));
                        } else if self.touches(transformed_bbox(st.ctm, UNIT)) {
                            changed = true;
                            self.replaced.insert(id);
                            dropped_names.insert(name);
                            let covered = self.areas.content.iter();
                            let Some(image) = mask_image(doc, stream, st.ctm, covered) else {
                                continue;
                            };
                            let new_id = (self.next_id, 0);
                            self.next_id += 1;
                            self.new_objects.push((new_id, Object::Stream(image)));
                            let new_name = format!("PBRedact{}", new_id.0).into_bytes();
                            xobjects.set(new_name.clone(), Object::Reference(new_id));
                            op.operands = vec![Object::Name(new_name)];
                        }
                    }
                }
                "BDC" | "DP" => {
                    if let Some(Object::Dictionary(props)) = op.operands.get_mut(1) {
                        for key in TEXT_COPY_KEYS {
                            changed |= props.remove(key).is_some();
                        }
                    }
                }
                "m" | "l" | "c" | "v" | "y" | "re" => {
                    if self.layout.is_some() {
                        let points: Vec<(f32, f32)> = match (op.operator.as_str(), n.as_slice()) {
                            ("re", [x, y, w, h]) => {
                                vec![(*x, *y), (x + w, *y), (x + w, y + h), (*x, y + h), (*x, *y)]
                            }
                            ("l", [x, y]) => vec![pen, (*x, *y)],
                            _ => vec![],
                        };
                        for pair in points.windows(2) {
                            let (a, b) = (
                                mat_point(st.ctm, pair[0].0, pair[0].1),
                                mat_point(st.ctm, pair[1].0, pair[1].1),
                            );
                            if (a.0 - b.0).abs() < 0.5 || (a.1 - b.1).abs() < 0.5 {
                                segments.push([
                                    a.0.min(b.0),
                                    a.1.min(b.1),
                                    a.0.max(b.0),
                                    a.1.max(b.1),
                                ]);
                            }
                        }
                        if let [.., x, y] = n.as_slice() {
                            pen = (*x, *y);
                        }
                    }
                    let (_, bbox) =
                        path.get_or_insert((out.len(), [f32::MAX, f32::MAX, f32::MIN, f32::MIN]));
                    if op.operator == "re" && n.len() == 4 {
                        for (x, y) in [
                            (n[0], n[1]),
                            (n[0] + n[2], n[1]),
                            (n[0], n[1] + n[3]),
                            (n[0] + n[2], n[1] + n[3]),
                        ] {
                            grow(bbox, mat_point(st.ctm, x, y));
                        }
                    } else {
                        for p in n.as_chunks::<2>().0 {
                            grow(bbox, mat_point(st.ctm, p[0], p[1]));
                        }
                    }
                }
                "W" | "W*" => clip = true,
                "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "n" => {
                    let current = path.take();
                    let clips = std::mem::take(&mut clip);
                    let drawn = std::mem::take(&mut segments);
                    if let Some(layout) = &mut self.layout
                        && op.operator != "n"
                    {
                        layout.rules.extend(drawn);
                    }
                    if let Some((start, bbox)) = current
                        && !clips
                        && op.operator != "n"
                        && self.areas.content.iter().any(|area| contains(*area, bbox))
                    {
                        changed = true;
                        out.truncate(start);
                        continue;
                    }
                }
                _ => {}
            }
            out.push(op);
        }

        if in_text {
            out.push(Operation::new("ET", vec![]));
        }
        out.extend(stack.iter().map(|_| Operation::new("Q", vec![])));

        if !dropped_names.is_empty() {
            for op in out.iter().filter(|op| op.operator == "Do") {
                if let Some(Ok(name)) = op.operands.first().map(Object::as_name) {
                    dropped_names.remove(name);
                }
            }
            for name in &dropped_names {
                xobjects.remove(name);
            }
            resources.set("XObject", Object::Dictionary(xobjects));
        }
        Ok((out, changed))
    }

    fn scrub_form(
        &mut self,
        stream: &Stream,
        parent_resources: &Dictionary,
        st: &State,
        depth: usize,
    ) -> FormResult {
        let mut inner = st.clone();
        inner.ctm = mat_mul(st.ctm, matrix_entry(self.doc, &stream.dict));
        if self.layout.is_none()
            && let Some(bbox) = rect_entry(self.doc, &stream.dict, b"BBox")
            && !self.touches(transformed_bbox(inner.ctm, bbox))
        {
            return FormResult::Untouched;
        }
        // Too deep (or self-referencing), or not decodable: it cannot be proven clean.
        if depth >= MAX_FORM_DEPTH {
            return FormResult::Drop;
        }
        let Ok(ops) = decoded_stream(stream).and_then(|b| Ok(Content::decode(&b)?.operations))
        else {
            return FormResult::Drop;
        };
        let mut resources = if stream.dict.has(b"Resources") {
            sub_dict(self.doc, &stream.dict, b"Resources")
        } else {
            parent_resources.clone()
        };
        let Ok((ops, changed)) = self.scrub(ops, &mut resources, inner, depth + 1) else {
            return FormResult::Drop;
        };
        if !changed {
            return FormResult::Untouched;
        }
        let Ok(bytes) = (Content { operations: ops }).encode() else {
            return FormResult::Drop;
        };
        let mut dict = stream.dict.clone();
        for key in [
            b"Filter".as_slice(),
            b"DecodeParms",
            b"Length",
            b"PieceInfo",
            b"Metadata",
        ] {
            dict.remove(key);
        }
        dict.set("Resources", Object::Dictionary(resources));
        let mut rewritten = Stream::new(dict, bytes);
        let _ = rewritten.compress();
        let id = (self.next_id, 0);
        self.next_id += 1;
        self.new_objects.push((id, Object::Stream(rewritten)));
        FormResult::Rewritten(id)
    }
}

enum FormResult {
    Untouched,
    Drop,
    Rewritten(ObjectId),
}

/// Text-space box of a letter that goes from `x0` to `x1`.
fn glyph_box(metrics: &FontMetrics, st: &State, x0: f32, x1: f32) -> Rect {
    let below = st.ts - metrics.descent_em * st.size;
    let above = st.ts + metrics.ascent_em * st.size;
    [x0.min(x1), below.min(above), x0.max(x1), below.max(above)]
}

/// The letters of a text operator and where each one starts, in text space.
struct TextRun {
    /// Adjustments (`Err`) and letters (`Ok`), with their start and advance
    parts: Vec<(std::result::Result<Code, f32>, f32, f32)>,
    advance: f32,
    exact: bool,
}

impl TextRun {
    fn new(
        op: &Operation,
        encoding: Option<&lopdf::Encoding<'_>>,
        metrics: &FontMetrics,
        st: &State,
    ) -> Self {
        let operand = if op.operator == "\"" { 2 } else { 0 };
        let items = match op.operands.get(operand) {
            Some(Object::Array(items)) => items.as_slice(),
            Some(other) => std::slice::from_ref(other),
            None => &[],
        };
        let mut run = Self {
            parts: Vec::new(),
            advance: 0.0,
            exact: (st.size * st.tz).abs() > 1e-6,
        };
        for item in items {
            if let Object::String(bytes, _) = item {
                let (codes, exact) = metrics.codes(bytes, encoding);
                run.exact &= exact;
                for code in codes {
                    let spacing = st.tc + if code.is_space { st.tw } else { 0.0 };
                    let advance = (code.width / 1000.0 * st.size + spacing) * st.tz;
                    run.parts.push((Ok(code), run.advance, advance));
                    run.advance += advance;
                }
            } else if let Some(k) = num_from_obj(item) {
                let advance = -k / 1000.0 * st.size * st.tz;
                run.parts.push((Err(k), run.advance, advance));
                run.advance += advance;
            }
        }
        run
    }

    fn glyphs(
        &self,
        encoding: Option<&lopdf::Encoding<'_>>,
        metrics: &FontMetrics,
        st: &State,
        matrix: [f32; 6],
    ) -> Vec<Glyph> {
        let origin = mat_point(matrix, 0.0, 0.0);
        let (dx, dy) = mat_point(matrix, 1.0, 0.0);
        let (ux, uy) = mat_point(matrix, 0.0, st.size);
        self.parts
            .iter()
            .filter_map(|(part, x, _)| {
                let code = part.as_ref().ok()?;
                let width = code.width / 1000.0 * st.size * st.tz;
                Some(Glyph {
                    text: decode_bytes_with_enc(&code.bytes, encoding),
                    bbox: transformed_bbox(matrix, glyph_box(metrics, st, *x, x + width)),
                    origin: mat_point(matrix, *x, st.ts),
                    size: (ux - origin.0).hypot(uy - origin.1),
                    angle: (dy - origin.1).atan2(dx - origin.0).to_degrees(),
                    bold: metrics.is_bold(),
                    invisible: st.invisible,
                })
            })
            .collect()
    }

    /// `TJ` operands without the letters for which `hit` is true, leaving their gap so that the
    /// rest of the line does not move. `None` when nothing is hit.
    fn without(&self, st: &State, hit: impl Fn(f32, f32) -> bool) -> Option<Vec<Object>> {
        let unit = st.size * st.tz;
        let mut items: Vec<Object> = Vec::new();
        let mut kept: Vec<u8> = Vec::new();
        let mut gap = 0.0_f32;
        let mut removed = false;
        for (part, x, advance) in &self.parts {
            match part {
                Ok(code) if !hit(*x, x + code.width / 1000.0 * unit) => {
                    if gap != 0.0 {
                        items.push((-gap * 1000.0 / unit).into());
                        gap = 0.0;
                    }
                    kept.extend(&code.bytes);
                }
                other => {
                    removed |= other.is_ok();
                    if !kept.is_empty() {
                        let format = lopdf::StringFormat::Hexadecimal;
                        items.push(Object::String(std::mem::take(&mut kept), format));
                    }
                    gap += advance;
                }
            }
        }
        if !kept.is_empty() {
            items.push(Object::String(kept, lopdf::StringFormat::Hexadecimal));
        }
        if gap != 0.0 {
            items.push((-gap * 1000.0 / unit).into());
        }
        removed.then_some(items)
    }
}

/// Copy of an image with the covered pixels painted black. `None` when it is covered entirely or
/// cannot be decoded: then it has to be removed.
///
/// The renderer does the decoding, so every format that can be seen on screen can be masked.
fn mask_image<'r>(
    doc: &Document,
    stream: &Stream,
    ctm: [f32; 6],
    areas: impl Iterator<Item = &'r Rect>,
) -> Option<Stream> {
    const MAX_PIXELS: i64 = 120_000_000;
    let size = |key: &[u8]| resolve_obj(doc, stream.dict.get(key).ok()?)?.as_i64().ok();
    let (w, h) = (size(b"Width")?, size(b"Height")?);
    if w < 1 || h < 1 || w > 60_000 || h > 60_000 || w * h > MAX_PIXELS {
        return None;
    }
    let [a, b, c, d, e, f] = ctm;
    let det = a * d - b * c;
    if !det.is_finite() || det.abs() < 1e-9 {
        return None;
    }
    let inverse = [
        d / det,
        -b / det,
        -c / det,
        a / det,
        (c * f - d * e) / det,
        (b * e - a * f) / det,
    ];

    // Covered pixels, from the top left corner, rounding outwards.
    let mut holes = Vec::new();
    for area in areas {
        let [x0, y0, x1, y1] = transformed_bbox(inverse, *area);
        if x1 <= 0.0 || y1 <= 0.0 || x0 >= 1.0 || y0 >= 1.0 {
            continue;
        }
        let pixel = |v: f32, len: i64| (v * len as f32).clamp(0.0, len as f32);
        let hole = [
            pixel(x0, w).floor() as u32,
            pixel(1.0 - y1, h).floor() as u32,
            pixel(x1, w).ceil() as u32,
            pixel(1.0 - y0, h).ceil() as u32,
        ];
        if hole == [0, 0, w as u32, h as u32] {
            return None;
        }
        holes.push(hole);
    }

    let mut rgb = crate::render::decode_image(doc, stream, w as u32, h as u32).ok()?;
    for [x0, y0, x1, y1] in holes {
        for y in y0..y1 {
            for x in x0..x1 {
                rgb.put_pixel(x, y, image::Rgb([0, 0, 0]));
            }
        }
    }

    let filters = stream.filters().unwrap_or_default();
    let lossy = filters
        .iter()
        .any(|f| *f == b"DCTDecode" || *f == b"JPXDecode");
    let gray = rgb.pixels().all(|p| p[0] == p[1] && p[1] == p[2]);
    let (space, samples, color) = if gray {
        let samples: Vec<u8> = rgb.pixels().map(|p| p[0]).collect();
        ("DeviceGray", samples, image::ExtendedColorType::L8)
    } else {
        ("DeviceRGB", rgb.into_raw(), image::ExtendedColorType::Rgb8)
    };
    let mut dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h,
        "ColorSpace" => space, "BitsPerComponent" => 8,
    };
    if let Ok(layer) = stream.dict.get(b"OC") {
        dict.set("OC", layer.clone());
    }
    if lossy {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode(&samples, w as u32, h as u32, color)
            .ok()?;
        dict.set("Filter", "DCTDecode");
        return Some(Stream::new(dict, jpeg));
    }
    let mut masked = Stream::new(dict, samples);
    masked.compress().ok()?;
    Some(masked)
}

/// Conservative text-space bounding box of a text operator, plus its horizontal advance.
fn text_extent(
    op: &Operation,
    encoding: Option<&lopdf::Encoding<'_>>,
    metrics: &FontMetrics,
    st: &State,
) -> (Rect, f32) {
    let operand = if op.operator == "\"" { 2 } else { 0 };
    let single;
    let items = match op.operands.get(operand) {
        Some(Object::Array(items)) => items.as_slice(),
        Some(other) => {
            single = [other.clone()];
            &single
        }
        None => &[],
    };
    let (mut cursor, mut min_x, mut max_x) = (0.0_f32, 0.0_f32, 0.0_f32);
    let mut bytes = 0usize;
    for item in items {
        if let Object::String(s, _) = item {
            bytes += s.len();
            let part = Operation::new("Tj", vec![item.clone()]);
            cursor +=
                measure_and_decode_text_op(&part, encoding, metrics, st.size, st.tc, st.tw, st.tz)
                    .total_adv;
        } else if let Some(k) = num_from_obj(item) {
            cursor -= k / 1000.0 * st.size * st.tz;
        }
        min_x = min_x.min(cursor);
        max_x = max_x.max(cursor);
    }
    // Widths may be estimated and glyphs may overhang their advance box.
    let pad = st.size.abs() * 0.1;
    let (y0, y1) = if metrics.is_vertical {
        min_x -= st.size.abs();
        max_x = max_x.max(st.size.abs());
        (-(bytes as f32) * st.size.abs(), st.size.abs())
    } else {
        let below = -metrics.descent_em * st.size;
        let above = metrics.ascent_em * st.size;
        (below.min(above), below.max(above))
    };
    ([min_x - pad, st.ts + y0, max_x + pad, st.ts + y1], cursor)
}

/// Replace a text operator by an empty one that moves the text cursor by the same amount, so the
/// text that follows on the line stays where it was.
fn push_blank_text(out: &mut Vec<Operation>, op: &Operation, advance: f32, st: &State) {
    push_text_prefix(out, op, st);
    let unit = st.size * st.tz;
    if unit.abs() > 1e-6 {
        let shift = Object::from(-advance * 1000.0 / unit);
        out.push(Operation::new("TJ", vec![Object::Array(vec![shift])]));
    }
}

/// The spacing and line change that `'` and `"` do before showing their text.
fn push_text_prefix(out: &mut Vec<Operation>, op: &Operation, st: &State) {
    if op.operator == "\"" {
        out.push(Operation::new("Tw", vec![st.tw.into()]));
        out.push(Operation::new("Tc", vec![st.tc.into()]));
    }
    if op.operator == "'" || op.operator == "\"" {
        out.push(Operation::new("T*", vec![]));
    }
}

/// XObjects drawn by any page or Form, not counting Forms in `replaced` that nothing draws.
fn drawn_xobjects(doc: &Document, replaced: &HashSet<ObjectId>) -> Result<HashSet<ObjectId>> {
    let mut drawn = HashSet::new();
    let mut queue: Vec<(Vec<Operation>, Dictionary)> = Vec::new();
    for page_id in doc.page_iter() {
        queue.push((page_operations(doc, page_id)?, page_resources(doc, page_id)));
    }
    for (id, object) in &doc.objects {
        if let Object::Stream(s) = object
            && !replaced.contains(id)
            && (is_form(&s.dict) || s.dict.has(b"PatternType"))
        {
            let ops = Content::decode(&decoded_stream(s)?)?.operations;
            queue.push((ops, sub_dict(doc, &s.dict, b"Resources")));
        }
    }
    while let Some((ops, resources)) = queue.pop() {
        let xobjects = sub_dict(doc, &resources, b"XObject");
        for op in ops.iter().filter(|op| op.operator == "Do") {
            let Some(Ok(name)) = op.operands.first().map(Object::as_name) else {
                continue;
            };
            let Ok(id) = xobjects.get(name).and_then(Object::as_reference) else {
                continue;
            };
            if drawn.insert(id)
                && replaced.contains(&id)
                && let Ok(s) = doc.get_object(id).and_then(Object::as_stream)
                && is_form(&s.dict)
            {
                let inner = if s.dict.has(b"Resources") {
                    sub_dict(doc, &s.dict, b"Resources")
                } else {
                    resources.clone()
                };
                queue.push((Content::decode(&decoded_stream(s)?)?.operations, inner));
            }
        }
    }
    Ok(drawn)
}

/// Delete the given XObjects unless something in the document still draws them. Resource
/// dictionaries are often shared between pages, so pruning alone would keep them alive.
pub(crate) fn delete_undrawn_xobjects(
    doc: &mut Document,
    candidates: &HashSet<ObjectId>,
) -> Result<()> {
    if candidates.is_empty() {
        return Ok(());
    }
    doc.prune_objects();
    let drawn = drawn_xobjects(doc, candidates)?;
    for id in candidates.difference(&drawn) {
        doc.delete_object(*id);
    }
    Ok(())
}

/// Remove the annotations touching the region together with their pop-ups, replies and, for form
/// widgets, the field value (which is stored separately from what is drawn on the page).
fn remove_annotations(doc: &mut Document, page_id: ObjectId, areas: &[Rect]) -> Result<()> {
    let annots: Vec<Object> = doc
        .get_object(page_id)?
        .as_dict()?
        .get(b"Annots")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(|o| o.as_array().ok())
        .cloned()
        .unwrap_or_default();
    if annots.is_empty() {
        return Ok(());
    }

    let mut removed: HashSet<ObjectId> = HashSet::new();
    let mut keep = vec![true; annots.len()];
    loop {
        let before = keep.iter().filter(|k| **k).count();
        for (i, annot) in annots.iter().enumerate() {
            let Some(Ok(dict)) = resolve_obj(doc, annot).map(Object::as_dict) else {
                continue;
            };
            let linked = [b"Parent".as_slice(), b"IRT"].iter().any(|key| {
                dict.get(key)
                    .and_then(Object::as_reference)
                    .is_ok_and(|id| removed.contains(&id))
            });
            // An unreadable /Rect counts as a hit.
            let hit = rect_entry(doc, dict, b"Rect")
                .is_none_or(|r| areas.iter().any(|area| overlaps(r, *area)));
            if keep[i] && (hit || linked) {
                keep[i] = false;
                removed.extend(annot.as_reference().ok());
                removed.extend(dict.get(b"Popup").and_then(Object::as_reference).ok());
            }
        }
        if keep.iter().filter(|k| **k).count() == before {
            break;
        }
    }
    if keep.iter().all(|k| *k) {
        return Ok(());
    }

    let mut fields: HashSet<ObjectId> = HashSet::new();
    let mut had_widget = false;
    for (annot, _) in annots.iter().zip(&keep).filter(|(_, keep)| !**keep) {
        let mut current = resolve_obj(doc, annot).and_then(|o| o.as_dict().ok());
        if !current
            .is_some_and(|d| matches!(d.get(b"Subtype").and_then(Object::as_name), Ok(b"Widget")))
        {
            continue;
        }
        had_widget = true;
        while let Some(parent) = current
            .and_then(|d| d.get(b"Parent").ok())
            .and_then(|o| o.as_reference().ok())
        {
            if !fields.insert(parent) {
                break;
            }
            current = doc.get_dictionary(parent).ok();
        }
    }
    for id in fields {
        if let Ok(dict) = doc.get_object_mut(id).and_then(Object::as_dict_mut) {
            for key in [b"V".as_slice(), b"DV", b"RV"] {
                dict.remove(key);
            }
        }
    }
    if had_widget {
        remove_xfa(doc);
    }

    let kept: Vec<Object> = annots
        .into_iter()
        .zip(keep)
        .filter_map(|(annot, keep)| keep.then_some(annot))
        .collect();
    doc.get_object_mut(page_id)?
        .as_dict_mut()?
        .set("Annots", Object::Array(kept));
    for id in removed {
        doc.delete_object(id);
    }
    Ok(())
}

/// XFA packets hold their own copy of every field value.
fn remove_xfa(doc: &mut Document) {
    let form_ref = match doc.catalog_mut() {
        Ok(catalog) => match catalog.get_mut(b"AcroForm") {
            Ok(Object::Dictionary(form)) => {
                form.remove(b"XFA");
                return;
            }
            Ok(Object::Reference(id)) => *id,
            _ => return,
        },
        Err(_) => return,
    };
    if let Ok(form) = doc.get_object_mut(form_ref).and_then(Object::as_dict_mut) {
        form.remove(b"XFA");
    }
}

/// Strip textual copies of the page content kept for accessibility: structure elements of this
/// page (or of no particular page) and named marked-content property lists.
fn remove_text_copies(doc: &mut Document, page_id: ObjectId, resources: &mut Dictionary) {
    for object in doc.objects.values_mut() {
        let Object::Dictionary(dict) = object else {
            continue;
        };
        let is_struct_elem = dict.has(b"S") && dict.has(b"P") && !dict.has(b"Rect");
        let other_page = dict
            .get(b"Pg")
            .and_then(Object::as_reference)
            .is_ok_and(|pg| pg != page_id);
        if is_struct_elem && !other_page {
            for key in TEXT_COPY_KEYS {
                dict.remove(key);
            }
            dict.remove(b"T");
        }
    }

    let mut properties = sub_dict(doc, resources, b"Properties");
    for (_, value) in properties.iter_mut() {
        let dict = match value {
            Object::Reference(id) => doc.get_object_mut(*id).and_then(Object::as_dict_mut),
            other => other.as_dict_mut(),
        };
        if let Ok(dict) = dict {
            for key in TEXT_COPY_KEYS {
                dict.remove(key);
            }
        }
    }
    if !properties.is_empty() {
        resources.set("Properties", Object::Dictionary(properties));
    }
}

/// Text and lines of a page, in displayed page space (origin at the bottom left).
pub(crate) fn page_layout(doc: &Document, page_id: ObjectId) -> Result<Layout> {
    let areas = Areas::default();
    let mut scrubber = Scrubber::new(doc, &areas, Some(Layout::default()));
    let mut state = State::new();
    state.ctm = user_to_displayed(doc, page_id);
    let ops = page_operations(doc, page_id)?;
    scrubber.scrub(ops, &mut page_resources(doc, page_id), state, 0)?;
    Ok(scrubber.layout.unwrap_or_default())
}

/// Text drawn by a Form XObject, such as the appearance of an annotation.
fn form_layout(doc: &Document, form: &Stream) -> Result<Layout> {
    let areas = Areas::default();
    let mut scrubber = Scrubber::new(doc, &areas, Some(Layout::default()));
    let ops = Content::decode(&decoded_stream(form)?)?.operations;
    let mut resources = sub_dict(doc, &form.dict, b"Resources");
    scrubber.scrub(ops, &mut resources, State::new(), 0)?;
    Ok(scrubber.layout.unwrap_or_default())
}

/// Remove what is under the areas of a page and paint the boxes. Returns the XObjects that are
/// no longer drawn there.
fn redact_page(doc: &mut Document, page_id: ObjectId, areas: &Areas) -> Result<HashSet<ObjectId>> {
    let mut resources = page_resources(doc, page_id);
    let ops = page_operations(doc, page_id)?;
    let mut scrubber = Scrubber::new(doc, areas, None);
    let (kept, _) = scrubber.scrub(ops, &mut resources, State::new(), 0)?;
    let (replaced, new_objects) = (scrubber.replaced, scrubber.new_objects);
    for (id, object) in new_objects {
        doc.max_id = doc.max_id.max(id.0);
        doc.objects.insert(id, object);
    }

    remove_annotations(doc, page_id, &areas.content)?;
    remove_text_copies(doc, page_id, &mut resources);

    // The original content runs inside q/Q so that no leftover state can move or recolour a box.
    let mut operations = Vec::with_capacity(kept.len() + 7);
    operations.push(Operation::new("q", vec![]));
    operations.extend(kept);
    operations.push(Operation::new("Q", vec![]));
    operations.push(Operation::new("q", vec![]));
    operations.push(Operation::new(
        "rg",
        vec![0.0.into(), 0.0.into(), 0.0.into()],
    ));
    for [x0, y0, x1, y1] in &areas.boxes {
        operations.push(Operation::new(
            "re",
            [*x0, *y0, x1 - x0, y1 - y0].map(Object::from).to_vec(),
        ));
        operations.push(Operation::new("f", vec![]));
    }
    operations.push(Operation::new("Q", vec![]));

    // Always a new stream: `change_page_content` leaves the old ones in the file when the page
    // has several, and would alter other pages when a stream is shared.
    let mut stream = Stream::new(Dictionary::new(), Content { operations }.encode()?);
    let _ = stream.compress();
    let content_id = doc.add_object(stream);
    let page = doc.get_object_mut(page_id)?.as_dict_mut()?;
    page.set("Contents", Object::Reference(content_id));
    page.set("Resources", Object::Dictionary(resources));
    for key in [b"Thumb".as_slice(), b"PieceInfo", b"Metadata"] {
        page.remove(key);
    }
    Ok(replaced)
}

fn load_unprotected(input: &Path) -> Result<Document> {
    let doc = Document::load(input)?;
    if doc.is_encrypted() {
        return Err(PdfError::InvalidInput(
            "Document is password-protected; unlock it before redacting".into(),
        ));
    }
    Ok(doc)
}

/// Permanently redact a region of a page: removes the text, image pixels, contained vector paths
/// and annotations under it (also inside Form XObjects), then paints an opaque black box.
pub fn add_redact_rect(
    input: &Path,
    page_1based: u32,
    rect: NormalizedRect,
    output: &Path,
) -> Result<()> {
    let mut doc = load_unprotected(input)?;
    let pages = doc.get_pages();
    let Some(&page_id) = pages.get(&page_1based) else {
        return Err(PdfError::PageOutOfRange {
            page: page_1based,
            total: pages.len() as u32,
        });
    };

    if ![rect.x, rect.y, rect.width, rect.height]
        .iter()
        .all(|v| v.is_finite())
    {
        return Err(PdfError::InvalidInput("Invalid redaction area".into()));
    }
    let nx = rect.x.clamp(0.0, 1.0);
    let ny = rect.y.clamp(0.0, 1.0);
    let nw = rect.width.clamp(0.001, 1.0).min(1.0 - nx);
    let nh = rect.height.clamp(0.001, 1.0).min(1.0 - ny);
    let visible = page_visible_box(&doc, page_id);
    let rotation = page_rotation(&doc, page_id);
    let black_box = norm_rect_to_pdf(nx, ny, nw, nh, visible, rotation);
    let pad = 0.001 * (visible[2] - visible[0]).max(visible[3] - visible[1]);
    let region = [
        black_box[0] - pad,
        black_box[1] - pad,
        black_box[2] + pad,
        black_box[3] + pad,
    ];
    let areas = Areas {
        text: vec![region],
        content: vec![region],
        boxes: vec![black_box],
    };
    let replaced = redact_page(&mut doc, page_id, &areas)?;
    delete_undrawn_xobjects(&mut doc, &replaced)?;
    doc.prune_objects();
    crate::save_doc_atomic(&mut doc, output)
}

/// Result of [`redact_text`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactReport {
    /// Occurrences removed from the pages
    pub matches: usize,
    pub pages: Vec<u32>,
    /// Copies removed from bookmarks, properties, links and form values
    pub other_copies: usize,
    /// Pages without any text: they were not searched and may show the text in an image
    pub pages_without_text: Vec<u32>,
    /// The file carries attachments, which are not searched
    pub has_attachments: bool,
}

/// Find every occurrence of the given texts in the whole document, ignoring case and accents,
/// and redact them. Fails without writing anything if some occurrence could not be removed.
pub fn redact_text(input: &Path, texts: &[String], output: &Path) -> Result<RedactReport> {
    let queries: Vec<Vec<char>> = texts.iter().map(|t| fold(t)).collect();
    if queries.is_empty() || queries.iter().any(|q| q.len() < 2) {
        return Err(PdfError::InvalidInput(
            "The text to redact needs at least two characters".into(),
        ));
    }
    let mut doc = load_unprotected(input)?;
    let mut report = RedactReport {
        has_attachments: doc.objects.values().any(|o| {
            let dict = match o {
                Object::Stream(s) => &s.dict,
                Object::Dictionary(d) => d,
                _ => return false,
            };
            dict.has(b"EF")
                || matches!(
                    dict.get(b"Type").and_then(Object::as_name),
                    Ok(b"EmbeddedFile")
                )
        }),
        ..Default::default()
    };

    let mut replaced = HashSet::new();
    for (number, page_id) in doc.get_pages() {
        let layout = page_layout(&doc, page_id)?;
        if !layout
            .glyphs
            .iter()
            .any(|g| g.text.contains(char::is_alphanumeric))
        {
            report.pages_without_text.push(number);
        }
        let found = find_text(&layout.glyphs, &queries);
        let mut areas = Areas::default();
        let to_user = displayed_to_user(&doc, page_id);
        for glyphs in &found {
            let glyphs = whole_words(&layout.glyphs, glyphs);
            for [hit, paint] in match_areas(&layout.glyphs, &glyphs) {
                areas.text.push(transformed_bbox(to_user, hit));
                areas.content.push(transformed_bbox(to_user, paint));
            }
        }
        let annotations = matching_annotations(&doc, page_id, &queries);
        report.matches += found.len() + annotations.len();
        areas.content.extend(annotations);
        if areas.content.is_empty() {
            continue;
        }
        areas.boxes = areas.content.clone();
        report.pages.push(number);
        replaced.extend(redact_page(&mut doc, page_id, &areas)?);
    }
    delete_undrawn_xobjects(&mut doc, &replaced)?;
    doc.prune_objects();
    report.other_copies = blank_strings(&mut doc, &queries);
    doc.prune_objects();

    for (number, page_id) in doc.get_pages() {
        let layout = page_layout(&doc, page_id)?;
        if !find_text(&layout.glyphs, &queries).is_empty() {
            return Err(PdfError::InvalidInput(format!(
                "Some text on page {number} could not be removed; nothing was saved"
            )));
        }
    }
    crate::save_doc_atomic(&mut doc, output)?;
    Ok(report)
}

/// Lowercase, without accents and with single spaces.
fn fold(text: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for ch in text.trim().chars() {
        push_folded(&mut out, ch);
    }
    out
}

fn push_folded(out: &mut Vec<char>, ch: char) {
    match ch {
        '\u{ad}' | '\u{200b}' | '\u{feff}' => {}
        c if c.is_whitespace() => {
            if out.last().is_some_and(|last| *last != ' ') {
                out.push(' ');
            }
        }
        '\u{fb00}' => out.extend(['f', 'f']),
        '\u{fb01}' => out.extend(['f', 'i']),
        '\u{fb02}' => out.extend(['f', 'l']),
        // Combining accents
        '\u{300}'..='\u{36f}' => {}
        '\u{2010}'..='\u{2015}' | '\u{2212}' => out.push('-'),
        c => out.push(fold_char(c)),
    }
}

/// Occurrences of the queries, each as the indices of its glyphs.
fn find_text(glyphs: &[Glyph], queries: &[Vec<char>]) -> BTreeSet<Vec<usize>> {
    let mut found = BTreeSet::new();
    // Reading order finds text written out of order; writing order finds text that overlaps
    // other text, such as the invisible layer of a scanned page.
    let reading: Vec<usize> = crate::layout::lines(glyphs).into_iter().flatten().collect();
    for order in [reading, (0..glyphs.len()).collect()] {
        let mut text: Vec<char> = Vec::new();
        let mut source: Vec<usize> = Vec::new();
        let mut previous: Option<&Glyph> = None;
        for index in order {
            let glyph = &glyphs[index];
            if previous.is_some_and(|p| is_apart(p, glyph)) {
                push_folded(&mut text, ' ');
            }
            source.resize(text.len(), index);
            for ch in glyph.text.chars() {
                push_folded(&mut text, ch);
            }
            source.resize(text.len(), index);
            previous = Some(glyph);
        }
        for query in queries {
            for start in 0..(text.len() + 1).saturating_sub(query.len()) {
                if text[start..].starts_with(query) {
                    let mut indices = source[start..start + query.len()].to_vec();
                    indices.sort_unstable();
                    indices.dedup();
                    found.insert(indices);
                }
            }
        }
    }
    found
}

/// In the text layer of a scanned page only the limits of each word are known, so the whole word
/// is covered: a partial box could leave a letter in sight.
fn whole_words(glyphs: &[Glyph], indices: &[usize]) -> Vec<usize> {
    let mut out: BTreeSet<usize> = indices.iter().copied().collect();
    for &index in indices.iter().filter(|i| glyphs[**i].invisible) {
        let joined = |a: usize, b: usize| {
            let blank = |i: usize| glyphs[i].text.trim().is_empty();
            glyphs[b].invisible && !blank(a) && !blank(b) && !is_apart(&glyphs[a], &glyphs[b])
        };
        let mut i = index;
        while i > 0 && joined(i - 1, i) {
            i -= 1;
            out.insert(i);
        }
        let mut i = index;
        while i + 1 < glyphs.len() && joined(i, i + 1) {
            i += 1;
            out.insert(i);
        }
    }
    out.into_iter().collect()
}

/// For each letter of an occurrence, the area that selects only that letter and the one to cover.
fn match_areas(glyphs: &[Glyph], indices: &[usize]) -> Vec<[Rect; 2]> {
    indices
        .iter()
        .map(|i| {
            let glyph = &glyphs[*i];
            let [x0, y0, x1, y1] = glyph.bbox;
            let quarter = (glyph.angle / 90.0).round();
            let (sx, sy) = if (glyph.angle / 90.0 - quarter).abs() > 0.03 {
                (0.4, 0.4)
            } else if quarter as i32 % 2 == 0 {
                (0.8, 0.4)
            } else {
                (0.4, 0.8)
            };
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let (hw, hh) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
            let hit = [cx - hw * sx, cy - hh * sy, cx + hw * sx, cy + hh * sy];
            [hit, [x0 - 0.5, y0, x1 + 0.5, y1]]
        })
        .collect()
}

/// Rectangles of the annotations that hold one of the texts in their value, their comment or
/// their drawing.
fn matching_annotations(doc: &Document, page_id: ObjectId, queries: &[Vec<char>]) -> Vec<Rect> {
    let annots = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|page| resolve_obj(doc, page.get(b"Annots").ok()?)?.as_array().ok())
        .cloned()
        .unwrap_or_default();
    let holds = |object: &Object| {
        let mut object = object.clone();
        let mut hit = false;
        walk(&mut object, &mut |o| {
            if let Object::String(s, _) = o {
                hit |= contains_any(&decode_pdf_string(s), queries);
            }
        });
        hit
    };
    annots
        .iter()
        .filter_map(|annot| resolve_obj(doc, annot)?.as_dict().ok())
        .filter(|annot| {
            let own = [b"V".as_slice(), b"Contents", b"RC"];
            let mut fields = vec![*annot];
            while let Some(parent) = fields
                .last()
                .and_then(|d| d.get(b"Parent").ok())
                .and_then(|o| resolve_obj(doc, o)?.as_dict().ok())
                .filter(|_| fields.len() < 32)
            {
                fields.push(parent);
            }
            let in_value = fields
                .iter()
                .flat_map(|d| {
                    own.iter()
                        .filter_map(|key| resolve_obj(doc, d.get(key).ok()?))
                })
                .any(holds);
            let normal = sub_dict(doc, annot, b"AP");
            let drawn = normal
                .get(b"N")
                .ok()
                .and_then(|o| resolve_obj(doc, o)?.as_stream().ok())
                .and_then(|form| form_layout(doc, form).ok())
                .is_some_and(|layout| !find_text(&layout.glyphs, queries).is_empty());
            in_value || drawn
        })
        .filter_map(|annot| rect_entry(doc, annot, b"Rect"))
        .collect()
}

fn contains_any(text: &str, queries: &[Vec<char>]) -> bool {
    let text = fold(text);
    queries
        .iter()
        .any(|q| text.windows(q.len()).any(|window| window == q))
}

/// Overwrite every string outside the pages that contains one of the texts (bookmarks, document
/// properties, links, form values) and drop the XMP metadata if it does. Returns how many.
fn blank_strings(doc: &mut Document, queries: &[Vec<char>]) -> usize {
    let mut count = 0;
    let mut dropped = Vec::new();
    for (id, object) in &mut doc.objects {
        if let Object::Stream(s) = object
            && matches!(
                s.dict.get(b"Type").and_then(Object::as_name),
                Ok(b"Metadata")
            )
        {
            // Unreadable metadata cannot be proven clean.
            let clean = decoded_stream(s)
                .is_ok_and(|b| !contains_any(&String::from_utf8_lossy(&b), queries));
            if !clean {
                dropped.push(*id);
            }
        }
        walk(object, &mut |o| {
            if let Object::String(s, _) = o
                && contains_any(&decode_pdf_string(s), queries)
            {
                *o = lopdf::text_string("\u{2588}\u{2588}\u{2588}");
                count += 1;
            }
        });
    }
    count += dropped.len();
    for id in dropped {
        doc.delete_object(id);
    }
    count
}
