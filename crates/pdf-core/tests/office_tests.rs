//! Excel and PowerPoint to PDF, PDF to PowerPoint, and paragraphs that flow again.

use pdf_core::*;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("quinti_office_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn package(path: &Path, parts: &[(&str, &str)]) {
    let mut zip = ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, xml) in parts {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

const RELS: &str =
    r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;
const R: &str = r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

fn workbook(path: &Path) {
    let mut rows = String::new();
    for r in 1..=80 {
        rows.push_str(&format!(
            r#"<row r="{r}"><c r="A{r}" t="s"><v>0</v></c><c r="B{r}" s="1"><v>{}</v></c><c r="C{r}" s="2"><v>45658</v></c></row>"#,
            r as f64 * 1000.5
        ));
    }
    let sheet = format!(
        r#"<worksheet><cols><col min="1" max="3" width="20"/></cols><sheetData>{rows}</sheetData></worksheet>"#
    );
    package(
        path,
        &[
            (
                "xl/workbook.xml",
                &format!(
                    r#"<workbook {R}><sheets><sheet name="Datos" sheetId="1" r:id="a"/><sheet name="Secreta" sheetId="2" state="hidden" r:id="b"/></sheets></workbook>"#
                ),
            ),
            (
                "xl/_rels/workbook.xml.rels",
                &format!(
                    r#"{RELS}<Relationship Id="a" Type="x/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="b" Type="x/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#
                ),
            ),
            (
                "xl/sharedStrings.xml",
                "<sst><si><r><t>Año </t></r><r><t>nuevo &amp; más</t></r></si></sst>",
            ),
            (
                "xl/styles.xml",
                r#"<styleSheet><fonts><font><sz val="11"/></font></fonts><fills><fill/></fills><borders><border/></borders><cellXfs><xf numFmtId="0"/><xf numFmtId="4"/><xf numFmtId="14"/></cellXfs></styleSheet>"#,
            ),
            ("xl/worksheets/sheet1.xml", &sheet),
            (
                "xl/worksheets/sheet2.xml",
                r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>NO MOSTRAR</t></is></c></row></sheetData></worksheet>"#,
            ),
        ],
    );
}

fn slides(path: &Path, text: &str, width: u32) {
    let a = r#"xmlns:a="a" xmlns:p="p""#;
    let slide = format!(
        r#"<p:sld {a}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="{width}" cy="2540000"/></a:xfrm><a:solidFill><a:srgbClr val="FFEEDD"/></a:solidFill></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr sz="1400"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
    );
    package(
        path,
        &[
            (
                "ppt/presentation.xml",
                &format!(
                    r#"<p:presentation {a} {R}><p:sldIdLst><p:sldId id="256" r:id="s"/></p:sldIdLst><p:sldSz cx="9144000" cy="6858000"/></p:presentation>"#
                ),
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                &format!(
                    r#"{RELS}<Relationship Id="s" Type="x/slide" Target="slides/slide1.xml"/></Relationships>"#
                ),
            ),
            ("ppt/slides/slide1.xml", &slide),
        ],
    );
}

const LONG: &str = "Este párrafo es bastante largo y ocupa varias líneas porque el cuadro que lo contiene es angosto, de modo que las palabras pasan de un renglón al siguiente sin que nadie las corte.";

#[test]
fn a_workbook_becomes_pages() {
    let dir = dir("xlsx");
    let (book, pdf) = (dir.join("a.xlsx"), dir.join("a.pdf"));
    workbook(&book);
    let pages = office_to_pdf(&book, &pdf).unwrap();
    assert!(pages >= 2);
    let text = extract_text(&pdf, None).unwrap();
    assert!(text.contains("Año nuevo & más"));
    assert!(text.contains("80.040,00"));
    assert!(text.contains("01/01/2025"));
    assert!(!text.contains("NO MOSTRAR"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn other_files_are_refused() {
    let dir = dir("bad");
    let out = dir.join("a.pdf");
    for name in ["a.xls", "a.xlsx", "a.pptx", "a.txt"] {
        let file = dir.join(name);
        std::fs::write(&file, b"esto no es un documento").unwrap();
        assert!(office_to_pdf(&file, &out).is_err(), "{name}");
    }
    package(&dir.join("b.xlsx"), &[("otra.xml", "<a/>")]);
    assert!(office_to_pdf(&dir.join("b.xlsx"), &out).is_err());
    assert!(!out.exists());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn slides_go_to_pdf_and_back() {
    let dir = dir("pptx");
    let (deck, pdf, back) = (dir.join("a.pptx"), dir.join("a.pdf"), dir.join("b.pptx"));
    slides(&deck, LONG, 3_810_000);
    assert_eq!(office_to_pdf(&deck, &pdf).unwrap(), 1);
    assert_eq!(export_to_pptx(&pdf, &back).unwrap(), 1);
    let mut zip = ZipArchive::new(std::fs::File::open(&back).unwrap()).unwrap();
    let mut xml = String::new();
    zip.by_name("ppt/slides/slide1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    // One box with the whole paragraph, in its colour, over the drawing of the shape
    assert_eq!(xml.matches("<p:sp>").count(), 1);
    assert!(xml.contains(LONG), "{xml}");
    assert!(xml.contains("C00000"));
    assert!(zip.by_name("ppt/media/image1.png").is_ok());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_paragraph_flows_again() {
    let dir = dir("paragraph");
    let (deck, pdf, out) = (dir.join("a.pptx"), dir.join("a.pdf"), dir.join("b.pdf"));
    slides(&deck, LONG, 3_810_000);
    office_to_pdf(&deck, &pdf).unwrap();
    let page = inspect_page_elements(&pdf, 1).unwrap();
    assert!(page.text_blocks.len() > 3);
    let [block] = &page.paragraph_blocks[..] else {
        panic!("{:?}", page.paragraph_blocks);
    };
    assert_eq!(block.text, LONG);

    let shorter = "Ahora dice otra cosa, más breve, aunque todavía necesita más de un renglón.\nY esto va aparte.";
    // Any line of the paragraph identifies it
    let op = page.text_blocks[2].op_index;
    edit_paragraph(&pdf, 1, op, shorter, &ParagraphLook::default(), &out).unwrap();
    let after = inspect_page_elements(&out, 1).unwrap();
    assert!((3..page.text_blocks.len()).contains(&after.text_blocks.len()));
    assert!(!extract_text(&out, None).unwrap().contains("bastante"));
    for line in &after.text_blocks {
        assert!(line.x >= block.x - 0.005);
        assert!(line.x + line.width <= block.x + block.width + 0.02);
        assert!((line.font_size - 14.0).abs() < 0.1);
    }
    assert_eq!(after.text_blocks.last().unwrap().text, "Y esto va aparte.");

    edit_paragraph(&pdf, 1, op, "", &ParagraphLook::default(), &out).unwrap();
    assert!(extract_text(&out, None).unwrap().trim().is_empty());
    std::fs::remove_dir_all(dir).ok();
}
