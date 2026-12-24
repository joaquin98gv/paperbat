//! PDF to PowerPoint: one slide per page, with its text in boxes that can be edited over the
//! drawing of the rest of the page.

use crate::edit_in_place::{page_resources, resolve_obj};
use crate::page::displayed_size;
use crate::paragraphs::{Paragraph, paragraphs};
use crate::redact::page_layout;
use crate::render::page_image;
use crate::{PdfError, Result};
use hayro::hayro_syntax::Pdf;
use image::{DynamicImage, ImageFormat, RgbaImage};
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::path::Path;
use std::sync::Arc;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

/// Pixels per point of the drawing behind the text.
const SCALE: f32 = 2.0;
const EMU: f32 = 12_700.0;

fn without_text(ops: Vec<Operation>) -> Vec<Operation> {
    ops.into_iter()
        .filter_map(|op| match op.operator.as_str() {
            "Tj" | "TJ" => None,
            // They also move to the next line, which no longer matters
            "'" | "\"" => None,
            _ => Some(op),
        })
        .collect()
}

/// Copy of the document whose pages have no text.
fn textless(doc: &Document, pages: &HashSet<ObjectId>) -> Result<Vec<u8>> {
    let mut doc = doc.clone();
    let mut forms: Vec<ObjectId> = Vec::new();
    let inside = |doc: &Document, resources: &Dictionary| -> Vec<ObjectId> {
        resources
            .get(b"XObject")
            .ok()
            .and_then(|o| resolve_obj(doc, o)?.as_dict().ok())
            .into_iter()
            .flat_map(|d| d.iter())
            .filter_map(|(_, o)| o.as_reference().ok())
            .collect()
    };
    for page in pages {
        forms.extend(inside(&doc, &page_resources(&doc, *page)));
        let ops = doc.get_and_decode_page_content(*page)?.operations;
        let content = Content {
            operations: without_text(ops),
        };
        doc.change_page_content(*page, content.encode()?)?;
    }
    let mut seen = HashSet::new();
    while let Some(id) = forms.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Ok(Object::Stream(form)) = doc.get_object(id) else {
            continue;
        };
        if form.dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Form") {
            continue;
        }
        let data = form
            .decompressed_content()
            .unwrap_or_else(|_| form.content.clone());
        let Ok(content) = Content::decode(&data) else {
            continue;
        };
        let mut dict = form.dict.clone();
        let more = dict
            .get(b"Resources")
            .ok()
            .and_then(|o| resolve_obj(&doc, o)?.as_dict().ok())
            .map(|r| inside(&doc, r));
        forms.extend(more.unwrap_or_default());
        dict.remove(b"Filter");
        dict.remove(b"DecodeParms");
        let clean = Content {
            operations: without_text(content.operations),
        };
        doc.set_object(id, Stream::new(dict, clean.encode()?));
    }
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes)?;
    Ok(bytes)
}

/// Colour of a text: what changes most in its place when the text is not drawn.
fn text_color(with: &RgbaImage, without: &RgbaImage, area: [f32; 4], page_h: f32) -> [u8; 3] {
    let clamp = |v: f32, max: u32| (v.max(0.0) as u32).min(max.saturating_sub(1));
    let (x0, x1) = (
        clamp(area[0] * SCALE, with.width()),
        clamp(area[2] * SCALE, with.width()),
    );
    let (y0, y1) = (
        clamp((page_h - area[3]) * SCALE, with.height()),
        clamp((page_h - area[1]) * SCALE, with.height()),
    );
    let mut best = (0, [0, 0, 0]);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (a, b) = (with.get_pixel(x, y).0, without.get_pixel(x, y).0);
            let change = (0..3).map(|i| a[i].abs_diff(b[i]) as u32).sum();
            if change > best.0 {
                best = (change, [a[0], a[1], a[2]]);
            }
        }
    }
    best.1
}

fn xml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 32 || matches!(c as u32, 0xFFFE | 0xFFFF) => {}
            c => out.push(c),
        }
    }
    out
}

