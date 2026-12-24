//! Links and comments: what a page carries besides its content.

use crate::edit_in_place::{num_from_obj, resolve_obj};
use crate::forms_bookmarks::{collect_named_dests, decode_pdf_string, resolve_dest_page};
use crate::page::{displayed_size, displayed_to_user, user_to_displayed};
use crate::redact::transformed_bbox;
use crate::{PdfError, Result};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// A clickable area. Position and size are fractions of the page as displayed, from its top left
/// corner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageLink {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Web or mail address
    pub uri: Option<String>,
    /// Page of this document
    pub page: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommentReply {
    pub id: String,
    pub author: String,
    pub text: String,
    /// ISO 8601
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommentInfo {
    /// Valid for this version of the file only: any change may renumber the comments
    pub id: String,
    pub page_number: u32,
    /// Annotation type: `Text`, `Highlight`, `FreeText`, …
    pub kind: String,
    pub author: String,
    pub text: String,
    pub date: Option<String>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub replies: Vec<CommentReply>,
}

const COMMENT_KINDS: [&[u8]; 15] = [
    b"Text",
    b"FreeText",
    b"Highlight",
    b"Underline",
    b"StrikeOut",
    b"Squiggly",
    b"Ink",
    b"Line",
    b"Square",
    b"Circle",
    b"Polygon",
    b"PolyLine",
    b"Stamp",
    b"Caret",
    b"FileAttachment",
];

pub(crate) const NOTE_SIZE: f32 = 18.0;

/// Entries of the page's `/Annots`, which may be references or inline dictionaries.
pub(crate) fn annots_of(doc: &Document, page_id: ObjectId) -> Vec<Object> {
    doc.get_dictionary(page_id)
        .ok()
        .and_then(|d| resolve_obj(doc, d.get(b"Annots").ok()?)?.as_array().ok())
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn set_annots(doc: &mut Document, page_id: ObjectId, annots: Vec<Object>) -> Result<()> {
    doc.get_object_mut(page_id)?
        .as_dict_mut()?
        .set("Annots", Object::Array(annots));
    Ok(())
}

fn dict_of<'a>(doc: &'a Document, annot: &'a Object) -> Option<&'a Dictionary> {
    resolve_obj(doc, annot)?.as_dict().ok()
}

fn text_of(doc: &Document, dict: &Dictionary, key: &[u8]) -> String {
    match dict.get(key).ok().and_then(|o| resolve_obj(doc, o)) {
        Some(Object::String(bytes, _)) => decode_pdf_string(bytes),
        _ => String::new(),
    }
}

fn subtype(dict: &Dictionary) -> &[u8] {
    dict.get(b"Subtype")
        .and_then(Object::as_name)
        .unwrap_or_default()
}

/// The annotation's rectangle in displayed fractions, from the top left corner.
fn displayed_rect(doc: &Document, page_id: ObjectId, dict: &Dictionary) -> Option<[f32; 4]> {
    let rect = resolve_obj(doc, dict.get(b"Rect").ok()?)?.as_array().ok()?;
    let n: Vec<f32> = rect
        .iter()
        .filter_map(|o| num_from_obj(resolve_obj(doc, o)?))
        .collect();
    let [x0, y0, x1, y1] = n[..] else {
        return None;
    };
    let normal = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
    let b = transformed_bbox(user_to_displayed(doc, page_id), normal);
    let (w, h) = displayed_size(doc, page_id);
    Some([
        b[0] / w,
        (h - b[3]) / h,
        (b[2] - b[0]) / w,
        (b[3] - b[1]) / h,
    ])
}

/// Every link of the document that leads somewhere, by page number. Only web and mail addresses
/// are reported: a document must not be able to start programs or open files.
pub fn list_links(path: &Path) -> Result<HashMap<u32, Vec<PageLink>>> {
    let doc = Document::load(path)?;
    let pages = doc.get_pages();
    let total = pages.len() as u32;
    let numbers: HashMap<ObjectId, u32> = pages.iter().map(|(n, id)| (*id, *n)).collect();
    let named = collect_named_dests(&doc);
    let mut found = HashMap::new();
    for (number, page_id) in pages {
        let mut links = Vec::new();
        for annot in annots_of(&doc, page_id) {
            let Some(dict) = dict_of(&doc, &annot).filter(|d| subtype(d) == b"Link") else {
                continue;
            };
            let action = dict
                .get(b"A")
                .ok()
                .and_then(|a| resolve_obj(&doc, a)?.as_dict().ok());
            let uri = action
                .map(|a| text_of(&doc, a, b"URI"))
                .and_then(|uri| safe_uri(&uri));
            let dest = dict.get(b"Dest").ok().or_else(|| {
                action
                    .filter(|a| {
                        a.get(b"S")
                            .and_then(Object::as_name)
                            .is_ok_and(|s| s == b"GoTo")
                    })
                    .and_then(|a| a.get(b"D").ok())
            });
            let page = dest.and_then(|d| resolve_dest_page(&doc, d, &numbers, &named, total));
            if uri.is_none() && page.is_none() {
                continue;
            }
            if let Some([x, y, width, height]) = displayed_rect(&doc, page_id, dict) {
                links.push(PageLink {
                    x,
                    y,
                    width,
                    height,
                    uri,
                    page,
                });
            }
        }
        if !links.is_empty() {
            found.insert(number, links);
        }
    }
    Ok(found)
}

/// The address if it is a web or mail one.
pub fn safe_uri(uri: &str) -> Option<String> {
    let uri = uri.trim();
    let full = if uri.to_ascii_lowercase().starts_with("www.") {
        format!("https://{uri}")
    } else {
        uri.to_string()
    };
    let lower = full.to_ascii_lowercase();
    let known = ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len());
    let clean = !full
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '"');
    (known && clean).then_some(full)
}

