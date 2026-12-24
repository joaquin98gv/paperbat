//! Documents that a screen reader can follow: what is a heading, a paragraph or a picture, in
//! which language it is written, and what the pictures show.

use crate::annots::annots_of;
use crate::archive::describe;
use crate::edit_in_place::{inspect_page_internal, merged_paragraphs, page_resources, resolve_obj};
use crate::forms_bookmarks::decode_pdf_string;
use crate::redact::page_layout;
use crate::{EditableImageBlock, NormalizedRect, PdfError, Result};
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
    dictionary,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AccessibilityReport {
    /// It says what each part of the page is
    pub tagged: bool,
    pub title: String,
    pub language: String,
    /// Scanned pages: there is nothing to read aloud
    pub pages_without_text: Vec<u32>,
    pub pictures: Vec<Picture>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Picture {
    pub page: Option<u32>,
    pub rect: Option<NormalizedRect>,
    /// What is read aloud instead of the picture
    pub description: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessibilityOptions {
    pub title: String,
    /// Such as `es` or `es-BO`
    pub language: String,
    /// In the order of [`AccessibilityReport::pictures`]
    pub descriptions: Vec<String>,
}

fn dict_at<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    resolve_obj(doc, dict.get(key).ok()?)?.as_dict().ok()
}

fn text_at(doc: &Document, dict: &Dictionary, key: &[u8]) -> String {
    match dict.get(key).ok().and_then(|o| resolve_obj(doc, o)) {
        Some(Object::String(bytes, _)) => decode_pdf_string(bytes).trim().to_string(),
        _ => String::new(),
    }
}

/// Parts of the document that are pictures, in reading order.
fn tagged_pictures(doc: &Document) -> Vec<ObjectId> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let root = doc
        .catalog()
        .ok()
        .and_then(|c| dict_at(doc, c, b"StructTreeRoot")?.get(b"K").ok());
    let mut pending: Vec<&Object> = root.into_iter().collect();
    while let Some(object) = pending.pop() {
        if let Object::Reference(id) = object {
            if !seen.insert(*id) {
                continue;
            }
            let is_picture = doc
                .get_dictionary(*id)
                .and_then(|d| d.get(b"S"))
                .and_then(Object::as_name)
                .is_ok_and(|s| s == b"Figure");
            if is_picture {
                found.push(*id);
            }
        }
        match resolve_obj(doc, object) {
            Some(Object::Array(kids)) => pending.extend(kids.iter().rev()),
            Some(Object::Dictionary(d)) => pending.extend(d.get(b"K").ok()),
            _ => {}
        }
    }
    found
}

/// Whether an image shows something, or is just a line, a bullet or the scan of a page with text.
fn is_picture(image: &EditableImageBlock, page: (f32, f32), has_text: bool) -> bool {
    let (w, h) = (image.width * page.0, image.height * page.1);
    let whole = image.width * image.height > 0.85;
    w >= 18.0 && h >= 18.0 && !(whole && has_text)
}

fn rect_of(image: &EditableImageBlock) -> NormalizedRect {
    NormalizedRect {
        x: image.x,
        y: image.y,
        width: image.width,
        height: image.height,
    }
}

/// What helps or prevents reading the document with a screen reader.
pub fn check_accessibility(path: &Path) -> Result<AccessibilityReport> {
    let doc = Document::load(path)?;
    let catalog = doc.catalog()?;
    let tagged = catalog.has(b"StructTreeRoot")
        && dict_at(&doc, catalog, b"MarkInfo")
            .and_then(|m| m.get(b"Marked").ok()?.as_bool().ok())
            .unwrap_or(false);
    let title = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| resolve_obj(&doc, o)?.as_dict().ok())
        .map(|info| text_at(&doc, info, b"Title"))
        .unwrap_or_default();
    let mut report = AccessibilityReport {
        tagged,
        title,
        language: text_at(&doc, catalog, b"Lang"),
        ..Default::default()
    };
    let pages = doc.get_pages();
    for (number, page) in &pages {
        let has_text = page_layout(&doc, *page)?
            .glyphs
            .iter()
            .any(|g| g.text.contains(char::is_alphanumeric));
        let (content, _) = inspect_page_internal(&doc, *page, *number)?;
        if !has_text && !content.image_blocks.is_empty() {
            report.pages_without_text.push(*number);
        }
        if !tagged {
            let size = (content.page_width_pt, content.page_height_pt);
            let pictures = content.image_blocks.iter();
            report
                .pictures
                .extend(
                    pictures
                        .filter(|i| is_picture(i, size, has_text))
                        .map(|i| Picture {
                            page: Some(*number),
                            rect: Some(rect_of(i)),
                            description: String::new(),
                        }),
                );
        }
    }
    if tagged {
        for id in tagged_pictures(&doc) {
            let dict = doc.get_dictionary(id)?;
            let page = dict.get(b"Pg").and_then(Object::as_reference).ok();
            report.pictures.push(Picture {
                page: page.and_then(|p| pages.iter().find(|(_, id)| **id == p).map(|(n, _)| *n)),
                rect: None,
                description: text_at(&doc, dict, b"Alt"),
            });
        }
    }
    Ok(report)
}

