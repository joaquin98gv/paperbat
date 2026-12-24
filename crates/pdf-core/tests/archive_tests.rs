//! PDF/A and documents for screen readers. The files were also checked with veraPDF.

use pdf_core::*;
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("quinti_archive_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn page_text(path: &std::path::Path) -> String {
    extract_text(path, None).unwrap()
}

/// Fonts are taken from Windows.
#[cfg(windows)]
#[test]
fn pdfa_embeds_every_font_and_keeps_the_text() {
    use lopdf::{Document, Object};
    let dir = dir("pdfa");
    let (input, output) = (dir.join("a.pdf"), dir.join("b.pdf"));
    create_sample_pdf(&input, 2).unwrap();
    let mut doc = Document::load(&input).unwrap();
    let script = lopdf::dictionary! {
        "S" => "JavaScript", "JS" => Object::string_literal("app.alert(1)")
    };
    doc.catalog_mut().unwrap().set("OpenAction", script);
    doc.save(&input).unwrap();

    let report = convert_to_pdfa(&input, &output).unwrap();
    assert_eq!(report.pages, 2);
    assert!(!report.embedded_fonts.is_empty());
    assert!(report.drawn_pages.is_empty());
    assert!(report.removed.iter().any(|r| r == "automatic actions"));

    let audit = preflight_audit(&output).unwrap();
    assert!(
        audit.unembedded_fonts.is_empty(),
        "{:?}",
        audit.unembedded_fonts
    );
    assert_eq!(page_text(&input), page_text(&output));

    let doc = Document::load(&output).unwrap();
    let catalog = doc.catalog().unwrap();
    assert!(catalog.has(b"OutputIntents") && !catalog.has(b"OpenAction"));
    let xmp = catalog.get(b"Metadata").unwrap().as_reference().unwrap();
    let xmp = &doc.get_object(xmp).unwrap().as_stream().unwrap().content;
    let xmp = String::from_utf8_lossy(xmp);
    assert!(xmp.contains("pdfaid:part") && xmp.contains("pdfaid:conformance"));
}

#[test]
fn accessible_document_says_what_it_is() {
    let dir = dir("accessible");
    let (input, output) = (dir.join("a.pdf"), dir.join("b.pdf"));
    create_sample_pdf(&input, 2).unwrap();
    assert!(!check_accessibility(&input).unwrap().tagged);

    let mut options = AccessibilityOptions {
        title: "Informe del año".into(),
        language: "es".into(),
        descriptions: vec![],
    };
    make_accessible(&input, &options, &output).unwrap();
    let report = check_accessibility(&output).unwrap();
    assert!(report.tagged);
    assert_eq!(report.title, "Informe del año");
    assert_eq!(report.language, "es");
    assert_eq!(page_text(&input), page_text(&output));

    // What it looks like must not change
    let image = |path| render_page_png(path, 1, 1.0).unwrap().png_bytes;
    assert_eq!(image(&input), image(&output));

    options.title = "  ".into();
    assert!(make_accessible(&input, &options, &output).is_err());
    options.title = "x".into();
    options.language = "es) /X (".into();
    assert!(make_accessible(&input, &options, &output).is_err());
}

#[test]
fn letters_of_windows_latin_are_kept() {
    let dir = dir("latin");
    let (input, output) = (dir.join("a.pdf"), dir.join("b.pdf"));
    create_sample_pdf(&input, 1).unwrap();
    let text = "Œuvre… Š ž ‰ †";
    add_watermark(&input, text, 0.5, 40.0, &output).unwrap();
    assert!(
        page_text(&output).contains("Œuvre"),
        "{}",
        page_text(&output)
    );
}