/// `D:20260102030405-04'00'` as `2026-01-02T03:04:05-04:00`.
pub(crate) fn iso_date(raw: &str) -> Option<String> {
    let raw = raw.strip_prefix("D:").unwrap_or(raw);
    let digits: String = raw.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() < 8 {
        return None;
    }
    let part = |from: usize, default: &str| -> String {
        digits.get(from..from + 2).unwrap_or(default).to_string()
    };
    let zone: String = raw[digits.len()..].chars().filter(|c| *c != '\'').collect();
    let zone = match zone.as_bytes() {
        [b'+' | b'-', rest @ ..] if rest.len() >= 4 && rest[..4].iter().all(u8::is_ascii_digit) => {
            format!("{}:{}", &zone[..3], &zone[3..5])
        }
        [b'+' | b'-', a, b] if a.is_ascii_digit() && b.is_ascii_digit() => format!("{zone}:00"),
        [b'Z', ..] => "Z".to_string(),
        _ => String::new(),
    };
    Some(format!(
        "{}-{}-{}T{}:{}:{}{zone}",
        &digits[..4],
        part(4, "01"),
        part(6, "01"),
        part(8, "00"),
        part(10, "00"),
        part(12, "00"),
    ))
}

/// Now, in UTC, as `(year, month, day, hour, minute, second)`.
pub(crate) fn utc_now() -> (i64, u32, u32, u32, u32, u32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default();
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400) as u32);
    let (year, month, day) = civil_date(days);
    (year, month, day, rest / 3600, rest / 60 % 60, rest % 60)
}