/// What a piece of the content is.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// Position in the list of parts of the page
    Element(usize),
    /// Lines, backgrounds and anything else that is not read
    Decoration,
}

struct Element {
    kind: &'static str,
    marks: Vec<Object>,
    description: Option<String>,
    has_picture: bool,
}

/// Content of a page with every piece marked, and how many marks it has.
struct Marker {
    out: Vec<Operation>,
    open: Option<Part>,
    elements: Vec<Element>,
    /// Element of each mark
    marks: Vec<usize>,
}

impl Marker {
    fn close(&mut self) {
        if self.open.take().is_some() {
            self.out.push(Operation::new("EMC", vec![]));
        }
    }

    fn open(&mut self, part: Part) {
        if self.open == Some(part) {
            return;
        }
        self.close();
        self.out.push(match part {
            Part::Decoration => Operation::new("BMC", vec!["Artifact".into()]),
            Part::Element(at) => {
                let mark = self.marks.len() as i64;
                self.marks.push(at);
                let element = &mut self.elements[at];
                element.marks.push(mark.into());
                Operation::new(
                    "BDC",
                    vec![
                        element.kind.into(),
                        Object::Dictionary(dictionary! { "MCID" => mark }),
                    ],
                )
            }
        });
        self.open = Some(part);
    }

    fn mark(&mut self, operations: Vec<Operation>, part_of: impl Fn(usize, &Operation) -> Part) {
        // Marks from before, except those of layers
        let mut kept_marks: Vec<bool> = Vec::new();
        for (at, op) in operations.into_iter().enumerate() {
            match op.operator.as_str() {
                "BMC" | "BDC" => {
                    let is_layer = op
                        .operands
                        .first()
                        .is_some_and(|o| o.as_name().is_ok_and(|n| n == b"OC"));
                    kept_marks.push(is_layer);
                    if is_layer {
                        self.close();
                        self.out.push(op);
                    }
                }
                "EMC" => {
                    if kept_marks.pop() == Some(true) {
                        self.close();
                        self.out.push(op);
                    }
                }
                "MP" | "DP" => {}
                // Marks cannot cross these
                "BT" | "ET" | "q" | "Q" => {
                    self.close();
                    self.out.push(op);
                }
                "Tj" | "TJ" | "'" | "\"" | "Do" => {
                    self.open(part_of(at, &op));
                    self.out.push(op);
                }
                "m" | "re" | "l" | "c" | "v" | "y" | "h" => {
                    self.open(Part::Decoration);
                    self.out.push(op);
                }
                "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "n" | "sh" | "BI" => {
                    self.open(Part::Decoration);
                    self.out.push(op);
                    self.close();
                }
                _ => self.out.push(op),
            }
        }
        self.close();
    }
}

/// Whether a drawing used by the page has text of its own.
fn drawing_has_text(doc: &Document, resources: &Dictionary, name: &[u8]) -> bool {
    let stream = dict_at(doc, resources, b"XObject")
        .and_then(|d| resolve_obj(doc, d.get(name).ok()?)?.as_stream().ok());
    stream.is_some_and(|s| {
        let is_form = s
            .dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .is_ok_and(|n| n == b"Form");
        let content = s
            .decompressed_content()
            .unwrap_or_else(|_| s.content.clone());
        is_form
            && Content::decode(&content).is_ok_and(|c| {
                c.operations
                    .iter()
                    .any(|op| matches!(op.operator.as_str(), "Tj" | "TJ" | "'" | "\""))
            })
    })
}

