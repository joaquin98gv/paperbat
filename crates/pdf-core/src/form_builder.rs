//! Creation of fillable form fields.

use crate::annots::{annots_of, set_annots};
use crate::edit_in_place::{ensure_edit_standard_font, resolve_obj};
use crate::forms_bookmarks::list_fields;
use crate::page::{begin_overlay, displayed_size, displayed_to_user, winansi};
use crate::redact::transformed_bbox;
use crate::{NormalizedRect, PdfError, Result, field_appearance};
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
    dictionary,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

const REQUIRED: i64 = 1 << 1;
const MULTILINE: i64 = 1 << 12;
/// Clicking the chosen option of a group does not leave it empty
const NO_TOGGLE_TO_OFF: i64 = 1 << 14;
const RADIO: i64 = 1 << 15;
const COMBO: i64 = 1 << 17;

/// Marks the text of the options, so that it goes away with its field
const LABEL_TAG: &[u8] = b"QuintiLabel";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormFieldKind {
    Text,
    /// Text of several lines
    Paragraph,
    Checkbox,
    /// Options of which only one can be chosen, one below the other
    Radio,
    Dropdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormFieldSpec {
    pub kind: FormFieldKind,
    /// Identifies the field; it is also its description for screen readers
    pub name: String,
    pub page: u32,
    pub rect: NormalizedRect,
    /// Options of `Radio` and `Dropdown`
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub required: bool,
}

fn invalid<T>(text: &str) -> Result<T> {
    Err(PdfError::InvalidInput(text.into()))
}

struct Builder<'a> {
    doc: &'a mut Document,
    page_id: ObjectId,
    /// Displayed page space to PDF user space
    matrix: [f32; 6],
}

impl Builder<'_> {
    /// Common entries of a widget over an area `[x0, y0, x1, y1]` of the displayed page.
    fn widget(&self, area: [f32; 4]) -> Dictionary {
        let rect = transformed_bbox(self.matrix, area);
        let turn = crate::edit_in_place::page_rotation(self.doc, self.page_id);
        let mut look = dictionary! {
            "BC" => vec![0.35.into(), 0.4.into(), 0.55.into()],
            "BG" => vec![0.96.into(), 0.97.into(), 1.into()],
        };
        if turn != 0 {
            look.set("R", i64::from(turn));
        }
        dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "Rect" => rect.map(Object::from).to_vec(),
            "P" => self.page_id,
            // Printed
            "F" => 4,
            "MK" => look,
        }
    }

    /// Drawing of a box or circle, with its mark when it is chosen.
    fn button(&mut self, size: f32, round: bool, chosen: bool) -> ObjectId {
        let s = size;
        let mut ops = String::from("0.96 0.97 1 rg 0.35 0.4 0.55 RG 1 w ");
        let circle = |r: f32| {
            let (c, k) = (s / 2.0, r * 0.5523);
            let (a, b) = (c - r, c + r);
            let (m, n) = (c - k, c + k);
            format!(
                "{b} {c} m {b} {n} {n} {b} {c} {b} c {m} {b} {a} {n} {a} {c} c {a} {m} {m} {a} {c} {a} c {n} {a} {b} {m} {b} {c} c "
            )
        };
        if round {
            ops.push_str(&circle(s / 2.0 - 0.5));
            ops.push_str("B ");
            if chosen {
                ops.push_str("0.1 0.15 0.35 rg ");
                ops.push_str(&circle(s * 0.24));
                ops.push_str("f ");
            }
        } else {
            ops.push_str(&format!("0.5 0.5 {} {} re B ", s - 1.0, s - 1.0));
            if chosen {
                ops.push_str(&format!(
                    "0.1 0.15 0.35 RG {} w 1 J 1 j {} {} m {} {} l {} {} l S",
                    s * 0.12,
                    s * 0.24,
                    s * 0.52,
                    s * 0.43,
                    s * 0.3,
                    s * 0.77,
                    s * 0.74
                ));
            }
        }
        let [a, b, c, d, ..] = self.matrix;
        self.doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form",
                "BBox" => [0.0, 0.0, s, s].map(Object::from).to_vec(),
                "Matrix" => [a, b, c, d, 0.0, 0.0].map(Object::from).to_vec(),
            },
            ops.into_bytes(),
        ))
    }

    fn states(&mut self, size: f32, round: bool, on: &str) -> Dictionary {
        let mut normal = Dictionary::new();
        normal.set(on, self.button(size, round, true));
        normal.set("Off", self.button(size, round, false));
        dictionary! { "N" => normal }
    }

    /// Text next to the options, as part of the page.
    fn labels(&mut self, field: &str, texts: &[(String, f32, f32, f32)]) -> Result<()> {
        let font = ensure_edit_standard_font(self.doc, self.page_id, "sans", false, false)?;
        let mut content = begin_overlay(self.doc, self.page_id)?;
        let ops = &mut content.operations;
        ops.push(Operation::new(
            "BDC",
            vec![
                Object::Name(LABEL_TAG.to_vec()),
                Object::Dictionary(dictionary! { "Field" => lopdf::text_string(field) }),
            ],
        ));
        for (text, x, y, size) in texts {
            ops.push(Operation::new("BT", vec![]));
            ops.push(Operation::new("g", vec![0.1.into()]));
            ops.push(Operation::new(
                "Tf",
                vec![font.as_str().into(), (*size).into()],
            ));
            ops.push(Operation::new("Td", vec![(*x).into(), (*y).into()]));
            ops.push(Operation::new("Tj", vec![winansi(text)]));
            ops.push(Operation::new("ET", vec![]));
        }
        ops.push(Operation::new("EMC", vec![]));
        ops.push(Operation::new("Q", vec![]));
        self.doc
            .change_page_content(self.page_id, content.encode()?)?;
        Ok(())
    }
}