/// Year, month and day of a number of days since 1970, before it too.
pub(crate) fn civil_date(days: i64) -> (i64, u32, u32) {
    // Counting years from March, the leap day comes last
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

pub(crate) fn pdf_date_now() -> Object {
    let (y, mo, d, h, mi, s) = utc_now();
    Object::string_literal(format!("D:{y:04}{mo:02}{d:02}{h:02}{mi:02}{s:02}Z"))
}

fn is_reply(dict: &Dictionary) -> bool {
    dict.has(b"IRT")
        && !dict
            .get(b"RT")
            .and_then(Object::as_name)
            .is_ok_and(|n| n == b"Group")
}

fn date_of(doc: &Document, dict: &Dictionary) -> Option<String> {
    [b"M".as_slice(), b"CreationDate"]
        .iter()
        .find_map(|key| iso_date(&text_of(doc, dict, key)))
}

/// Comments of the document in page order, each with its replies.
pub fn list_comments(path: &Path) -> Result<Vec<CommentInfo>> {
    let doc = Document::load(path)?;
    let mut comments = Vec::new();
    for (page_number, page_id) in doc.get_pages() {
        let annots = annots_of(&doc, page_id);
        // Which comment each annotation answers, following replies to replies
        let parent_of: HashMap<ObjectId, ObjectId> = annots
            .iter()
            .filter_map(|a| {
                let dict = dict_of(&doc, a).filter(|d| is_reply(d))?;
                Some((
                    a.as_reference().ok()?,
                    dict.get(b"IRT").and_then(Object::as_reference).ok()?,
                ))
            })
            .collect();
        let root_of = |mut id: ObjectId| {
            for _ in 0..64 {
                match parent_of.get(&id) {
                    Some(parent) => id = *parent,
                    None => break,
                }
            }
            id
        };
        let first = comments.len();
        let mut place: HashMap<ObjectId, usize> = HashMap::new();
        let mut replies = Vec::new();
        for (index, annot) in annots.iter().enumerate() {
            let Some(dict) = dict_of(&doc, annot) else {
                continue;
            };
            if !COMMENT_KINDS.contains(&subtype(dict)) {
                continue;
            }
            let id = format!("{page_number}:{index}");
            let (author, text) = (text_of(&doc, dict, b"T"), text_of(&doc, dict, b"Contents"));
            let date = date_of(&doc, dict);
            if is_reply(dict) {
                // Acrobat stores "accepted", "read"… as replies with a state
                if dict.has(b"State") {
                    continue;
                }
                let parent = dict.get(b"IRT").and_then(Object::as_reference).ok();
                let reply = CommentReply {
                    id,
                    author,
                    text,
                    date,
                };
                replies.push((parent.map(root_of), reply));
                continue;
            }
            let [x, y, width, height] =
                displayed_rect(&doc, page_id, dict).unwrap_or([0.0, 0.0, 0.0, 0.0]);
            if let Ok(object) = annot.as_reference() {
                place.insert(object, comments.len());
            }
            comments.push(CommentInfo {
                id,
                page_number,
                kind: String::from_utf8_lossy(subtype(dict)).into_owned(),
                author,
                text,
                date,
                x,
                y,
                width,
                height,
                replies: Vec::new(),
            });
        }
        for (parent, reply) in replies {
            if let Some(at) = parent.and_then(|p| place.get(&p)) {
                comments[*at].replies.push(reply);
            }
        }
        comments[first..].sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        for comment in &mut comments[first..] {
            comment.replies.sort_by(|a, b| a.date.cmp(&b.date));
        }
    }
    Ok(comments)
}

/// Page and position of a comment id. The annotation becomes an object of its own if it was
/// written inline, so that others can refer to it.
fn locate(doc: &mut Document, id: &str) -> Result<(ObjectId, ObjectId)> {
    let missing = || PdfError::InvalidInput("The comment is no longer in the document".into());
    let (page, index) = id.split_once(':').ok_or_else(missing)?;
    let page: u32 = page.parse().map_err(|_| missing())?;
    let index: usize = index.parse().map_err(|_| missing())?;
    let page_id = *doc.get_pages().get(&page).ok_or_else(missing)?;
    let mut annots = annots_of(doc, page_id);
    let entry = annots.get(index).ok_or_else(missing)?.clone();
    if !dict_of(doc, &entry).is_some_and(|d| COMMENT_KINDS.contains(&subtype(d))) {
        return Err(missing());
    }
    if let Ok(object) = entry.as_reference() {
        return Ok((page_id, object));
    }
    let object = doc.add_object(entry);
    annots[index] = Object::Reference(object);
    set_annots(doc, page_id, annots)?;
    Ok((page_id, object))
}

fn not_empty(text: &str) -> Result<&str> {
    let text = text.trim();
    if text.is_empty() {
        return Err(PdfError::InvalidInput(
            "Comment text cannot be empty".into(),
        ));
    }
    Ok(text)
}

/// Answer a comment.
pub fn reply_comment(
    input: &Path,
    id: &str,
    author: &str,
    text: &str,
    output: &Path,
) -> Result<()> {
    let text = not_empty(text)?;
    let mut doc = Document::load(input)?;
    let (page_id, parent) = locate(&mut doc, id)?;
    let rect = doc.get_dictionary(parent)?.get(b"Rect").cloned()?;
    let reply = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Text",
        "Rect" => rect,
        "IRT" => parent,
        "RT" => "R",
        // Hidden: viewers show replies inside the thread, not as another icon on the page
        "F" => 2 | 4,
        "Contents" => lopdf::text_string(text),
        "T" => lopdf::text_string(author_or_default(author)),
        "CreationDate" => pdf_date_now(),
        "M" => pdf_date_now(),
    });
    let mut annots = annots_of(&doc, page_id);
    annots.push(reply.into());
    set_annots(&mut doc, page_id, annots)?;
    crate::save_doc_atomic(&mut doc, output)
}