/// Sizes of the headings, from the largest one.
fn heading_sizes(letters: &HashMap<u32, usize>) -> Vec<u32> {
    let Some((body, _)) = letters.iter().max_by_key(|(size, n)| (**n, **size)) else {
        return Vec::new();
    };
    let mut sizes: Vec<u32> = letters
        .keys()
        .copied()
        .filter(|size| *size as f32 > *body as f32 * 1.15)
        .collect();
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    sizes
}

/// Tenths of a point, to tell sizes apart.
fn size_key(size: f32) -> u32 {
    (size * 10.0).round() as u32
}

fn tag_document(doc: &mut Document, descriptions: &[String]) -> Result<()> {
    const HEADINGS: [&str; 3] = ["H1", "H2", "H3"];
    let pages = doc.get_pages();
    let mut inspected = Vec::new();
    let mut letters: HashMap<u32, usize> = HashMap::new();
    for (number, page) in &pages {
        let (content, lines) = inspect_page_internal(doc, *page, *number)?;
        for line in &lines {
            *letters.entry(size_key(line.eff_size)).or_default() += line.text.chars().count();
        }
        inspected.push((*page, content, lines));
    }
    let headings = heading_sizes(&letters);

    let root = doc.new_object_id();
    let whole = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    // What each mark and each annotation belongs to
    let mut owners: Vec<Object> = Vec::new();
    let mut described = descriptions.iter();

    for (key, (page, content, lines)) in inspected.into_iter().enumerate() {
        let mut marker = Marker {
            out: Vec::new(),
            open: None,
            elements: Vec::new(),
            marks: Vec::new(),
        };
        let mut parts: HashMap<usize, usize> = HashMap::new();
        // Text and pictures from top to bottom
        let mut order: Vec<(f32, usize)> = Vec::new();
        for paragraph in merged_paragraphs(&lines) {
            let size = size_key(paragraph.lines[0].size);
            let level = headings.iter().position(|s| *s == size);
            let kind = match level {
                Some(level) if paragraph.lines.len() <= 3 => HEADINGS[level.min(2)],
                _ => "P",
            };
            let at = marker.elements.len();
            for line in &paragraph.lines {
                parts.extend(lines[line.index].op_indices.iter().map(|op| (*op, at)));
            }
            order.push((content.page_height_pt - paragraph.bbox[3], at));
            marker.elements.push(Element {
                kind,
                marks: Vec::new(),
                description: None,
                has_picture: false,
            });
        }
        let size = (content.page_width_pt, content.page_height_pt);
        let has_text = !lines.is_empty();
        for image in &content.image_blocks {
            if !is_picture(image, size, has_text) {
                continue;
            }
            let at = marker.elements.len();
            parts.insert(image.op_index, at);
            order.push((image.y * size.1, at));
            marker.elements.push(Element {
                kind: "Figure",
                marks: Vec::new(),
                description: described
                    .next()
                    .map(|d| d.trim().to_string())
                    .filter(|d| !d.is_empty()),
                has_picture: true,
            });
        }
        // Drawings with text inside, such as pages placed on another page
        let resources = page_resources(doc, page);
        let operations = doc.get_and_decode_page_content(page)?.operations;
        for (at, op) in operations.iter().enumerate() {
            let name = op.operands.first().and_then(|o| o.as_name().ok());
            if op.operator == "Do"
                && !parts.contains_key(&at)
                && name.is_some_and(|n| drawing_has_text(doc, &resources, n))
            {
                parts.insert(at, marker.elements.len());
                order.push((f32::MAX, marker.elements.len()));
                marker.elements.push(Element {
                    kind: "P",
                    marks: Vec::new(),
                    description: None,
                    has_picture: false,
                });
            }
        }
        marker.mark(operations, |at, _| {
            parts
                .get(&at)
                .map_or(Part::Decoration, |element| Part::Element(*element))
        });

        let bytes = Content {
            operations: std::mem::take(&mut marker.out),
        }
        .encode()?;
        doc.change_page_content(page, bytes)?;
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let ids: Vec<ObjectId> = marker
            .elements
            .iter()
            .map(|_| doc.new_object_id())
            .collect();
        for (_, at) in order {
            let element = &marker.elements[at];
            if element.marks.is_empty() {
                continue;
            }
            let mut dict = dictionary! {
                "Type" => "StructElem",
                "S" => element.kind,
                "P" => whole,
                "Pg" => page,
                "K" => element.marks.clone(),
            };
            if let Some(text) = &element.description {
                dict.set("Alt", lopdf::text_string(text));
            }
            if element.has_picture {
                dict.set("A", dictionary! { "O" => "Layout", "Placement" => "Block" });
            }
            doc.set_object(ids[at], dict);
            kids.push(ids[at].into());
        }
        let marks: Vec<Object> = marker.marks.iter().map(|at| ids[*at].into()).collect();
        owners.extend([Object::from(key as i64), Object::Array(marks)]);
        let dict = doc.get_object_mut(page)?.as_dict_mut()?;
        dict.set("StructParents", key as i64);
        dict.set("Tabs", "S");
    }

    // Links and fields
    let mut key = pages.len() as i64;
    for page in pages.values() {
        let mut annots = annots_of(doc, *page);
        for annot in &mut annots {
            let Some(Ok(mut dict)) = resolve_obj(doc, annot).map(|o| o.as_dict().cloned()) else {
                continue;
            };
            let kind = match dict.get(b"Subtype").and_then(Object::as_name) {
                Ok(b"Link") => "Link",
                Ok(b"Widget") => "Form",
                Ok(b"Popup") => continue,
                _ => "Annot",
            };
            dict.set("StructParent", key);
            let id = match annot {
                Object::Reference(id) => {
                    doc.set_object(*id, dict);
                    *id
                }
                _ => doc.add_object(dict),
            };
            *annot = id.into();
            let element = doc.add_object(dictionary! {
                "Type" => "StructElem",
                "S" => kind,
                "P" => whole,
                "Pg" => *page,
                "K" => dictionary! { "Type" => "OBJR", "Obj" => id, "Pg" => *page },
            });
            owners.extend([Object::from(key), element.into()]);
            kids.push(element.into());
            key += 1;
        }
        if !annots.is_empty() {
            crate::annots::set_annots(doc, *page, annots)?;
        }
    }

    doc.set_object(
        whole,
        dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "P" => root,
            "K" => kids,
        },
    );
    let owners = doc.add_object(dictionary! { "Nums" => owners });
    doc.set_object(
        root,
        dictionary! {
            "Type" => "StructTreeRoot",
            "K" => whole,
            "ParentTree" => owners,
            "ParentTreeNextKey" => key,
        },
    );
    let catalog = doc.catalog_mut()?;
    catalog.set("StructTreeRoot", root);
    catalog.set("MarkInfo", dictionary! { "Marked" => true });
    Ok(())
}

