use crate::redact::page_layout;
use crate::tables::{Block, Row, Table, decimal_separator, page_blocks, parse_number};
use crate::{PdfError, Result, inspect_pdf};
use lopdf::Document;
use serde::{Deserialize, Serialize};
use std::fmt::Write as FmtWrite;
use std::io::Write as IoWrite;
use std::path::Path;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn document_title(path: &Path) -> String {
    if let Ok(meta) = inspect_pdf(path)
        && let Some(title) = meta.title
    {
        let trimmed = title.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    path.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Documento".to_string())
}

fn extract_page_paragraphs(raw: &str) -> Vec<String> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut paragraphs = Vec::new();
    for line in normalized.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            paragraphs.push(trimmed.to_string());
        }
    }
    paragraphs
}

fn escape_xml_and_strip_ctrl(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for ch in input.chars() {
        // Strip characters forbidden in XML 1.0 (control chars other than tab, LF, CR)
        let code = ch as u32;
        let valid_xml_char = ch == '\t'
            || ch == '\n'
            || ch == '\r'
            || (0x20..=0xD7FF).contains(&code)
            || (0xE000..=0xFFFD).contains(&code)
            || (0x10000..=0x10FFFF).contains(&code);
        if !valid_xml_char {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Export a PDF to clean Markdown with `# Document Title`, `## Page N` headers, and paragraph spacing.
/// Returns the number of pages exported.
pub fn export_to_markdown(input: &Path, output: &Path) -> Result<usize> {
    let doc = Document::load(input)?;
    let total = doc.get_pages().len() as u32;
    let title = document_title(input);

    let mut md = String::new();
    let _ = writeln!(md, "# {title}");

    for page_num in 1..=total {
        let _ = writeln!(md, "\n## Página {page_num}\n");
        let raw = doc.extract_text(&[page_num]).unwrap_or_default();
        let paragraphs = extract_page_paragraphs(&raw);
        if paragraphs.is_empty() {
            let _ = writeln!(md, "_(Página sin texto)_");
        } else {
            for (idx, para) in paragraphs.iter().enumerate() {
                if idx > 0 {
                    md.push('\n');
                }
                let _ = writeln!(md, "{para}");
            }
        }
    }

    std::fs::write(output, md)?;
    Ok(total as usize)
}

/// Export a PDF to a standalone responsive HTML5 document with escaped text and page sections.
/// Returns the number of pages exported.
pub fn export_to_html(input: &Path, output: &Path) -> Result<usize> {
    let doc = Document::load(input)?;
    let total = doc.get_pages().len() as u32;
    let title = document_title(input);
    let escaped_title = escape_html(&title);

    let mut html = String::with_capacity(2048);
    let _ = write!(
        html,
        r#"<!DOCTYPE html>
<html>
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>{escaped_title}</title>
<style>
  :root {{ color-scheme: light dark; }}
  body {{
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
    line-height: 1.65;
    margin: 0;
    padding: 2rem 1rem;
    background: #f5f6f8;
    color: #181a1f;
  }}
  @media (prefers-color-scheme: dark) {{
    body {{ background: #121418; color: #e8eaed; }}
    .page {{ background: #1c1f26; border-color: #2c313c; }}
    .page h2 {{ color: #9aa4b2; border-bottom-color: #2c313c; }}
  }}
  main {{ max-width: 820px; margin: 0 auto; }}
  header h1 {{ margin: 0 0 1.5rem 0; font-size: 1.85rem; }}
  .page {{
    background: #ffffff;
    border: 1px solid #e2e5ea;
    border-radius: 10px;
    padding: 1.75rem 2rem;
    margin-bottom: 1.5rem;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.04);
  }}
  .page h2 {{
    margin: 0 0 1rem 0;
    padding-bottom: 0.5rem;
    font-size: 0.95rem;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: #5f6978;
    border-bottom: 1px solid #eceef2;
  }}
  .page p {{ margin: 0 0 0.85rem 0; white-space: pre-wrap; }}
  .page p:last-child {{ margin-bottom: 0; }}
  .empty {{ color: #8892a0; font-style: italic; }}
</style>
</head>
<body>
<main>
<header><h1>{escaped_title}</h1></header>
"#
    );

    for page_num in 1..=total {
        let _ = writeln!(html, r#"<section class="page" data-page="{page_num}">"#);
        let _ = writeln!(html, "  <h2>Página {page_num}</h2>");
        let raw = doc.extract_text(&[page_num]).unwrap_or_default();
        let paragraphs = extract_page_paragraphs(&raw);
        if paragraphs.is_empty() {
            let _ = writeln!(html, r#"  <p class="empty">(Página sin texto)</p>"#);
        } else {
            for para in paragraphs {
                let _ = writeln!(html, "  <p>{}</p>", escape_html(&para));
            }
        }
        let _ = writeln!(html, "</section>");
    }

    html.push_str("</main>\n</body>\n</html>\n");
    std::fs::write(output, html)?;
    Ok(total as usize)
}

const CONTENT_TYPES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>
"#;

const ROOT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>
"#;

const DOCUMENT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>
"#;

/// Text left where a page has none.
const EMPTY_PAGE: &str = "(Página sin texto)";

fn docx_paragraph(body: &mut String, text: &str, bold: bool, size: f32) {
    let text = escape_xml_and_strip_ctrl(text);
    let bold = if bold { "<w:b/>" } else { "" };
    // Half points
    let size = (size * 2.0).round().clamp(12.0, 96.0);
    let _ = writeln!(
        body,
        r#"    <w:p><w:pPr><w:spacing w:after="80"/></w:pPr><w:r><w:rPr>{bold}<w:sz w:val="{size}"/></w:rPr><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
    );
}

fn docx_table(body: &mut String, table: &Table) {
    // Column widths in proportion to their longest text, over the width between margins.
    let lengths = column_lengths(table, 6, 40);
    let total: usize = lengths.iter().sum();
    let widths: Vec<usize> = lengths.iter().map(|l| l * 9026 / total.max(1)).collect();
    body.push_str(r#"    <w:tbl><w:tblPr><w:tblW w:w="9026" w:type="dxa"/><w:tblBorders>"#);
    for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
        let _ = write!(
            body,
            r#"<w:{side} w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"/>"#
        );
    }
    body.push_str("</w:tblBorders></w:tblPr><w:tblGrid>");
    for width in &widths {
        let _ = write!(body, r#"<w:gridCol w:w="{width}"/>"#);
    }
    body.push_str("</w:tblGrid>\n");
    for row in &table.rows {
        body.push_str("      <w:tr>");
        let bold = if row.bold { "<w:b/>" } else { "" };
        for (cell, width) in row.cells.iter().zip(&widths) {
            let text = escape_xml_and_strip_ctrl(cell);
            let _ = write!(
                body,
                r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/></w:tcPr><w:p><w:r><w:rPr>{bold}<w:sz w:val="18"/></w:rPr><w:t xml:space="preserve">{text}</w:t></w:r></w:p></w:tc>"#
            );
        }
        body.push_str("</w:tr>\n");
    }
    // Word needs a paragraph between two tables and before the end of the document.
    body.push_str("    </w:tbl>\n    <w:p/>\n");
}

fn column_lengths(table: &Table, min: usize, max: usize) -> Vec<usize> {
    (0..table.columns.len())
        .map(|c| {
            let longest = table.rows.iter().map(|r| r.cells[c].chars().count()).max();
            longest.unwrap_or(0).clamp(min, max)
        })
        .collect()
}

/// Result of [`export_to_xlsx`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct XlsxReport {
    pub tables: usize,
    pub rows: usize,
    /// Pages without any text: probably scanned, they need OCR first
    pub pages_without_text: Vec<u32>,
}

/// Export the tables of a PDF to an Excel workbook, one sheet per table. A table that goes on
/// in the next page is a single sheet. The text outside the tables goes in its own sheet.
pub fn export_to_xlsx(input: &Path, output: &Path) -> Result<XlsxReport> {
    let doc = Document::load(input)?;
    let mut report = XlsxReport::default();
    let mut tables: Vec<Table> = Vec::new();
    let mut loose = Table {
        columns: vec![(0.0, 1.0); 2],
        ..Default::default()
    };
    // Whether the last table reached the end of the previous page
    let mut last_table_page = 0;
    for (page_num, page_id) in doc.get_pages() {
        let blocks = page_blocks(&page_layout(&doc, page_id)?);
        if blocks.is_empty() {
            report.pages_without_text.push(page_num);
        }
        let mut first = true;
        for block in blocks {
            let mut table = match block {
                Block::Line { text, bold, .. } => {
                    let cells = vec![page_num.to_string(), text];
                    loose.rows.push(Row { cells, bold });
                    continue;
                }
                Block::Table(table) => table,
            };
            let previous = tables.last_mut().filter(|previous| {
                first
                    && last_table_page + 1 == page_num
                    && previous.columns.len() == table.columns.len()
                    && previous
                        .columns
                        .iter()
                        .zip(&table.columns)
                        .all(|(a, b)| a.0 < b.1 && b.0 < a.1)
            });
            first = false;
            last_table_page = page_num;
            match previous {
                Some(previous) => {
                    // The header is usually repeated on every page.
                    let header = previous.rows.first().map(|r| r.cells.clone());
                    if table.rows.first().map(|r| r.cells.clone()) == header {
                        table.rows.remove(0);
                    }
                    previous.rows.append(&mut table.rows);
                }
                None => tables.push(table),
            }
        }
    }
    if tables.is_empty() && loose.rows.is_empty() {
        return Err(PdfError::InvalidInput(
            "The document has no text; recognize it first (OCR)".into(),
        ));
    }
    report.tables = tables.len();
    report.rows = tables.iter().map(|t| t.rows.len()).sum();

    let mut sheets: Vec<(String, Table)> = tables
        .into_iter()
        .enumerate()
        .map(|(i, table)| (format!("Tabla {}", i + 1), table))
        .collect();
    if !loose.rows.is_empty() {
        let cells = vec!["Página".to_string(), "Texto".to_string()];
        loose.rows.insert(0, Row { cells, bold: true });
        sheets.push(("Texto".to_string(), loose));
    }
    write_xlsx(&sheets, output)?;
    Ok(report)
}

/// `A`, `B`, ... `Z`, `AA`...
fn column_name(mut index: usize) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, char::from(b'A' + (index % 26) as u8));
        if index < 26 {
            return name;
        }
        index = index / 26 - 1;
    }
}

fn write_xlsx(sheets: &[(String, Table)], output: &Path) -> Result<()> {
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
    const TYPES: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

    let cells = sheets
        .iter()
        .flat_map(|(_, t)| &t.rows)
        .flat_map(|r| &r.cells);
    let decimal = decimal_separator(cells.map(String::as_str));
    let mut files: Vec<(String, String)> = Vec::new();
    let (mut types, mut names, mut links) = (String::new(), String::new(), String::new());
    for (i, (name, table)) in sheets.iter().enumerate() {
        let n = i + 1;
        let _ = write!(
            types,
            r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="{TYPES}.worksheet+xml"/>"#
        );
        let _ = write!(
            names,
            r#"<sheet name="{name}" sheetId="{n}" r:id="rId{n}"/>"#
        );
        let _ = write!(
            links,
            r#"<Relationship Id="rId{n}" Type="{OFFICE}/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        );
        let mut sheet = format!(r#"{HEAD}<worksheet xmlns="{MAIN}"><cols>"#);
        for (c, length) in column_lengths(table, 8, 60).into_iter().enumerate() {
            let c = c + 1;
            let width = length + 2;
            let _ = write!(
                sheet,
                r#"<col min="{c}" max="{c}" width="{width}" customWidth="1"/>"#
            );
        }
        sheet.push_str("</cols><sheetData>");
        for (r, row) in table.rows.iter().enumerate() {
            let r = r + 1;
            let _ = write!(sheet, r#"<row r="{r}">"#);
            for (c, cell) in row.cells.iter().enumerate().filter(|(_, c)| !c.is_empty()) {
                let at = format!("{}{r}", column_name(c));
                // Styles come in pairs: normal and bold
                let bold = usize::from(row.bold);
                if let Some(number) = parse_number(cell, decimal) {
                    let format = match (number.decimals, number.grouped) {
                        (2, false) => 1,
                        (0, true) => 2,
                        (2, true) => 3,
                        _ => 0,
                    };
                    let style = format * 2 + bold;
                    let _ = write!(
                        sheet,
                        r#"<c r="{at}" s="{style}"><v>{}</v></c>"#,
                        number.plain
                    );
                } else {
                    let text = escape_xml_and_strip_ctrl(cell);
                    let _ = write!(
                        sheet,
                        r#"<c r="{at}" s="{bold}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c>"#
                    );
                }
            }
            sheet.push_str("</row>");
        }
        sheet.push_str("</sheetData></worksheet>");
        files.push((format!("xl/worksheets/sheet{n}.xml"), sheet));
    }

    let styles_id = sheets.len() + 1;
    let mut formats = String::new();
    // Built-in formats: General, 0.00, #,##0 and #,##0.00
    for format in [0, 2, 3, 4] {
        for font in [0, 1] {
            let _ = write!(
                formats,
                r#"<xf numFmtId="{format}" fontId="{font}" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyFont="1"/>"#
            );
        }
    }
    files.extend([
        (
            "[Content_Types].xml".to_string(),
            format!(
                r#"{HEAD}<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{TYPES}.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="{TYPES}.styles+xml"/>{types}</Types>"#
            ),
        ),
        (
            "_rels/.rels".to_string(),
            format!(
                r#"{HEAD}<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml".to_string(),
            format!(r#"{HEAD}<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheets>{names}</sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels".to_string(),
            format!(
                r#"{HEAD}<Relationships xmlns="{PACKAGE}/relationships">{links}<Relationship Id="rId{styles_id}" Type="{OFFICE}/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/styles.xml".to_string(),
            format!(
                r#"{HEAD}<styleSheet xmlns="{MAIN}"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="8">{formats}</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
            ),
        ),
    ]);

    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, content) in files {
        zip.start_file(name, options)?;
        zip.write_all(content.as_bytes())?;
    }
    let bytes = zip.finish()?.into_inner();
    crate::write_atomic(output, |file| Ok(file.write_all(&bytes)?))
}

/// Export a PDF to a Word document (`.docx`) with its text, its tables and page breaks.
/// Returns the number of pages exported.
pub fn export_to_docx(input: &Path, output: &Path) -> Result<usize> {
    let doc = Document::load(input)?;
    let title = document_title(input);
    let pages = doc.get_pages();
    let total = pages.len();

    let mut body = String::with_capacity(4096);
    body.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
"#,
    );

    // Document title paragraph
    let escaped_title = escape_xml_and_strip_ctrl(&title);
    let _ = writeln!(
        body,
        r#"    <w:p><w:pPr><w:spacing w:after="240"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="32"/></w:rPr><w:t xml:space="preserve">{escaped_title}</w:t></w:r></w:p>"#
    );

    for (page_num, page_id) in pages {
        if page_num > 1 {
            body.push_str("    <w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>\n");
        }
        let blocks = page_blocks(&page_layout(&doc, page_id)?);
        if blocks.is_empty() {
            docx_paragraph(&mut body, EMPTY_PAGE, false, 11.0);
        }
        for block in blocks {
            match block {
                Block::Line { text, bold, size } => docx_paragraph(&mut body, &text, bold, size),
                Block::Table(table) => docx_table(&mut body, &table),
            }
        }
    }

    body.push_str(
        r#"    <w:sectPr>
      <w:pgSz w:w="11906" w:h="16838"/>
      <w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>
    </w:sectPr>
  </w:body>
</w:document>
"#,
    );

    let file = std::fs::File::create(output)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("[Content_Types].xml", options)?;
    zip.write_all(CONTENT_TYPES_XML.as_bytes())?;

    zip.start_file("_rels/.rels", options)?;
    zip.write_all(ROOT_RELS_XML.as_bytes())?;

    zip.start_file("word/_rels/document.xml.rels", options)?;
    zip.write_all(DOCUMENT_RELS_XML.as_bytes())?;

    zip.start_file("word/document.xml", options)?;
    zip.write_all(body.as_bytes())?;

    zip.finish()?;
    Ok(total)
}
