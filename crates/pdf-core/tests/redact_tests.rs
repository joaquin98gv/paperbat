//! Redaction must leave no trace of the redacted content anywhere in the saved file.

use image::ImageFormat;
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream, StringFormat,
    content::{Content, Operation},
    dictionary,
};
use pdf_core::{
    NormalizedRect, RgbColor, add_redact_rect, add_text_annotation, delete_pdf_image,
    inspect_page_elements, render_page_png,
};
use std::path::{Path, PathBuf};

const SECRET: &str = "TOPSECRET";
const PIXELS: &[u8] = b"PIXELSECRET!";

/// Top half of a 200x200 page, as displayed.
const TOP: NormalizedRect = NormalizedRect {
    x: 0.0,
    y: 0.0,
    width: 1.0,
    height: 0.5,
};

struct Pdf {
    doc: Document,
    pages_id: ObjectId,
    pages: Vec<ObjectId>,
    dir: PathBuf,
}

impl Pdf {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("pb_redact_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        Self {
            doc,
            pages_id,
            pages: Vec::new(),
            dir,
        }
    }

    fn resources(&mut self, xobjects: Dictionary) -> Dictionary {
        let font = self.doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        dictionary! { "Font" => dictionary! { "F1" => font }, "XObject" => xobjects }
    }

    fn page(&mut self, contents: &[&str], extra: Dictionary) -> ObjectId {
        let ids: Vec<Object> = contents
            .iter()
            .map(|c| {
                let stream = Stream::new(dictionary! {}, c.as_bytes().to_vec());
                Object::Reference(self.doc.add_object(stream))
            })
            .collect();
        let mut page = dictionary! {
            "Type" => "Page", "Parent" => self.pages_id, "Contents" => ids,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
        };
        page.extend(&extra);
        let id = self.doc.add_object(page);
        self.pages.push(id);
        id
    }

    fn image(&mut self) -> ObjectId {
        self.doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
            },
            PIXELS.to_vec(),
        ))
    }

    fn form(&mut self, content: &str, resources: Dictionary) -> ObjectId {
        self.doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form", "Resources" => resources,
                "BBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
            },
            content.as_bytes().to_vec(),
        ))
    }

    fn save(&mut self, pages_extra: Dictionary, catalog_extra: Dictionary) -> PathBuf {
        let kids: Vec<Object> = self.pages.iter().map(|id| (*id).into()).collect();
        let mut pages = dictionary! {
            "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids,
        };
        pages.extend(&pages_extra);
        self.doc.objects.insert(self.pages_id, pages.into());
        let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => self.pages_id };
        catalog.extend(&catalog_extra);
        let catalog_id = self.doc.add_object(catalog);
        self.doc.trailer.set("Root", catalog_id);
        let path = self.dir.join("in.pdf");
        self.doc.save(&path).unwrap();
        path
    }

    fn redact(&self, rect: NormalizedRect) -> PathBuf {
        let out = self.dir.join("out.pdf");
        add_redact_rect(&self.dir.join("in.pdf"), 1, rect, &out).unwrap();
        out
    }
}

fn holds(object: &Object, needle: &[u8]) -> bool {
    let found = |bytes: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    match object {
        Object::String(s, _) | Object::Name(s) => found(s),
        Object::Array(a) => a.iter().any(|o| holds(o, needle)),
        Object::Dictionary(d) => d.iter().any(|(_, o)| holds(o, needle)),
        Object::Stream(s) => {
            found(&s.content)
                || s.decompressed_content().is_ok_and(|c| found(&c))
                || s.dict.iter().any(|(_, o)| holds(o, needle))
        }
        _ => false,
    }
}

/// Is `needle` in any object of the file, reachable or not?
fn leaks(path: &Path, needle: &str) -> bool {
    let doc = Document::load(path).unwrap();
    doc.objects.values().any(|o| holds(o, needle.as_bytes()))
}

