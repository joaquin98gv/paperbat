//! Document-level structures (bookmarks, links, forms) when pages are merged or removed.

use crate::edit_in_place::resolve_obj;
use crate::forms_bookmarks::{collect_named_dests, decode_pdf_string};
use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Apply `f` to an object and everything nested in it (references are not followed).
pub(crate) fn walk(object: &mut Object, f: &mut impl FnMut(&mut Object)) {
    f(object);
    match object {
        Object::Array(items) => items.iter_mut().for_each(|o| walk(o, f)),
        Object::Dictionary(dict) => dict.iter_mut().for_each(|(_, o)| walk(o, f)),
        Object::Stream(stream) => stream.dict.iter_mut().for_each(|(_, o)| walk(o, f)),
        _ => {}
    }
}

/// Replace named destinations by the page they point to. Names live in the catalog, which a
/// merge discards, and may clash between files.
pub(crate) fn make_dests_explicit(doc: &mut Document) {
    let named: HashMap<String, Object> = collect_named_dests(doc)
        .into_iter()
        .filter_map(|(name, dest)| {
            let target = match resolve_obj(doc, &dest)? {
                Object::Dictionary(d) => resolve_obj(doc, d.get(b"D").ok()?)?,
                other => other,
            };
            target.as_array().ok()?;
            Some((name, target.clone()))
        })
        .collect();
    if named.is_empty() {
        return;
    }
    let mut fix = |object: &mut Object| {
        let Object::Dictionary(dict) = object else {
            return;
        };
        let is_goto = matches!(dict.get(b"S").and_then(Object::as_name), Ok(b"GoTo"));
        for (key, applies) in [(b"Dest".as_slice(), true), (b"D", is_goto)] {
            let name = match dict.get(key) {
                Ok(Object::String(s, _)) if applies => decode_pdf_string(s),
                Ok(Object::Name(n)) if applies => String::from_utf8_lossy(n).into_owned(),
                _ => continue,
            };
            if let Some(target) = named.get(&name) {
                dict.set(key, target.clone());
            }
        }
    };
    for object in doc.objects.values_mut() {
        walk(object, &mut fix);
    }
}

/// What a merge keeps from the catalog of each input.
pub(crate) struct MergePart {
    title: String,
    first_page: Option<ObjectId>,
    /// First and last top-level bookmark
    pub(crate) outline: Option<(ObjectId, ObjectId)>,
    form: Option<Dictionary>,
}

impl MergePart {
    pub(crate) fn of(path: &Path, doc: &Document) -> Self {
        let entry = |key: &[u8]| {
            let object = doc.catalog().ok()?.get(key).ok()?;
            resolve_obj(doc, object)?.as_dict().ok().cloned()
        };
        let outline = entry(b"Outlines").and_then(|o| {
            let id = |key: &[u8]| o.get(key).and_then(Object::as_reference).ok();
            Some((id(b"First")?, id(b"Last")?))
        });
        let form = entry(b"AcroForm").map(|mut form| {
            for key in [b"Fields".as_slice(), b"DR"] {
                if let Some(value) = form.get(key).ok().and_then(|o| resolve_obj(doc, o)) {
                    let value = value.clone();
                    form.set(key, value);
                }
            }
            form
        });
        Self {
            title: path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            first_page: doc.page_iter().next(),
            outline,
            form,
        }
    }
}

/// One bookmark per file, with the bookmarks of that file inside.
pub(crate) fn merge_outlines(doc: &mut Document, catalog: ObjectId, parts: &[MergePart]) {
    let root = doc.new_object_id();
    let entries: Vec<(ObjectId, &MergePart, ObjectId)> = parts
        .iter()
        .filter_map(|part| Some((part, part.first_page?)))
        .map(|(part, page)| (doc.new_object_id(), part, page))
        .collect();
    for (i, (id, part, page)) in entries.iter().enumerate() {
        let mut item = dictionary! {
            "Title" => lopdf::text_string(&part.title),
            "Parent" => root,
            "Dest" => vec![(*page).into(), "Fit".into()],
        };
        if i > 0 {
            item.set("Prev", entries[i - 1].0);
        }
        if let Some((next, _, _)) = entries.get(i + 1) {
            item.set("Next", *next);
        }
        if let Some((first, last)) = part.outline {
            item.set("First", first);
            item.set("Last", last);
            let mut count = 0i64;
            let mut current = Some(first);
            let mut seen = HashSet::new();
            while let Some(child) = current.filter(|c| seen.insert(*c)) {
                let Ok(dict) = doc.get_object_mut(child).and_then(Object::as_dict_mut) else {
                    break;
                };
                dict.set("Parent", *id);
                count += 1;
                current = dict.get(b"Next").and_then(Object::as_reference).ok();
            }
            // Negative: shown collapsed
            item.set("Count", -count);
        }
        doc.objects.insert(*id, item.into());
    }
    let (Some(first), Some(last)) = (entries.first(), entries.last()) else {
        return;
    };
    let outlines = dictionary! {
        "Type" => "Outlines", "First" => first.0, "Last" => last.0, "Count" => entries.len() as i64,
    };
    doc.objects.insert(root, outlines.into());
    if let Ok(catalog) = doc.get_object_mut(catalog).and_then(Object::as_dict_mut) {
        catalog.set("Outlines", root);
    }
}

