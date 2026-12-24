//! Links and comments.

use lopdf::{Document, Object, Stream, dictionary};
use pdf_core::*;
use std::path::{Path, PathBuf};

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("quinti_annot_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Two A4 pages; the first is rotated and has the given annotations.
fn pdf(path: &Path, rotate: i64, annots: impl Fn(lopdf::ObjectId) -> Vec<Object>) {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let page = |doc: &mut Document, rotate: i64| {
        let content = doc.add_object(Stream::new(dictionary! {}, vec![]));
        doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content, "Rotate" => rotate,
            "MediaBox" => vec![0.into(), 0.into(), 600.into(), 800.into()],
        })
    };
    let (first, second) = (page(&mut doc, rotate), page(&mut doc, 0));
    doc.get_object_mut(first)
        .and_then(Object::as_dict_mut)
        .unwrap()
        .set("Annots", annots(second));
    let kids = vec![first.into(), second.into()];
    let node = dictionary! { "Type" => "Pages", "Count" => 2, "Kids" => kids };
    doc.objects.insert(pages, node.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    doc.save(path).unwrap();
}

fn uri(address: &str) -> Object {
    dictionary! {
        "Type" => "Annot", "Subtype" => "Link",
        "Rect" => vec![60.into(), 700.into(), 120.into(), 720.into()],
        "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal(address) },
    }
    .into()
}

#[test]
fn links_lead_to_pages_and_web_addresses_only() {
    let d = dir("links");
    let file = d.join("a.pdf");
    pdf(&file, 0, |second| {
        vec![
            uri("https://example.com/a"),
            uri("file:///c:/windows/notepad.exe"),
            dictionary! {
                "Type" => "Annot", "Subtype" => "Link",
                "Rect" => vec![0.into(), 0.into(), 60.into(), 80.into()],
                "Dest" => vec![second.into(), "Fit".into()],
            }
            .into(),
        ]
    });
    let links = list_links(&file).unwrap();
    assert_eq!(links.len(), 1);
    let links = &links[&1];
    assert_eq!(links.len(), 2);
    assert_eq!(links[0].uri.as_deref(), Some("https://example.com/a"));
    assert!((links[0].x - 0.1).abs() < 0.001 && (links[0].y - 0.1).abs() < 0.001);
    assert!((links[0].width - 0.1).abs() < 0.001 && (links[0].height - 0.025).abs() < 0.001);
    assert_eq!((links[1].page, links[1].uri.clone()), (Some(2), None));

    // On a page turned a quarter, the same rectangle is seen elsewhere
    pdf(&file, 90, |_| vec![uri("https://example.com/a")]);
    let link = &list_links(&file).unwrap()[&1][0];
    assert!(
        (link.x - 0.875).abs() < 0.001 && (link.y - 0.1).abs() < 0.001,
        "{link:?}"
    );
}