fn pixel(path: &Path, x: f32, y: f32) -> [u8; 4] {
    let page = render_page_png(path, 1, 1.0).unwrap();
    let img = image::load_from_memory_with_format(&page.png_bytes, ImageFormat::Png)
        .unwrap()
        .to_rgba8();
    let px = (x * (img.width() - 1) as f32) as u32;
    let py = (y * (img.height() - 1) as f32) as u32;
    img.get_pixel(px, py).0
}

#[test]
fn every_fragment_of_a_split_line_is_removed() {
    let mut pdf = Pdf::new("fragments");
    let resources = pdf.resources(dictionary! {});
    pdf.page(
        &[
            "BT /F1 12 Tf 20 150 Td (Name ) Tj (TOP) Tj [(SEC) -20 (RET)] TJ (tail) ' ET \
           BT /F1 12 Tf 20 40 Td (VISIBLE) Tj ET",
        ],
        dictionary! { "Resources" => resources },
    );
    pdf.save(dictionary! {}, dictionary! {});
    let out = pdf.redact(TOP);
    for part in ["Name", "TOP", "SEC", "RET"] {
        assert!(!leaks(&out, part), "{part} survived");
    }
    assert!(leaks(&out, "VISIBLE"));
}

#[test]
fn split_content_streams_do_not_survive_as_orphans() {
    let mut pdf = Pdf::new("orphans");
    let resources = pdf.resources(dictionary! {});
    pdf.page(
        &[
            "BT /F1 12 Tf 20 150 Td (TOPSECRET) Tj ET",
            "BT /F1 12 Tf 20 40 Td (VISIBLE) Tj ET",
        ],
        dictionary! { "Resources" => resources },
    );
    let input = pdf.save(dictionary! {}, dictionary! {});
    assert!(leaks(&input, SECRET));
    let out = pdf.redact(TOP);
    assert!(!leaks(&out, SECRET));
    assert!(leaks(&out, "VISIBLE"));
}

#[test]
fn image_data_is_deleted_even_with_shared_resources() {
    let mut pdf = Pdf::new("image");
    let image = pdf.image();
    let resources = pdf.resources(dictionary! { "Im1" => image });
    // Both pages inherit the same dictionary, but only the first one draws the image.
    pdf.page(&["q 50 0 0 50 20 130 cm /Im1 Do Q"], dictionary! {});
    pdf.page(&["BT /F1 12 Tf 20 40 Td (VISIBLE) Tj ET"], dictionary! {});
    let input = pdf.save(dictionary! { "Resources" => resources }, dictionary! {});
    assert!(leaks(&input, "PIXELSECRET"));
    let out = pdf.redact(TOP);
    assert!(!leaks(&out, "PIXELSECRET"));
    assert!(leaks(&out, "VISIBLE"));
}

#[test]
fn image_still_drawn_on_another_page_is_kept() {
    let mut pdf = Pdf::new("image_kept");
    let image = pdf.image();
    let resources = pdf.resources(dictionary! { "Im1" => image });
    pdf.page(&["q 50 0 0 50 20 130 cm /Im1 Do Q"], dictionary! {});
    pdf.page(&["q 50 0 0 50 20 130 cm /Im1 Do Q"], dictionary! {});
    pdf.save(dictionary! { "Resources" => resources }, dictionary! {});
    let out = pdf.redact(TOP);
    assert!(
        inspect_page_elements(&out, 1)
            .unwrap()
            .image_blocks
            .is_empty()
    );
    assert_eq!(
        inspect_page_elements(&out, 2).unwrap().image_blocks.len(),
        1
    );
    assert!(leaks(&out, "PIXELSECRET"));
}

#[test]
fn nested_form_xobjects_are_rewritten() {
    let mut pdf = Pdf::new("forms");
    let image = pdf.image();
    let inner_res = pdf.resources(dictionary! { "Im1" => image });
    let inner = pdf.form(
        "BT /F1 12 Tf 0 50 Td (TOPSECRET) Tj ET q 20 0 0 20 100 50 cm /Im1 Do Q \
         BT /F1 12 Tf 0 -70 Td (VISIBLE) Tj ET",
        inner_res,
    );
    let outer_res = pdf.resources(dictionary! { "Fm2" => inner });
    let outer = pdf.form("q 1 0 0 1 20 100 cm /Fm2 Do Q", outer_res);
    let resources = pdf.resources(dictionary! { "Fm1" => outer });
    pdf.page(&["/Fm1 Do"], dictionary! { "Resources" => resources });
    pdf.save(dictionary! {}, dictionary! {});
    let out = pdf.redact(TOP);
    assert!(!leaks(&out, SECRET));
    assert!(!leaks(&out, "PIXELSECRET"));
    assert!(leaks(&out, "VISIBLE"));
}