fn emu(points: f32) -> i64 {
    (points * EMU).round() as i64
}

fn text_box(id: usize, p: &Paragraph, page: (f32, f32), color: [u8; 3]) -> String {
    let first = &p.lines[0];
    let size = first.size.clamp(1.0, 400.0);
    let turn = -first.angle;
    let (x, y, w, h);
    if turn.abs() < 2.0 {
        // Some room, because the font is not exactly the same
        let room = if p.is_centred() { 0.05 } else { 0.0 };
        let width = p.bbox[2] - p.bbox[0];
        x = p.bbox[0] - width * room;
        w = width * (1.06 + room) + size * 0.6;
        let top = first.origin.1 + size * 0.95;
        h = p.lines.len() as f32 * size * p.leading();
        y = page.1 - top;
    } else {
        // Boxes turn around their centre
        let (sin, cos) = first.angle.to_radians().sin_cos();
        let [x0, y0, x1, y1] = p.bbox;
        let (bw, bh) = (x1 - x0, y1 - y0);
        let long = if cos.abs() < 0.1 {
            bh
        } else if sin.abs() < 0.1 {
            bw
        } else {
            (bw / cos.abs()).min(bh / sin.abs())
        };
        w = long * 1.06 + size * 0.6;
        h = size * 1.25;
        let (cx, cy) = ((x0 + x1) / 2.0, page.1 - (y0 + y1) / 2.0);
        x = cx - w / 2.0;
        y = cy - h / 2.0;
    }
    let rotation = if turn.abs() < 2.0 {
        String::new()
    } else {
        format!(
            r#" rot="{}""#,
            (turn.rem_euclid(360.0) * 60_000.0).round() as i64
        )
    };
    let align = if p.is_centred() { r#" algn="ctr""# } else { "" };
    let wrap = if p.lines.len() > 1 { "square" } else { "none" };
    let bold = if first.bold { r#" b="1""# } else { "" };
    let [r, g, b] = color;
    let text = xml_text(&p.text());
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Texto {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm{rotation}><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="{wrap}" lIns="0" tIns="0" rIns="0" bIns="0"/><a:p><a:pPr{align}><a:lnSpc><a:spcPts val="{}"/></a:lnSpc></a:pPr><a:r><a:rPr lang="es" sz="{}"{bold}><a:solidFill><a:srgbClr val="{r:02X}{g:02X}{b:02X}"/></a:solidFill><a:latin typeface="Arial"/><a:cs typeface="Arial"/></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#,
        emu(x),
        emu(y),
        emu(w).max(1),
        emu(h).max(1),
        (size * p.leading() * 100.0).round() as i64,
        (size * 100.0).round() as i64,
    )
}

struct Slide {
    shapes: String,
    background: Option<Vec<u8>>,
}

/// Export a PDF as a PowerPoint presentation (`.pptx`). Returns the number of slides.
pub fn export_to_pptx(input: &Path, output: &Path) -> Result<usize> {
    let bytes = std::fs::read(input)?;
    let mut doc = Document::load_mem(&bytes)?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let Some(&first) = pages.first() else {
        return Err(PdfError::InvalidInput("The PDF has no pages".into()));
    };
    // PowerPoint slides measure between 1 and 56 inches, all the same
    let (w, h) = displayed_size(&doc, first);
    let (slide_w, slide_h) = (w.clamp(72.0, 4032.0), h.clamp(72.0, 4032.0));

    let mut texts: HashMap<ObjectId, Vec<Paragraph>> = HashMap::new();
    for page in &pages {
        let glyphs = page_layout(&doc, *page)?.glyphs;
        let visible = glyphs.iter().filter(|g| !g.invisible);
        let total = visible.clone().count();
        // Text whose letters are not known stays as a drawing
        let unknown = visible
            .filter(|g| g.text.is_empty() || g.text.contains('\u{FFFD}'))
            .count();
        if total > 0 && unknown * 20 <= total {
            texts.insert(*page, paragraphs(&glyphs));
        }
    }
    let parse =
        |bytes: Vec<u8>| Pdf::new(Arc::new(bytes)).map_err(|e| PdfError::Render(format!("{e:?}")));
    let drawn = if doc.is_encrypted() || doc.encryption_state.is_some() {
        doc.decrypt("").ok();
        let mut plain = Vec::new();
        doc.save_to(&mut plain)?;
        parse(plain)?
    } else {
        parse(bytes)?
    };
    let plain = parse(textless(&doc, &texts.keys().copied().collect())?)?;

    let mut slides = Vec::new();
    for (at, page) in pages.iter().enumerate() {
        let number = at as u32 + 1;
        let size = displayed_size(&doc, *page);
        let without = page_image(&plain, number, SCALE)?;
        let mut shapes = String::new();
        if let Some(list) = texts.get(page).filter(|l| !l.is_empty()) {
            let with = page_image(&drawn, number, SCALE)?;
            // Pages of another size are centred, as big as they fit
            let fit = (slide_w / size.0).min(slide_h / size.1);
            for (i, p) in list.iter().enumerate() {
                let color = text_color(&with, &without, p.lines[0].bbox, size.1);
                let mut p = p.clone();
                if (fit - 1.0).abs() > 0.001 || size != (slide_w, slide_h) {
                    move_paragraph(&mut p, fit, size, (slide_w, slide_h));
                }
                shapes.push_str(&text_box(i + 3, &p, (slide_w, slide_h), color));
            }
        }
        let blank = without
            .pixels()
            .all(|p| p.0[0] > 253 && p.0[1] > 253 && p.0[2] > 253);
        let background = if blank {
            None
        } else {
            let mut png = Vec::new();
            DynamicImage::ImageRgba8(without)
                .to_rgb8()
                .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
            Some(png)
        };
        let fit = (slide_w / size.0).min(slide_h / size.1);
        let (pw, ph) = (size.0 * fit, size.1 * fit);
        if background.is_some() {
            let picture = format!(
                r#"<p:pic><p:nvPicPr><p:cNvPr id="2" name="Fondo"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#,
                emu((slide_w - pw) / 2.0),
                emu((slide_h - ph) / 2.0),
                emu(pw),
                emu(ph)
            );
            shapes.insert_str(0, &picture);
        }
        slides.push(Slide { shapes, background });
    }
    write_pptx(&slides, (slide_w, slide_h), output)?;
    Ok(slides.len())
}

fn move_paragraph(p: &mut Paragraph, fit: f32, size: (f32, f32), slide: (f32, f32)) {
    let dx = (slide.0 - size.0 * fit) / 2.0;
    let dy = (slide.1 - size.1 * fit) / 2.0;
    let place = |r: &mut [f32; 4]| {
        *r = [
            r[0] * fit + dx,
            r[1] * fit + dy,
            r[2] * fit + dx,
            r[3] * fit + dy,
        ];
    };
    place(&mut p.bbox);
    for line in &mut p.lines {
        place(&mut line.bbox);
        line.origin = (line.origin.0 * fit + dx, line.origin.1 * fit + dy);
        line.size *= fit;
    }
}

fn write_pptx(slides: &[Slide], (w, h): (f32, f32), output: &Path) -> Result<()> {
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
    const TYPES: &str = "application/vnd.openxmlformats-officedocument.presentationml";
    const ROOT: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;
    let rels = |inner: &str| {
        format!(r#"{HEAD}<Relationships xmlns="{PACKAGE}/relationships">{inner}</Relationships>"#)
    };
    let link = |id: usize, kind: &str, target: &str| {
        format!(r#"<Relationship Id="rId{id}" Type="{OFFICE}/{kind}" Target="{target}"/>"#)
    };

    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let (mut types, mut ids) = (String::new(), String::new());
    let mut links = link(1, "slideMaster", "slideMasters/slideMaster1.xml");
    for (i, slide) in slides.iter().enumerate() {
        let n = i + 1;
        let _ = write!(
            types,
            r#"<Override PartName="/ppt/slides/slide{n}.xml" ContentType="{TYPES}.slide+xml"/>"#
        );
        let _ = write!(ids, r#"<p:sldId id="{}" r:id="rId{}"/>"#, 255 + n, n + 1);
        links.push_str(&link(n + 1, "slide", &format!("slides/slide{n}.xml")));
        let mut own = link(1, "slideLayout", "../slideLayouts/slideLayout1.xml");
        if let Some(png) = &slide.background {
            own.push_str(&link(2, "image", &format!("../media/image{n}.png")));
            files.push((format!("ppt/media/image{n}.png"), png.clone()));
        }
        let xml = format!(
            r#"{HEAD}<p:sld {NS}><p:cSld><p:spTree>{ROOT}{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#,
            slide.shapes
        );
        files.push((format!("ppt/slides/slide{n}.xml"), xml.into_bytes()));
        files.push((
            format!("ppt/slides/_rels/slide{n}.xml.rels"),
            rels(&own).into_bytes(),
        ));
    }
    let theme_id = slides.len() + 2;
    links.push_str(&link(theme_id, "theme", "theme/theme1.xml"));
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let line = format!(r#"<a:ln w="9525">{fill}</a:ln>"#);
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    let color = |name: &str, hex: &str| format!(r#"<a:{name}><a:srgbClr val="{hex}"/></a:{name}>"#);
    let colors: String = [
        ("dk1", "000000"),
        ("lt1", "FFFFFF"),
        ("dk2", "1F1A4D"),
        ("lt2", "EEEDF8"),
        ("accent1", "4430B0"),
        ("accent2", "38BDC8"),
        ("accent3", "FF8A5C"),
        ("accent4", "7C5CFF"),
        ("accent5", "F2B84B"),
        ("accent6", "4ADE80"),
        ("hlink", "0563C1"),
        ("folHlink", "954F72"),
    ]
    .iter()
    .map(|(n, h)| color(n, h))
    .collect();
    let font = r#"<a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/>"#;
    let parts = [
        (
            "[Content_Types].xml",
            format!(
                r#"{HEAD}<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/ppt/presentation.xml" ContentType="{TYPES}.presentation.main+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="{TYPES}.slideMaster+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="{TYPES}.slideLayout+xml"/><Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>{types}</Types>"#
            ),
        ),
        (
            "_rels/.rels",
            rels(&link(1, "officeDocument", "ppt/presentation.xml")),
        ),
        (
            "ppt/presentation.xml",
            format!(
                r#"{HEAD}<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="{}" cy="{}"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#,
                emu(w),
                emu(h)
            ),
        ),
        ("ppt/_rels/presentation.xml.rels", rels(&links)),
        (
            "ppt/slideMasters/slideMaster1.xml",
            format!(
                r#"{HEAD}<p:sldMaster {NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{ROOT}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#
            ),
        ),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            rels(
                &(link(1, "slideLayout", "../slideLayouts/slideLayout1.xml")
                    + &link(2, "theme", "../theme/theme1.xml")),
            ),
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml",
            format!(
                r#"{HEAD}<p:sldLayout {NS} type="blank" preserve="1"><p:cSld name="En blanco"><p:spTree>{ROOT}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#
            ),
        ),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            rels(&link(1, "slideMaster", "../slideMasters/slideMaster1.xml")),
        ),
        (
            "ppt/theme/theme1.xml",
            format!(
                r#"{HEAD}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Quinti"><a:themeElements><a:clrScheme name="Quinti">{colors}</a:clrScheme><a:fontScheme name="Quinti"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name="Quinti"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{line}{line}{line}</a:lnStyleLst><a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst><a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#
            ),
        ),
    ];
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let packed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    // The list of types goes first
    let texts = parts
        .into_iter()
        .map(|(n, x)| (n.to_string(), x.into_bytes()));
    for (name, content) in texts.chain(files) {
        zip.start_file(name, packed)?;
        zip.write_all(&content)?;
    }
    let bytes = zip.finish()?.into_inner();
    crate::write_atomic(output, |file| Ok(file.write_all(&bytes)?))
}