#[test]
fn comments_can_be_answered_edited_and_deleted() {
    let d = dir("comments");
    let (a, b) = (d.join("a.pdf"), d.join("b.pdf"));
    pdf(&a, 0, |_| {
        vec![
            // Written inline, as some programs do
            dictionary! {
                "Type" => "Annot", "Subtype" => "Highlight", "T" => lopdf::text_string("Ana"),
                "Rect" => vec![10.into(), 10.into(), 90.into(), 30.into()],
                "Contents" => lopdf::text_string("Revisar señal"),
            }
            .into(),
            uri("https://example.com"),
        ]
    });
    let blank = render_page_png(&a, 1, 1.0).unwrap().png_bytes;
    add_sticky_note(&a, 1, "José", "¿Está bien?", 0.5, 0.2, &a).unwrap();
    assert_ne!(
        render_page_png(&a, 1, 1.0).unwrap().png_bytes,
        blank,
        "the note is visible"
    );

    let list = list_comments(&a).unwrap();
    let texts: Vec<_> = list
        .iter()
        .map(|c| (c.author.as_str(), c.text.as_str()))
        .collect();
    assert_eq!(texts, [("José", "¿Está bien?"), ("Ana", "Revisar señal")]);
    assert!(list[0].date.is_some());

    reply_comment(&a, &list[1].id, "", "Hecho", &b).unwrap();
    let list = list_comments(&b).unwrap();
    assert_eq!(list.len(), 2);
    let reply = &list[1].replies[0];
    assert_eq!(
        (reply.author.as_str(), reply.text.as_str()),
        ("Usuario", "Hecho")
    );
    edit_comment(&b, &reply.id, "Hecho ayer", &b).unwrap();
    let list = list_comments(&b).unwrap();
    assert_eq!(list[1].replies[0].text, "Hecho ayer");
    // A reply to a reply belongs to the same thread
    reply_comment(&b, &list[1].replies[0].id, "Ana", "Gracias", &b).unwrap();
    assert_eq!(list_comments(&b).unwrap()[1].replies.len(), 2);

    delete_comment(&b, &list_comments(&b).unwrap()[1].id, &b).unwrap();
    let list = list_comments(&b).unwrap();
    assert_eq!(list.len(), 1);
    delete_comment(&b, &list[0].id, &b).unwrap();
    assert!(list_comments(&b).unwrap().is_empty());
    assert_eq!(list_links(&b).unwrap()[&1].len(), 1, "the link stays");
    assert_eq!(
        render_page_png(&b, 1, 1.0).unwrap().png_bytes,
        blank,
        "nothing left drawn"
    );

    assert!(edit_comment(&a, "1:1", "no es un comentario", &b).is_err());
    assert!(delete_comment(&a, "9:0", &b).is_err());
}

#[test]
fn the_note_icon_stands_upright_on_rotated_pages() {
    let d = dir("rotated");
    let mut icons = Vec::new();
    for rotate in [0, 90, 180, 270] {
        let file = d.join(format!("{rotate}.pdf"));
        pdf(&file, rotate, |_| vec![]);
        add_sticky_note(&file, 1, "", "Hola", 0.5, 0.5, &file).unwrap();
        let image = image::load_from_memory(&render_page_png(&file, 1, 2.0).unwrap().png_bytes)
            .unwrap()
            .to_rgb8();
        let c = &list_comments(&file).unwrap()[0];
        let (w, h) = (image.width() as f32, image.height() as f32);
        let part = image::imageops::crop_imm(
            &image,
            (c.x * w).round() as u32,
            (c.y * h).round() as u32,
            36,
            36,
        );
        icons.push(part.to_image());
    }
    for icon in &icons[1..] {
        let different = icon
            .pixels()
            .zip(icons[0].pixels())
            .filter(|(a, b)| a.0[0].abs_diff(b.0[0]) > 90)
            .count();
        assert!(different < 60, "{different} pixels differ");
    }
}

#[test]
fn highlights_and_drawings_can_be_deleted() {
    let d = dir("marks");
    let file = d.join("a.pdf");
    pdf(&file, 90, |_| vec![]);
    let blank = render_page_png(&file, 1, 1.0).unwrap().png_bytes;
    let area = NormalizedRect {
        x: 0.2,
        y: 0.3,
        width: 0.4,
        height: 0.1,
    };
    let color = RgbColor {
        r: 1.0,
        g: 0.8,
        b: 0.0,
    };
    add_highlight_rect(&file, 1, area, color, &file).unwrap();
    let stroke = [0.1, 0.4].map(|x| NormPoint { x, y: 0.7 }).to_vec();
    add_freehand_ink(&file, 1, &[stroke], 2.0, color, &file).unwrap();
    let list = list_comments(&file).unwrap();
    let kinds: Vec<_> = list.iter().map(|c| c.kind.as_str()).collect();
    assert_eq!(kinds, ["Highlight", "Ink"]);
    let c = &list[0];
    for (got, wanted) in [(c.x, 0.2), (c.y, 0.3), (c.width, 0.4), (c.height, 0.1)] {
        assert!((got - wanted).abs() < 0.001, "{c:?}");
    }
    for _ in 0..2 {
        delete_comment(&file, &list_comments(&file).unwrap()[0].id, &file).unwrap();
    }
    assert_eq!(render_page_png(&file, 1, 1.0).unwrap().png_bytes, blank);
}