/// Prepare a document for screen readers. One that already says what its parts are keeps them,
/// and only gets the title, the language and the descriptions.
pub fn make_accessible(input: &Path, options: &AccessibilityOptions, output: &Path) -> Result<()> {
    let title = options.title.trim();
    let language = options.language.trim();
    if title.is_empty() {
        return Err(PdfError::InvalidInput(
            "Write the title of the document".into(),
        ));
    }
    let is_language = (2..=20).contains(&language.len())
        && language
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !is_language {
        return Err(PdfError::InvalidInput(
            "Choose the language of the document".into(),
        ));
    }
    let already = check_accessibility(input)?.tagged;
    let mut doc = Document::load(input)?;
    if already {
        for (id, text) in tagged_pictures(&doc).into_iter().zip(&options.descriptions) {
            let dict = doc.get_object_mut(id)?.as_dict_mut()?;
            if text.trim().is_empty() {
                dict.remove(b"Alt");
            } else {
                dict.set("Alt", lopdf::text_string(text.trim()));
            }
        }
    } else {
        tag_document(&mut doc, &options.descriptions)?;
    }

    let mut info = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| resolve_obj(&doc, o)?.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    info.set("Title", lopdf::text_string(title));
    doc.trailer.set("Info", info);
    let description = Stream::new(
        dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
        describe(&mut doc, ""),
    );
    let description = doc.add_object(description.with_compression(false));
    let mut view = doc
        .catalog()
        .ok()
        .and_then(|c| dict_at(&doc, c, b"ViewerPreferences"))
        .cloned()
        .unwrap_or_default();
    view.set("DisplayDocTitle", true);
    let catalog = doc.catalog_mut()?;
    catalog.set("Metadata", description);
    catalog.set("Lang", Object::string_literal(language));
    catalog.set("ViewerPreferences", view);
    crate::save_doc_atomic(&mut doc, output)
}