/// Dictionary entry as an indirect object, moving it out of its parent if it was written inside.
fn indirect(doc: &mut Document, parent: ObjectId, key: &str, new: Dictionary) -> Result<ObjectId> {
    let current = doc
        .get_dictionary(parent)?
        .get(key.as_bytes())
        .ok()
        .cloned();
    let value = match current {
        Some(Object::Reference(id)) if doc.get_dictionary(id).is_ok() => return Ok(id),
        Some(Object::Dictionary(own)) => own,
        _ => new,
    };
    let id = doc.add_object(value);
    doc.get_object_mut(parent)?.as_dict_mut()?.set(key, id);
    Ok(id)
}

/// The form of the document, created if there was none, ready for a new field.
fn form(doc: &mut Document) -> Result<ObjectId> {
    let root = doc.trailer.get(b"Root")?.as_reference()?;
    let id = indirect(doc, root, "AcroForm", Dictionary::new())?;
    let mut resources = doc
        .get_dictionary(id)?
        .get(b"DR")
        .ok()
        .and_then(|o| resolve_obj(doc, o)?.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let mut fonts = resources
        .get(b"Font")
        .ok()
        .and_then(|o| resolve_obj(doc, o)?.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    if !fonts.has(b"Helv") {
        let helvetica = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        fonts.set("Helv", helvetica);
        resources.set("Font", fonts);
    }
    let dict = doc.get_object_mut(id)?.as_dict_mut()?;
    dict.set("DR", resources);
    if !dict.has(b"DA") {
        dict.set("DA", Object::string_literal("/Helv 0 Tf 0 g"));
    }
    Ok(id)
}

fn push_field(doc: &mut Document, form: ObjectId, field: ObjectId) -> Result<()> {
    let mut fields = doc
        .get_dictionary(form)?
        .get(b"Fields")
        .ok()
        .and_then(|o| resolve_obj(doc, o)?.as_array().ok())
        .cloned()
        .unwrap_or_default();
    fields.push(field.into());
    doc.get_object_mut(form)?
        .as_dict_mut()?
        .set("Fields", fields);
    Ok(())
}

/// Add a fillable field to a page.
pub fn add_form_field(input: &Path, spec: &FormFieldSpec, output: &Path) -> Result<()> {
    let mut doc = Document::load(input)?;
    let pages = doc.get_pages();
    let page_id = *pages.get(&spec.page).ok_or(PdfError::PageOutOfRange {
        page: spec.page,
        total: pages.len() as u32,
    })?;
    let name = spec.name.trim();
    if name.is_empty() {
        return invalid("Write a name for the field");
    }
    if name.contains('.') {
        return invalid("The name of a field cannot have dots");
    }
    if list_fields(&doc).iter().any(|f| f.name == name) {
        return invalid("There is already a field with that name");
    }
    let options: Vec<&str> = spec
        .options
        .iter()
        .map(|o| o.trim())
        .filter(|o| !o.is_empty())
        .collect();
    let has_options = matches!(spec.kind, FormFieldKind::Radio | FormFieldKind::Dropdown);
    if has_options && options.len() < 2 {
        return invalid("Write at least two options, one per line");
    }

    let form = form(&mut doc)?;
    let (page_w, page_h) = displayed_size(&doc, page_id);
    let w = (spec.rect.width.clamp(0.005, 1.0) * page_w).max(8.0);
    let h = (spec.rect.height.clamp(0.005, 1.0) * page_h).max(8.0);
    let x = spec.rect.x.clamp(0.0, 1.0) * page_w;
    let top = page_h - spec.rect.y.clamp(0.0, 1.0) * page_h;
    let matrix = displayed_to_user(&doc, page_id);
    let mut build = Builder {
        doc: &mut doc,
        page_id,
        matrix,
    };
    let required = if spec.required { REQUIRED } else { 0 };
    let mut annots = annots_of(build.doc, page_id);
    let mut common = dictionary! {
        "T" => lopdf::text_string(name),
        "TU" => lopdf::text_string(name),
    };

    let field = match spec.kind {
        FormFieldKind::Text | FormFieldKind::Paragraph | FormFieldKind::Dropdown => {
            let mut field = build.widget([x, top - h, x + w, top]);
            field.extend(&common);
            field.set("DA", Object::string_literal("/Helv 0 Tf 0 g"));
            match spec.kind {
                FormFieldKind::Dropdown => {
                    field.set("FT", "Ch");
                    field.set("Ff", COMBO | required);
                    let list: Vec<Object> = options.iter().map(|o| lopdf::text_string(o)).collect();
                    field.set("Opt", list);
                }
                kind => {
                    let lines = if kind == FormFieldKind::Paragraph {
                        MULTILINE
                    } else {
                        0
                    };
                    field.set("FT", "Tx");
                    field.set("Ff", lines | required);
                }
            }
            field.set("V", lopdf::text_string(""));
            let id = build.doc.add_object(field);
            field_appearance::write(build.doc, id, "");
            annots.push(id.into());
            id
        }
        FormFieldKind::Checkbox => {
            let size = w.min(h);
            let mut field = build.widget([x, top - size, x + size, top]);
            field.extend(&common);
            field.set("FT", "Btn");
            field.set("Ff", required);
            field.set("V", "Off");
            field.set("AS", "Off");
            let states = build.states(size, false, "Yes");
            field.set("AP", states);
            let id = build.doc.add_object(field);
            annots.push(id.into());
            id
        }
        FormFieldKind::Radio => {
            let id = build.doc.new_object_id();
            let step = h / options.len() as f32;
            let size = (step * 0.8).min(16.0).min(w);
            let mut kids = Vec::new();
            let mut labels = Vec::new();
            for (i, option) in options.iter().enumerate() {
                let center = top - step * (i as f32 + 0.5);
                let area = [x, center - size / 2.0, x + size, center + size / 2.0];
                let mut kid = build.widget(area);
                kid.set("Parent", id);
                kid.set("AS", "Off");
                kid.set("TU", lopdf::text_string(option));
                // Names of states are plain letters in every program
                let states = build.states(size, true, &state_name(option, i, &options));
                kid.set("AP", states);
                let kid = build.doc.add_object(kid);
                kids.push(kid.into());
                annots.push(kid.into());
                let text = size * 0.8;
                labels.push((
                    (*option).to_string(),
                    x + size * 1.4,
                    center - text * 0.35,
                    text,
                ));
            }
            common.set("FT", "Btn");
            common.set("Ff", RADIO | NO_TOGGLE_TO_OFF | required);
            common.set("V", "Off");
            common.set("Kids", Object::Array(kids));
            build.doc.set_object(id, common);
            build.labels(name, &labels)?;
            id
        }
    };
    set_annots(&mut doc, page_id, annots)?;
    push_field(&mut doc, form, field)?;
    crate::save_doc_atomic(&mut doc, output)
}

/// The option itself when it can be a name in the file, or its position otherwise.
fn state_name(option: &str, index: usize, all: &[&str]) -> String {
    let plain = option.chars().all(|c| c.is_ascii_alphanumeric());
    let once = all.iter().filter(|o| **o == option).count() == 1;
    if plain && once && !option.eq_ignore_ascii_case("off") {
        option.to_string()
    } else {
        format!("Opcion{}", index + 1)
    }
}

/// Remove a field, with its widgets and the text of its options.
pub fn delete_form_field(input: &Path, name: &str, output: &Path) -> Result<()> {
    let mut doc = Document::load(input)?;
    let Some(field) = list_fields(&doc).into_iter().find(|f| f.name == name) else {
        return invalid("The field no longer exists");
    };
    let mut gone = field.widgets.clone();
    gone.push(field.id);
    let is_gone = |o: &Object| o.as_reference().is_ok_and(|id| gone.contains(&id));

    for page_id in doc.get_pages().into_values() {
        let annots = annots_of(&doc, page_id);
        if !annots.iter().any(is_gone) {
            continue;
        }
        let kept: Vec<Object> = annots.into_iter().filter(|a| !is_gone(a)).collect();
        set_annots(&mut doc, page_id, kept)?;
        remove_labels(&mut doc, page_id, name)?;
    }
    // From its parent field or from the form
    let parent = doc
        .get_dictionary(field.id)?
        .get(b"Parent")
        .and_then(Object::as_reference)
        .ok();
    let (owner, key) = match parent {
        Some(parent) => (parent, "Kids"),
        None => (form(&mut doc)?, "Fields"),
    };
    let list: Vec<Object> = doc
        .get_dictionary(owner)?
        .get(key.as_bytes())
        .ok()
        .and_then(|o| resolve_obj(&doc, o)?.as_array().ok())
        .into_iter()
        .flatten()
        .filter(|o| !is_gone(o))
        .cloned()
        .collect();
    doc.get_object_mut(owner)?.as_dict_mut()?.set(key, list);
    for id in gone {
        doc.objects.remove(&id);
    }
    doc.prune_objects();
    crate::save_doc_atomic(&mut doc, output)
}

fn remove_labels(doc: &mut Document, page_id: ObjectId, name: &str) -> Result<()> {
    let ops = doc.get_and_decode_page_content(page_id)?.operations;
    let is_label = |op: &Operation| {
        op.operator == "BDC"
            && op.operands.first().and_then(|o| o.as_name().ok()) == Some(LABEL_TAG)
            && op
                .operands
                .get(1)
                .and_then(|o| o.as_dict().ok()?.get(b"Field").ok()?.as_str().ok())
                .is_some_and(|f| crate::forms_bookmarks::decode_pdf_string(f) == name)
    };
    if !ops.iter().any(is_label) {
        return Ok(());
    }
    let mut depth = 0;
    let mut kept = Vec::with_capacity(ops.len());
    for op in ops {
        if depth > 0 {
            match op.operator.as_str() {
                "BDC" | "BMC" => depth += 1,
                "EMC" => depth -= 1,
                _ => {}
            }
        } else if is_label(&op) {
            depth = 1;
        } else {
            kept.push(op);
        }
    }
    doc.change_page_content(page_id, Content { operations: kept }.encode()?)?;
    Ok(())
}