/// Join the forms of all the files. Fields with the same name would share their value, so the
/// repeated ones are renamed.
pub(crate) fn merge_forms(doc: &mut Document, catalog: ObjectId, parts: Vec<MergePart>) {
    let mut merged = Dictionary::new();
    let mut fields: Vec<Object> = Vec::new();
    let mut resources = Dictionary::new();
    let mut names: HashSet<String> = HashSet::new();
    for form in parts.into_iter().filter_map(|part| part.form) {
        for field in form
            .get(b"Fields")
            .and_then(Object::as_array)
            .into_iter()
            .flatten()
        {
            if let Ok(id) = field.as_reference()
                && let Ok(dict) = doc.get_object_mut(id).and_then(Object::as_dict_mut)
                && let Ok(Object::String(raw, _)) = dict.get(b"T")
            {
                let name = decode_pdf_string(raw);
                let unique = (1..)
                    .map(|n| {
                        if n == 1 {
                            name.clone()
                        } else {
                            format!("{name}_{n}")
                        }
                    })
                    .find(|candidate| !names.contains(candidate))
                    .unwrap_or_default();
                if unique != name {
                    dict.set("T", lopdf::text_string(&unique));
                }
                names.insert(unique);
            }
            fields.push(field.clone());
        }
        if let Ok(dr) = form.get(b"DR").and_then(Object::as_dict) {
            for (category, value) in dr.iter() {
                let Some(Object::Dictionary(new)) = resolve_obj(doc, value).cloned() else {
                    continue;
                };
                let mut all = new;
                if let Ok(existing) = resources.get(category).and_then(Object::as_dict) {
                    all.extend(existing);
                }
                resources.set(category.clone(), all);
            }
        }
        for key in [b"DA".as_slice(), b"Q", b"NeedAppearances"] {
            if !merged.has(key)
                && let Ok(value) = form.get(key)
            {
                merged.set(key, value.clone());
            }
        }
    }
    if fields.is_empty() {
        return;
    }
    merged.set("Fields", fields);
    merged.set("DR", resources);
    let id = doc.add_object(merged);
    if let Ok(catalog) = doc.get_object_mut(catalog).and_then(Object::as_dict_mut) {
        catalog.set("AcroForm", id);
    }
}

/// Make removed pages unreachable: bookmarks, links and form fields would otherwise keep them,
/// with all their content, inside the saved file.
pub(crate) fn remove_pages(doc: &mut Document, pages: &HashSet<ObjectId>) {
    if pages.is_empty() {
        return;
    }
    let annots_of = |doc: &Document, page: ObjectId| -> Vec<ObjectId> {
        doc.get_dictionary(page)
            .ok()
            .and_then(|d| resolve_obj(doc, d.get(b"Annots").ok()?)?.as_array().ok())
            .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect())
            .unwrap_or_default()
    };
    let mut gone = pages.clone();
    for page in pages {
        gone.extend(annots_of(doc, *page));
    }
    for (id, object) in &doc.objects {
        let is_page = matches!(object.type_name(), Ok(b"Page"));
        if is_page && !pages.contains(id) {
            for annot in annots_of(doc, *id) {
                gone.remove(&annot);
            }
        }
    }

    // Removing the widgets of a field may leave it, and then its parent, without any.
    loop {
        for id in &gone {
            doc.objects.remove(id);
        }
        let mut emptied = HashSet::new();
        for (id, object) in &mut doc.objects {
            let had_kids = has_kids(object);
            walk(object, &mut |o| {
                if let Object::Array(items) = o {
                    let is_dest = items.get(1).is_some_and(|o| o.as_name().is_ok());
                    if !is_dest {
                        items.retain(|o| !o.as_reference().is_ok_and(|id| gone.contains(&id)));
                    }
                }
                if o.as_reference().is_ok_and(|id| gone.contains(&id)) {
                    *o = Object::Null;
                }
            });
            if had_kids && !has_kids(object) {
                emptied.insert(*id);
            }
        }
        if emptied.is_empty() {
            break;
        }
        gone = emptied;
    }
}

fn has_kids(object: &Object) -> bool {
    object
        .as_dict()
        .and_then(|d| d.get(b"Kids"))
        .and_then(Object::as_array)
        .is_ok_and(|kids| !kids.is_empty())
}