/// Change what a comment or a reply says.
pub fn edit_comment(input: &Path, id: &str, text: &str, output: &Path) -> Result<()> {
    let text = not_empty(text)?;
    let mut doc = Document::load(input)?;
    let (_, object) = locate(&mut doc, id)?;
    let dict = doc.get_object_mut(object)?.as_dict_mut()?;
    dict.set("Contents", lopdf::text_string(text));
    dict.set("M", pdf_date_now());
    // Formatted copy of the text, which would keep showing the old one
    dict.remove(b"RC");
    if subtype(dict) == b"FreeText" {
        // Its appearance is the text itself
        dict.remove(b"AP");
    }
    crate::save_doc_atomic(&mut doc, output)
}

/// Delete a comment with its replies and pop-ups.
pub fn delete_comment(input: &Path, id: &str, output: &Path) -> Result<()> {
    let mut doc = Document::load(input)?;
    let (page_id, object) = locate(&mut doc, id)?;
    let annots = annots_of(&doc, page_id);
    let mut gone = HashSet::from([object]);
    loop {
        let before = gone.len();
        for annot in &annots {
            let (Ok(own), Some(dict)) = (annot.as_reference(), dict_of(&doc, annot)) else {
                continue;
            };
            let linked = [b"IRT".as_slice(), b"Parent"].iter().any(|key| {
                dict.get(key)
                    .and_then(Object::as_reference)
                    .is_ok_and(|to| gone.contains(&to))
            });
            if linked {
                gone.insert(own);
            }
        }
        if gone.len() == before {
            break;
        }
    }
    let kept = annots
        .into_iter()
        .filter(|a| !a.as_reference().is_ok_and(|r| gone.contains(&r)))
        .collect();
    set_annots(&mut doc, page_id, kept)?;
    for id in gone {
        doc.objects.remove(&id);
    }
    // Drops the appearance too, so that nothing of the comment stays in the file
    doc.prune_objects();
    crate::save_doc_atomic(&mut doc, output)
}

pub(crate) fn author_or_default(author: &str) -> &str {
    match author.trim() {
        "" => "Usuario",
        name => name,
    }
}