#[test]
fn self_referencing_form_does_not_hang() {
    let mut pdf = Pdf::new("cycle");
    let id = pdf.doc.new_object_id();
    let resources = pdf.resources(dictionary! { "Fm1" => id });
    let form = Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "Resources" => resources.clone(),
            "BBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
        },
        b"BT /F1 12 Tf 20 150 Td (TOPSECRET) Tj ET /Fm1 Do".to_vec(),
    );
    pdf.doc.objects.insert(id, form.into());
    pdf.page(&["/Fm1 Do"], dictionary! { "Resources" => resources });
    pdf.save(dictionary! {}, dictionary! {});
    assert!(!leaks(&pdf.redact(TOP), SECRET));
}

#[test]
fn form_field_value_and_popups_are_removed() {
    let mut pdf = Pdf::new("widget");
    let resources = pdf.resources(dictionary! {});
    let secret = || Object::String(SECRET.into(), StringFormat::Literal);
    let rect = || Object::Array(vec![20.into(), 150.into(), 120.into(), 170.into()]);
    let far = || Object::Array(vec![20.into(), 10.into(), 60.into(), 30.into()]);
    let (field, widget, note, popup) = (
        pdf.doc.new_object_id(),
        pdf.doc.new_object_id(),
        pdf.doc.new_object_id(),
        pdf.doc.new_object_id(),
    );
    for (id, dict) in [
        (
            field,
            dictionary! { "FT" => "Tx", "V" => secret(), "Kids" => vec![widget.into()] },
        ),
        (
            widget,
            dictionary! { "Subtype" => "Widget", "Parent" => field, "Rect" => rect() },
        ),
        (
            note,
            dictionary! { "Subtype" => "Text", "Rect" => rect(), "Contents" => secret(), "Popup" => popup },
        ),
        (
            popup,
            dictionary! { "Subtype" => "Popup", "Parent" => note, "Rect" => far(), "Contents" => secret() },
        ),
    ] {
        pdf.doc.objects.insert(id, dict.into());
    }
    let xfa = pdf
        .doc
        .add_object(Stream::new(dictionary! {}, SECRET.into()));
    pdf.page(
        &["BT ET"],
        dictionary! {
            "Resources" => resources,
            "Annots" => vec![popup.into(), widget.into(), note.into()],
        },
    );
    pdf.save(
        dictionary! {},
        dictionary! { "AcroForm" => dictionary! { "Fields" => vec![field.into()], "XFA" => xfa } },
    );
    assert!(!leaks(&pdf.redact(TOP), SECRET));
}

#[test]
fn accessibility_text_copies_are_removed() {
    let mut pdf = Pdf::new("actualtext");
    let mut resources = pdf.resources(dictionary! {});
    let props = pdf
        .doc
        .add_object(dictionary! { "ActualText" => Object::string_literal(SECRET) });
    resources.set("Properties", dictionary! { "P1" => props });
    let page = pdf.page(
        &[
            "/Span <</ActualText (TOPSECRET)>> BDC BT /F1 12 Tf 20 150 Td (x) Tj ET EMC \
           /Span /P1 BDC EMC",
        ],
        dictionary! { "Resources" => resources },
    );
    let elem = pdf.doc.new_object_id();
    let root = pdf
        .doc
        .add_object(dictionary! { "Type" => "StructTreeRoot", "K" => elem });
    pdf.doc.objects.insert(
        elem,
        dictionary! { "S" => "P", "P" => root, "Pg" => page, "Alt" => Object::string_literal(SECRET) }
            .into(),
    );
    pdf.save(dictionary! {}, dictionary! { "StructTreeRoot" => root });
    assert!(!leaks(&pdf.redact(TOP), SECRET));
}

