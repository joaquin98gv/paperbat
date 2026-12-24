//! Tables to spreadsheets, and text recognition of scanned pages.

use lopdf::{Document, Object, Stream, dictionary};
use pdf_core::export_to_xlsx;
use std::io::Read;
use std::path::{Path, PathBuf};

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pb_export_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// One A4 page per content stream, with Helvetica as F1.
fn pdf(path: &Path, contents: &[String]) {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let kids: Vec<Object> = contents
        .iter()
        .map(|c| {
            // Latin-1 matches WinAnsi for the accents used here.
            let bytes = c.chars().map(|c| c as u8).collect();
            let content = doc.add_object(Stream::new(dictionary! {}, bytes));
            let page = doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => pages, "Contents" => content,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            });
            page.into()
        })
        .collect();
    let node = dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids };
    doc.objects.insert(pages, node.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    doc.save(path).unwrap();
}

fn text_at(x: i32, y: i32, text: &str) -> String {
    format!("BT /F1 10 Tf {x} {y} Td ({text}) Tj ET\n")
}

fn sheet(path: &Path, number: u32) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut xml = String::new();
    zip.by_name(&format!("xl/worksheets/sheet{number}.xml"))
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml
}

#[test]
fn a_table_over_two_pages_becomes_one_sheet() {
    let d = dir("table");
    let (input, out) = (d.join("in.pdf"), d.join("out.xlsx"));
    let header =
        |y| text_at(50, y, "Codigo") + &text_at(150, y, "Articulo") + &text_at(400, y, "Precio");
    let row = |y, code: &str, name: &str, price: &str| {
        text_at(50, y, code) + &text_at(150, y, name) + &text_at(400, y, price)
    };
    let first = text_at(50, 800, "Lista de precios")
        + &header(760)
        + &row(745, "00123", "Azúcar blanca", "1.234,50")
        + &row(730, "00124", "Arroz", "8,90")
        + &row(715, "00125", "Fideo largo de sémola", "12")
        // Wrapped cell
        + &text_at(150, 703, "paquete familiar");
    let second =
        header(780) + &row(765, "00126", "Sal", "3,25") + &row(750, "00127", "Aceite", "15,00");
    pdf(&input, &[first, second]);
    let report = export_to_xlsx(&input, &out).unwrap();
    assert_eq!((report.tables, report.rows), (1, 6));
    let xml = sheet(&out, 1);
    assert_eq!(xml.matches("Codigo").count(), 1);
    // Codes keep their zeros; amounts are numbers.
    assert!(xml.contains(">00123<"));
    assert!(xml.contains("<v>1234.50</v>") && xml.contains("<v>8.90</v>"));
    assert!(xml.contains("Fideo largo de sémola paquete familiar"));
    assert!(xml.contains(r#"<c r="A6""#) && xml.contains(">00127<"));
    assert!(sheet(&out, 2).contains("Lista de precios"));
}

#[test]
fn borders_decide_the_columns() {
    let d = dir("borders");
    let (input, out) = (d.join("in.pdf"), d.join("out.xlsx"));
    // The texts almost touch: only the drawn lines tell the columns apart.
    let mut content = String::new();
    for (i, (a, b)) in [("Uno dos", "tres"), ("Cuatro", "cinco"), ("Seis", "siete")]
        .iter()
        .enumerate()
    {
        let y = 700 - 20 * i as i32;
        content += &text_at(55, y, a);
        content += &text_at(102, y, b);
        content += &text_at(200, y, "fin");
        content += &format!(
            "50 {} 50 20 re 100 {} 80 20 re 180 {} 80 20 re S\n",
            y - 6,
            y - 6,
            y - 6
        );
    }
    pdf(&input, &[content]);
    assert_eq!(export_to_xlsx(&input, &out).unwrap().tables, 1);
    let xml = sheet(&out, 1);
    assert!(xml.contains(">Uno dos<") && xml.contains(">tres<") && xml.contains(">fin<"));
}

#[cfg(windows)]
#[test]
fn scanned_pages_can_be_searched_and_redacted() {
    check_scan("straight", 0.0);
}

#[cfg(windows)]
#[test]
fn skewed_scans_can_be_searched_and_redacted() {
    check_scan("skewed", 3.0);
}

#[cfg(windows)]
fn check_scan(name: &str, skew: f32) {
    use pdf_core::{ImageExportFormat, export_pages_to_images, extract_text, images_to_pdf};
    use pdf_core::{ocr_languages, ocr_pdf, redact_text};

    let languages = ocr_languages().unwrap();
    if !languages.iter().any(|l| l.starts_with("es")) {
        eprintln!("skipped: Spanish recognition is not installed");
        return;
    }
    let d = dir(name);
    let (sin, cos) = skew.to_radians().sin_cos();
    let mut content = format!("{cos} {sin} {} {cos} 30 0 cm\n", -sin);
    for (i, line) in [
        "Señores: Compañía de Pruebas",
        "Cliente: María Fernanda Gutiérrez",
        "Carnet: 7654321   Teléfono: 70012345",
        "Total a pagar: 1.234,50",
    ]
    .iter()
    .enumerate()
    {
        content += &format!("BT /F1 14 Tf 60 {} Td ({line}) Tj ET\n", 700 - 40 * i);
    }
    let original = d.join("text.pdf");
    pdf(&original, &[content]);
    let images =
        export_pages_to_images(&original, &d, ImageExportFormat::Png, 130.0, None).unwrap();
    let (scan, searchable, out) = (d.join("scan.pdf"), d.join("ocr.pdf"), d.join("out.pdf"));
    images_to_pdf(&images, &scan).unwrap();

    let report = ocr_pdf(&scan, "es", &searchable).unwrap();
    assert_eq!(report.pages, [1]);
    let text = extract_text(&searchable, None).unwrap();
    for word in ["Compañía", "Fernanda", "7654321", "Teléfono"] {
        assert!(text.contains(word), "{name}: {word} not in {text}");
    }
    assert!(ocr_pdf(&searchable, "es", &d.join("again.pdf")).is_err());

    let query = ["maria fernanda".to_string(), "7654321".to_string()];
    assert_eq!(redact_text(&searchable, &query, &out).unwrap().matches, 2);
    // Recognize the redacted image again: the data is no longer in the pixels.
    let left = export_pages_to_images(&out, &d, ImageExportFormat::Png, 130.0, None).unwrap();
    images_to_pdf(&left, &scan).unwrap();
    ocr_pdf(&scan, "es", &searchable).unwrap();
    let text = extract_text(&searchable, None).unwrap();
    for gone in ["Mar", "Fernanda", "7654", "4321"] {
        assert!(!text.contains(gone), "{name}: {gone} still in {text}");
    }
    for kept in ["Cliente", "Guti", "Carnet", "70012345"] {
        assert!(text.contains(kept), "{name}: {kept} not in {text}");
    }
}

/// A page with its own text and a picture: only what the picture says is added.
#[cfg(windows)]
#[test]
fn ocr_reads_images_on_pages_with_text() {
    use pdf_core::{ImageExportFormat, NormalizedRect, export_pages_to_images, extract_text};
    use pdf_core::{insert_image_on_page, ocr_languages, ocr_pdf};

    if !ocr_languages().unwrap().iter().any(|l| l.starts_with("es")) {
        eprintln!("skipped: Spanish recognition is not installed");
        return;
    }
    let d = dir("ocr_mixed");
    let picture = d.join("picture.pdf");
    pdf(
        &picture,
        &["BT /F1 30 Tf 60 700 Td (Proveedor Horizonte) Tj ET\n\
           BT /F1 30 Tf 60 640 Td (Factura 7654321) Tj ET\n"
            .to_string()],
    );
    let images = export_pages_to_images(&picture, &d, ImageExportFormat::Png, 130.0, None).unwrap();
    let (plain, mixed, out) = (d.join("plain.pdf"), d.join("mixed.pdf"), d.join("out.pdf"));
    pdf(
        &plain,
        &[
            "BT /F1 14 Tf 60 740 Td (Este documento explica con detalle el formulario) Tj ET\n"
                .to_string(),
        ],
    );
    assert!(ocr_pdf(&plain, "es", &out).is_err());
    let rect = NormalizedRect {
        x: 0.2,
        y: 0.3,
        width: 0.6,
        height: 0.6,
    };
    insert_image_on_page(&plain, 1, &images[0], rect, &mixed).unwrap();

    assert_eq!(ocr_pdf(&mixed, "es", &out).unwrap().pages, [1]);
    let text = extract_text(&out, None).unwrap();
    for word in ["Horizonte", "7654321"] {
        assert!(text.contains(word), "{word} not in {text}");
    }
    assert_eq!(text.matches("documento").count(), 1, "{text}");
}