/// Add a note at a point of the page, given as fractions from the top left corner.
pub fn add_sticky_note(
    input: &Path,
    page_1based: u32,
    author: &str,
    comment: &str,
    x_norm: f32,
    y_norm: f32,
    output: &Path,
) -> Result<()> {
    let comment = not_empty(comment)?;
    let mut doc = Document::load(input)?;
    let pages = doc.get_pages();
    let Some(&page_id) = pages.get(&page_1based) else {
        return Err(PdfError::PageOutOfRange {
            page: page_1based,
            total: pages.len() as u32,
        });
    };
    let (page_w, page_h) = displayed_size(&doc, page_id);
    let x = x_norm.clamp(0.02, 0.95) * page_w;
    let y = (page_h - y_norm.clamp(0.02, 0.95) * page_h - NOTE_SIZE).max(8.0);
    let note = dictionary! {
        "Subtype" => "Text",
        "Contents" => lopdf::text_string(comment),
        "T" => lopdf::text_string(author_or_default(author)),
        "Name" => "Comment",
        "C" => vec![1.0.into(), 0.82.into(), 0.12.into()],
    };
    let area = [x, y, x + NOTE_SIZE, y + NOTE_SIZE];
    let icon = format!("1 0 0 1 {x} {y} cm {NOTE_ICON}");
    draw_annotation(&mut doc, page_id, note, area, Dictionary::new(), icon)?;
    crate::save_doc_atomic(&mut doc, output)
}

/// Amber speech bubble, `NOTE_SIZE` wide.
const NOTE_ICON: &str = "0.98 0.78 0.14 rg 0.62 0.42 0.04 RG 1 w 1 j\n\
    1 5 m 1 17 l 17 17 l 17 5 l 9 5 l 5 1 l 5 5 l h B\n\
    4.5 13.5 m 13.5 13.5 l 4.5 10.75 m 13.5 10.75 l 4.5 8 m 10 8 l S";

/// Add an annotation with its drawing. `area` and `content` are in displayed page space, so it
/// looks the same whichever way the page is turned. Unlike drawing on the page, it can be
/// changed or deleted later.
pub(crate) fn draw_annotation(
    doc: &mut Document,
    page_id: ObjectId,
    mut annot: Dictionary,
    area: [f32; 4],
    resources: Dictionary,
    content: String,
) -> Result<ObjectId> {
    let to_user = displayed_to_user(doc, page_id);
    let numbers = |values: &[f32]| values.iter().map(|v| (*v).into()).collect::<Vec<Object>>();
    let appearance = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => numbers(&area),
            "Matrix" => numbers(&to_user),
            "Resources" => resources,
        },
        content.into_bytes(),
    ));
    annot.set("Type", "Annot");
    annot.set("Rect", numbers(&transformed_bbox(to_user, area)));
    annot.set("F", 4);
    annot.set("P", page_id);
    annot.set("CreationDate", pdf_date_now());
    annot.set("M", pdf_date_now());
    annot.set("AP", dictionary! { "N" => appearance });
    let id = doc.add_object(annot);
    let mut annots = annots_of(doc, page_id);
    annots.push(id.into());
    set_annots(doc, page_id, annots)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(
            iso_date("D:20260102030405-04'00'").as_deref(),
            Some("2026-01-02T03:04:05-04:00")
        );
        assert_eq!(
            iso_date("D:20260102").as_deref(),
            Some("2026-01-02T00:00:00")
        );
        assert_eq!(
            iso_date("D:20260102030405Z").as_deref(),
            Some("2026-01-02T03:04:05Z")
        );
        assert_eq!(iso_date("ayer"), None);
        let (y, m, d, ..) = utc_now();
        assert!(y >= 2026 && (1..=12).contains(&m) && (1..=31).contains(&d));
    }

    #[test]
    fn only_web_and_mail_addresses() {
        for good in ["https://a.bo", "HTTP://a.bo/x?y=1", "mailto:a@b.bo"] {
            assert_eq!(safe_uri(good).as_deref(), Some(good));
        }
        assert_eq!(safe_uri("www.a.bo").as_deref(), Some("https://www.a.bo"));
        for bad in [
            "file:///c:/x.exe",
            "javascript:alert(1)",
            "c:\\x.exe",
            "https://",
            "https://a.bo\" & calc",
            "ms-settings:",
        ] {
            assert_eq!(safe_uri(bad), None, "{bad}");
        }
    }
}