#[test]
fn box_covers_the_selected_area_on_rotated_and_cropped_pages() {
    // User-space position of a text that is displayed in the top-left quarter.
    for (rotate, x, y) in [(0, 60, 140), (90, 60, 60), (180, 140, 60), (270, 140, 140)] {
        let mut pdf = Pdf::new(&format!("rotate{rotate}"));
        let resources = pdf.resources(dictionary! {});
        // Leftover scale: must not affect the box.
        let content = format!("BT /F1 6 Tf {x} {y} Td (TOPSECRET) Tj ET 0.1 0 0 0.1 0 0 cm");
        pdf.page(
            &[&content],
            dictionary! {
                "Resources" => resources, "Rotate" => rotate,
                "CropBox" => vec![50.into(), 50.into(), 150.into(), 150.into()],
            },
        );
        pdf.save(dictionary! {}, dictionary! {});
        let out = pdf.redact(NormalizedRect {
            x: 0.0,
            y: 0.0,
            width: 0.5,
            height: 0.5,
        });
        assert!(!leaks(&out, SECRET), "rotation {rotate}");
        assert_eq!(pixel(&out, 0.25, 0.25), [0, 0, 0, 255], "rotation {rotate}");
        for (px, py) in [(0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            assert_eq!(pixel(&out, px, py), [255; 4], "rotation {rotate}");
        }
    }
}

#[test]
fn undecodable_content_is_an_error_not_a_painted_box() {
    let mut pdf = Pdf::new("broken");
    let resources = pdf.resources(dictionary! {});
    let page = pdf.page(&[""], dictionary! { "Resources" => resources });
    let broken = pdf.doc.add_object(Stream::new(
        dictionary! { "Filter" => "NoSuchDecode" },
        SECRET.into(),
    ));
    pdf.doc
        .get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .unwrap()
        .set("Contents", broken);
    let input = pdf.save(dictionary! {}, dictionary! {});
    let out = pdf.dir.join("out.pdf");
    assert!(add_redact_rect(&input, 1, TOP, &out).is_err());
    assert!(!out.exists());
}

#[test]
fn text_after_a_removed_run_stays_in_place() {
    let mut pdf = Pdf::new("advance");
    let resources = pdf.resources(dictionary! {});
    pdf.page(
        &["BT /F1 12 Tf 10 150 Td (TOPSECRET) Tj (                    ) Tj (VISIBLE) Tj ET"],
        dictionary! { "Resources" => resources },
    );
    let input = pdf.save(dictionary! {}, dictionary! {});
    let out = pdf.redact(NormalizedRect { width: 0.3, ..TOP });
    assert!(!leaks(&out, SECRET));
    let end = |path: &Path| {
        let blocks = inspect_page_elements(path, 1).unwrap().text_blocks;
        let block = blocks.iter().find(|b| b.text.contains("VISIBLE")).unwrap();
        block.x + block.width
    };
    assert!((end(&input) - end(&out)).abs() < 0.01);
}

#[test]
fn deleting_an_image_deletes_its_data() {
    let mut pdf = Pdf::new("delete_image");
    let image = pdf.image();
    let resources = pdf.resources(dictionary! { "Im1" => image });
    pdf.page(
        &["q 50 0 0 50 20 130 cm /Im1 Do Q"],
        dictionary! { "Resources" => resources },
    );
    let input = pdf.save(dictionary! {}, dictionary! {});
    let op = inspect_page_elements(&input, 1).unwrap().image_blocks[0].op_index;
    let out = pdf.dir.join("out.pdf");
    delete_pdf_image(&input, 1, op, &out).unwrap();
    assert!(!leaks(&out, "PIXELSECRET"));
}

#[test]
fn adding_text_keeps_inherited_resources() {
    let mut pdf = Pdf::new("inherited");
    let resources = pdf.resources(dictionary! {});
    pdf.page(&["BT /F1 12 Tf 20 40 Td (VISIBLE) Tj ET"], dictionary! {});
    let input = pdf.save(dictionary! { "Resources" => resources }, dictionary! {});
    let out = pdf.dir.join("out.pdf");
    let black = RgbColor {
        r: 0.0,
        g: 0.0,
        b: 0.0,
    };
    add_text_annotation(&input, 1, "NEW", 0.1, 0.1, 12.0, black, &out).unwrap();
    let doc = Document::load(&out).unwrap();
    let page_id = doc.get_pages()[&1];
    let fonts = doc.get_page_fonts(page_id).unwrap();
    let own = doc.get_dictionary(page_id).unwrap();
    let own_fonts = own.get(b"Resources").and_then(Object::as_dict).unwrap();
    assert!(fonts.contains_key(b"F1".as_slice()));
    assert!(
        own_fonts
            .get(b"Font")
            .and_then(Object::as_dict)
            .unwrap()
            .has(b"F1")
    );
    let content = Content::decode(&doc.get_page_content(page_id)).unwrap();
    let shown = |op: &Operation| op.operator == "Tj";
    assert_eq!(content.operations.iter().filter(|op| shown(op)).count(), 2);
}

#[test]
fn only_the_covered_letters_are_removed() {
    let mut pdf = Pdf::new("letters");
    let res = pdf.resources(dictionary! {});
    // Courier-like positions would hide errors: Helvetica widths differ per letter.
    let content = "BT /F1 10 Tf 10 150 Td (Name JUANPEREZ phone) Tj 0 -40 Td (other line) Tj ET";
    pdf.page(&[content], dictionary! { "Resources" => res });
    let input = pdf.save(dictionary! {}, dictionary! {});
    let line = &inspect_page_elements(&input, 1).unwrap().text_blocks[0];
    assert_eq!(line.text, "Name JUANPEREZ phone");
    let out = pdf.dir.join("out.pdf");
    let report = pdf_core::redact_text(&input, &["juanpérez".to_string()], &out).unwrap();
    assert_eq!((report.matches, report.pages), (1, vec![1]));
    let text = pdf_core::extract_text(&out, None).unwrap();
    assert!(!text.contains("JUAN") && !text.contains("PEREZ"), "{text}");
    assert!(text.contains("Name") && text.contains("phone") && text.contains("other line"));
    // The end of the line did not move.
    let after = &inspect_page_elements(&out, 1).unwrap().text_blocks[0];
    assert!((after.x + after.width - line.x - line.width).abs() < 0.01);
    // The box covers the name: "Name " is 32.8 pt wide at size 10.
    assert_eq!(pixel(&out, 0.3, 0.24), [0, 0, 0, 255]);
    assert_ne!(pixel(&out, 0.19, 0.22), [0, 0, 0, 255]);
}

#[test]
fn searched_text_is_removed_everywhere() {
    let mut pdf = Pdf::new("everywhere");
    let inner = pdf.resources(dictionary! {});
    let form = pdf.form(
        "BT /F1 10 Tf 10 100 Td [(TOP) 20 (SEC) -30 (RET)] TJ ET",
        inner,
    );
    let res = pdf.resources(dictionary! { "Fm" => form });
    // Split in several operators, inside a form, rotated, and wrapped on two lines.
    pdf.page(
        &["/Fm Do BT /F1 10 Tf 10 150 Td (TOPS) Tj (ECRET) Tj ET \
           BT /F1 10 Tf 0 1 -1 0 150 20 Tm (x TOPSECRET y) Tj ET"],
        dictionary! { "Resources" => res.clone() },
    );
    let field = pdf.doc.add_object(dictionary! {
        "FT" => "Tx", "T" => Object::string_literal("f"), "Subtype" => "Widget",
        "V" => Object::string_literal(SECRET),
        "Rect" => vec![20.into(), 20.into(), 80.into(), 40.into()],
    });
    pdf.page(
        &["BT /F1 10 Tf 10 150 Td (clean) Tj ET"],
        dictionary! {
            "Resources" => res, "Annots" => vec![field.into()],
        },
    );
    let info = pdf
        .doc
        .add_object(dictionary! { "Title" => Object::string_literal("a TopSecret b") });
    pdf.doc.trailer.set("Info", info);
    let form = dictionary! { "Fields" => vec![field.into()] };
    let input = pdf.save(dictionary! {}, dictionary! { "AcroForm" => form });
    let out = pdf.dir.join("out.pdf");
    let report = pdf_core::redact_text(&input, &[SECRET.to_string()], &out).unwrap();
    assert_eq!(
        (report.matches, report.pages, report.other_copies),
        (4, vec![1, 2], 1)
    );
    let text = pdf_core::extract_text(&out, None)
        .unwrap()
        .replace(['\n', ' '], "");
    for part in ["TOP", "SEC", "RET"] {
        assert!(!text.contains(part), "{text}");
    }
    assert!(text.contains('x') && text.contains('y') && text.contains("clean"));
    assert!(!leaks(&out, SECRET) && !leaks(&out, "TopSecret"));
}

#[test]
fn text_of_a_font_without_widths_is_removed_whole() {
    let mut pdf = Pdf::new("nowidths");
    let font = dictionary! {
        "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "Unknown",
        "Encoding" => "WinAnsiEncoding",
    };
    let res = dictionary! { "Font" => dictionary! { "F1" => font } };
    pdf.page(
        &["BT /F1 10 Tf 10 150 Td (keep TOPSECRET keep) Tj ET"],
        dictionary! { "Resources" => res },
    );
    pdf.save(dictionary! {}, dictionary! {});
    let out = pdf.redact(NormalizedRect {
        x: 0.2,
        y: 0.2,
        width: 0.05,
        height: 0.05,
    });
    assert!(!leaks(&out, "keep"));
}

#[test]
fn only_the_covered_part_of_an_image_is_blackened() {
    for jpeg in [false, true] {
        let mut pdf = Pdf::new(&format!("scan{jpeg}"));
        let mut img = image::RgbImage::from_pixel(100, 100, image::Rgb([200, 60, 60]));
        for (x, y, p) in img.enumerate_pixels_mut() {
            if x < 50 && y < 50 {
                *p = image::Rgb([10, 200, 10]);
            }
        }
        let mut dict = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 100, "Height" => 100,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
        };
        let data = if jpeg {
            let mut buf = std::io::Cursor::new(Vec::new());
            img.write_to(&mut buf, ImageFormat::Jpeg).unwrap();
            dict.set("Filter", "DCTDecode");
            buf.into_inner()
        } else {
            img.clone().into_raw()
        };
        let image = pdf.doc.add_object(Stream::new(dict, data));
        let res = pdf.resources(dictionary! { "Im" => image });
        pdf.page(
            &["q 200 0 0 200 0 0 cm /Im Do Q"],
            dictionary! { "Resources" => res },
        );
        pdf.save(dictionary! {}, dictionary! {});
        let out = pdf.redact(NormalizedRect {
            x: 0.0,
            y: 0.0,
            width: 0.5,
            height: 0.5,
        });
        let close = |a: [u8; 4], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 12);
        assert!(close(pixel(&out, 0.75, 0.25), [200, 60, 60]), "jpeg {jpeg}");
        assert!(close(pixel(&out, 0.25, 0.75), [200, 60, 60]), "jpeg {jpeg}");
        // No green left in the stored pixels, not even under the box.
        let doc = Document::load(&out).unwrap();
        let mut images = 0;
        for object in doc.objects.values() {
            let Object::Stream(s) = object else { continue };
            if !matches!(
                s.dict.get(b"Subtype").and_then(Object::as_name),
                Ok(b"Image")
            ) {
                continue;
            }
            images += 1;
            let pixels = if jpeg {
                image::load_from_memory(&s.content)
                    .unwrap()
                    .into_rgb8()
                    .into_raw()
            } else {
                s.get_plain_content().unwrap()
            };
            let green = pixels
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|p| p[1] > 120)
                .count();
            assert_eq!(green, 0);
        }
        assert_eq!(images, 1);
    }
}
