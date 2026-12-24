use base64::{Engine as _, engine::general_purpose::STANDARD};
use pdf_core::{
    AccessibilityOptions, CompressOptions, CompressPreset, CropMargins, HeaderFooterConfig,
    NormalizedRect, add_header_footer_bates, add_redact_rect, burst_pdf, check_accessibility,
    compare_pdfs, compress_pdf, convert_to_pdfa, crop_pages, export_to_docx, export_to_html,
    export_to_markdown, export_to_pptx, export_to_xlsx, extract_text, fill_form_fields,
    images_to_pdf, insert_blank_page, insert_image_on_page, inspect_pdf, list_bookmarks,
    list_comments, list_form_fields, list_links, list_signatures, make_accessible, merge_pdfs,
    ocr_pdf, office_to_pdf, parse_page_ranges, preflight_audit, redact_text, render_page_png,
    sanitize_metadata, split_pdf, summarize_pdf,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, Read, Write};
use std::path::{Component, Path, PathBuf};

/// Maximum JSON-RPC request size (4 MiB) to defend against memory exhaustion over stdio.
const MAX_JSONRPC_LINE_BYTES: usize = 4 * 1024 * 1024;

/// Tools that never modify files on disk and remain permitted under `--read-only`.
const READ_ONLY_TOOLS: &[&str] = &[
    "pdf_inspect",
    "pdf_extract_text",
    "pdf_render_page",
    "pdf_bookmarks",
    "pdf_list_forms",
    "pdf_preflight",
    "pdf_compare",
    "pdf_summary",
    "pdf_comments",
    "pdf_links",
    "pdf_signatures",
    "pdf_check_accessibility",
];

/// Access-control policy for the opt-in stdio MCP server.
#[derive(Debug, Clone)]
pub struct McpSecurityPolicy {
    read_roots: Vec<PathBuf>,
    write_roots: Vec<PathBuf>,
    read_only: bool,
    max_file_bytes: u64,
}

impl McpSecurityPolicy {
    pub fn new(
        read_roots: Vec<PathBuf>,
        write_roots: Vec<PathBuf>,
        read_only: bool,
        max_file_mb: u64,
    ) -> Result<Self, String> {
        let canon_read = canonicalize_roots(read_roots, "--read-root")?;
        let canon_write = canonicalize_roots(write_roots, "--write-root")?;
        let max_file_bytes = max_file_mb.max(1).saturating_mul(1024 * 1024);
        Ok(Self {
            read_roots: canon_read,
            write_roots: canon_write,
            read_only,
            max_file_bytes,
        })
    }

    pub fn is_tool_allowed(&self, name: &str) -> bool {
        !self.read_only || READ_ONLY_TOOLS.contains(&name)
    }

    /// Validate and canonicalize an existing input file path against `--read-root` and `--max-file-mb`.
    pub fn check_read_path(&self, raw: &str) -> Result<PathBuf, String> {
        let p = Path::new(raw);
        let canon = std::fs::canonicalize(p)
            .map_err(|e| format!("Cannot access input '{}': {e}", p.display()))?;
        if !canon.is_file() {
            return Err(format!("Input path is not a regular file: {}", p.display()));
        }
        if !self.read_roots.is_empty() && !self.read_roots.iter().any(|r| canon.starts_with(r)) {
            return Err(format!(
                "Access denied: '{}' is outside allowed --read-root directories",
                p.display()
            ));
        }
        let meta = std::fs::metadata(&canon)
            .map_err(|e| format!("Failed to inspect '{}': {e}", canon.display()))?;
        if meta.len() > self.max_file_bytes {
            return Err(format!(
                "File '{}' ({} bytes) exceeds --max-file-mb limit ({} bytes)",
                p.display(),
                meta.len(),
                self.max_file_bytes
            ));
        }
        Ok(canon)
    }

    /// Validate an output file path against `--write-root` (blocking `..` and symlink escapes).
    pub fn check_write_file(&self, raw: &str) -> Result<PathBuf, String> {
        if self.read_only {
            return Err("Access denied: server is running in --read-only mode".to_string());
        }
        let p = PathBuf::from(raw);
        if p.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(format!(
                "Access denied: parent traversal ('..') is forbidden in output path '{}'",
                p.display()
            ));
        }
        if self.write_roots.is_empty() {
            return Ok(p);
        }
        let parent = p
            .parent()
            .filter(|par| !par.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let file_name = p
            .file_name()
            .ok_or_else(|| format!("Invalid output file path '{}'", p.display()))?;
        let canon_parent = std::fs::canonicalize(parent).map_err(|e| {
            format!(
                "Output directory '{}' must exist when --write-root is active: {e}",
                parent.display()
            )
        })?;
        let resolved = canon_parent.join(file_name);
        if let Ok(meta) = std::fs::symlink_metadata(&resolved)
            && meta.file_type().is_symlink()
        {
            return Err(format!(
                "Access denied: refusing to overwrite symlink '{}'",
                p.display()
            ));
        }
        if !self.write_roots.iter().any(|r| resolved.starts_with(r)) {
            return Err(format!(
                "Access denied: '{}' is outside allowed --write-root directories",
                p.display()
            ));
        }
        Ok(resolved)
    }

    /// Validate an output directory path (used by `pdf_burst`) against `--write-root`.
    pub fn check_write_dir(&self, raw: &str) -> Result<PathBuf, String> {
        if self.read_only {
            return Err("Access denied: server is running in --read-only mode".to_string());
        }
        let p = PathBuf::from(raw);
        if p.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(format!(
                "Access denied: parent traversal ('..') is forbidden in output directory '{}'",
                p.display()
            ));
        }
        if self.write_roots.is_empty() {
            return Ok(p);
        }
        let resolved = if p.exists() {
            std::fs::canonicalize(&p)
                .map_err(|e| format!("Cannot access output directory '{}': {e}", p.display()))?
        } else {
            let parent = p
                .parent()
                .filter(|par| !par.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            let leaf = p
                .file_name()
                .ok_or_else(|| format!("Invalid output directory '{}'", p.display()))?;
            let canon_parent = std::fs::canonicalize(parent).map_err(|e| {
                format!(
                    "Parent of output directory '{}' must exist when --write-root is active: {e}",
                    p.display()
                )
            })?;
            canon_parent.join(leaf)
        };
        if !self.write_roots.iter().any(|r| resolved.starts_with(r)) {
            return Err(format!(
                "Access denied: '{}' is outside allowed --write-root directories",
                p.display()
            ));
        }
        Ok(resolved)
    }
}

fn canonicalize_roots(roots: Vec<PathBuf>, flag: &str) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::with_capacity(roots.len());
    for root in roots {
        let canon = std::fs::canonicalize(&root)
            .map_err(|e| format!("Invalid {flag} '{}': {e}", root.display()))?;
        if !canon.is_dir() {
            return Err(format!("{flag} '{}' is not a directory", root.display()));
        }
        out.push(canon);
    }
    Ok(out)
}

/// Read a single newline-delimited frame without ever buffering more than `max_bytes + 1` bytes in RAM.
/// Returns `Ok(None)` on EOF, `Ok(Some(true))` for a valid frame stored in `buf`, or `Ok(Some(false))`
/// when an oversized line was cleanly drained and discarded.
fn read_bounded_line(
    reader: &mut impl BufRead,
    max_bytes: usize,
    buf: &mut Vec<u8>,
) -> io::Result<Option<bool>> {
    buf.clear();
    let limit = (max_bytes + 1) as u64;
    let n = reader.take(limit).read_until(b'\n', buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > max_bytes {
        let ends_with_nl = buf.ends_with(b"\n");
        buf.clear();
        if !ends_with_nl {
            // Drain remaining bytes until '\n' or EOF in fixed-size chunks
            let mut discard = Vec::with_capacity(8192);
            loop {
                discard.clear();
                let drained = reader.take(8192).read_until(b'\n', &mut discard)?;
                if drained == 0 || discard.ends_with(b"\n") {
                    break;
                }
            }
        }
        return Ok(Some(false));
    }
    Ok(Some(true))
}

/// Lightweight, zero-overhead JSON-RPC 2.0 Model Context Protocol (MCP) server over stdio.
/// Lets AI coding agents (Claude, Codex, Cursor, Antigravity) inspect, read, render, merge,
/// split, burst, compress, export, compare, audit, and transform local PDFs natively offline.
pub fn serve_stdio(policy: &McpSecurityPolicy) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut raw_buf = Vec::with_capacity(4096);

    while let Some(within_limit) =
        read_bounded_line(&mut reader, MAX_JSONRPC_LINE_BYTES, &mut raw_buf)?
    {
        if !within_limit {
            continue;
        }
        let Ok(line) = std::str::from_utf8(&raw_buf) else {
            continue;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");

        // JSON-RPC notifications have no "id" and must not receive a response
        let Some(req_id) = id else {
            continue;
        };

        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "quinti",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            }),
            "ping" => json!({ "jsonrpc": "2.0", "id": req_id, "result": {} }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": { "tools": filtered_tool_definitions(policy) }
            }),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(Value::Null);
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match dispatch_tool(name, &args, policy) {
                    Ok(content) => json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": { "content": content }
                    }),
                    Err(err) => json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": {
                            "isError": true,
                            "content": [{ "type": "text", "text": err }]
                        }
                    }),
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        };

        serde_json::to_writer(&mut out, &response)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }

    Ok(())
}

fn filtered_tool_definitions(policy: &McpSecurityPolicy) -> Value {
    let defs = tool_definitions();
    if !policy.read_only {
        return defs;
    }
    let filtered: Vec<Value> = defs
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|tool| {
            tool.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| policy.is_tool_allowed(n))
        })
        .collect();
    Value::Array(filtered)
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "pdf_inspect",
            "description": "Inspect metadata, page count, dimensions, and encryption status of a local PDF.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        },
        {
            "name": "pdf_extract_text",
            "description": "Extract text from all or specific pages (e.g. '1-3, 5') of a local PDF.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "pages": { "type": "string", "description": "Optional page range like '1-3, 5'" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "pdf_render_page",
            "description": "Render a specific 1-based PDF page to a base64 PNG image for visual inspection.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "page": { "type": "integer", "minimum": 1 },
                    "scale": { "type": "number", "default": 1.25 }
                },
                "required": ["path", "page"]
            }
        },
        {
            "name": "pdf_merge",
            "description": "Merge multiple PDF files into one output PDF.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "inputs": { "type": "array", "items": { "type": "string" } },
                    "output": { "type": "string" }
                },
                "required": ["inputs", "output"]
            }
        },
        {
            "name": "pdf_split",
            "description": "Extract selected pages (e.g. '1-3, 5') from a PDF into a new PDF.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "pages": { "type": "string" },
                    "output": { "type": "string" }
                },
                "required": ["input", "pages", "output"]
            }
        },
        {
            "name": "pdf_burst",
            "description": "Split a PDF into consecutive chunk PDFs of N pages each.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "pages_per_chunk": { "type": "integer", "minimum": 1, "default": 1 },
                    "output_dir": { "type": "string" }
                },
                "required": ["input", "output_dir"]
            }
        },
        {
            "name": "pdf_compress",
            "description": "Compress a PDF using light, balanced, or extreme image/stream compression.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" },
                    "preset": { "type": "string", "enum": ["light", "balanced", "extreme"], "default": "balanced" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_from_images",
            "description": "Combine PNG/JPEG/WebP images into a single multi-page PDF.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "images": { "type": "array", "items": { "type": "string" } },
                    "output": { "type": "string" }
                },
                "required": ["images", "output"]
            }
        },
        {
            "name": "pdf_export_docx",
            "description": "Export a PDF to a valid Office Open XML (.docx) Word document offline.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_export_md",
            "description": "Export a PDF to clean Markdown (.md) with page headings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_export_html",
            "description": "Export a PDF to a standalone responsive HTML5 document.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_preflight",
            "description": "Run a print & archival preflight audit checking fonts, image resolution, metadata, encryption, and page size consistency.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        },
        {
            "name": "pdf_bookmarks",
            "description": "List document bookmarks / outlines with page numbers and hierarchy depth.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        },
        {
            "name": "pdf_list_forms",
            "description": "List interactive AcroForm fields, their types, values, and read-only status.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        },
        {
            "name": "pdf_fill_forms",
            "description": "Fill AcroForm fields by name/value map and set /NeedAppearances true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "values": { "type": "object", "additionalProperties": { "type": "string" } },
                    "output": { "type": "string" }
                },
                "required": ["input", "values", "output"]
            }
        },
        {
            "name": "pdf_crop",
            "description": "Crop page margins (0.0..=0.4 fractions) via PDF /CropBox.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "top": { "type": "number", "default": 0.05 },
                    "bottom": { "type": "number", "default": 0.05 },
                    "left": { "type": "number", "default": 0.05 },
                    "right": { "type": "number", "default": 0.05 },
                    "pages": { "type": "string" },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_bates",
            "description": "Add headers, footers, page numbers, and sequential Bates numbering.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "header": { "type": "string" },
                    "footer": { "type": "string" },
                    "page_numbers": { "type": "boolean", "default": true },
                    "prefix": { "type": "string" },
                    "start": { "type": "integer", "default": 1 },
                    "font_size": { "type": "number", "default": 9.0 },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_redact",
            "description": "Permanently remove content from a PDF. With 'texts', removes every occurrence in the whole document (ignoring case and accents), including bookmarks, properties and form values. With 'page' and 'rect', removes what is under an area. The report lists pages without text, which were NOT searched: run pdf_ocr first for those.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" },
                    "texts": { "type": "array", "items": { "type": "string", "minLength": 2 } },
                    "page": { "type": "integer", "minimum": 1 },
                    "rect": {
                        "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4,
                        "description": "x, y, width, height from the top left corner, as fractions of the page (0 to 1)"
                    }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_ocr",
            "description": "Add searchable text to scanned pages and to images inside pages with text. Offline, using the recognizer built into Windows.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" },
                    "language": { "type": "string", "default": "es" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_export_xlsx",
            "description": "Export the tables of a PDF to an Excel workbook, one sheet per table.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_comments",
            "description": "List the comments of a PDF with their author, date, page and replies.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "pdf_links",
            "description": "List the links of each page: web addresses and pages of the document.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "pdf_signatures",
            "description": "Check the digital signatures of a PDF: who signed, when, whether the signed content is unchanged and whether Windows trusts the issuer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "pdf_check_accessibility",
            "description": "Tell what a PDF lacks to be read aloud by a screen reader: structure, title, language, and pictures without a description.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "pdf_make_accessible",
            "description": "Prepare a PDF for screen readers: structure, title, language and picture descriptions, given in the order of pdf_check_accessibility.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" },
                    "title": { "type": "string" },
                    "language": { "type": "string", "default": "es" },
                    "descriptions": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["input", "output", "title"]
            }
        },
        {
            "name": "pdf_convert_pdfa",
            "description": "Convert a PDF to PDF/A-2b for long-term archiving. The report lists what had to be removed and the pages that became an image. Digital signatures are lost.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_export_pptx",
            "description": "Export a PDF to a PowerPoint presentation with editable text.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_from_office",
            "description": "Convert a Word (.docx), Excel (.xlsx) or PowerPoint (.pptx) file into a PDF.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_sanitize",
            "description": "Strip hidden /Info dictionary and XMP /Metadata streams for privacy hygiene.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_compare",
            "description": "Visually and textually compare two PDFs on a 1-based page, returning metrics and a diff image.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "a": { "type": "string" },
                    "b": { "type": "string" },
                    "page": { "type": "integer", "minimum": 1, "default": 1 }
                },
                "required": ["a", "b"]
            }
        },
        {
            "name": "pdf_summary",
            "description": "Generate an offline extractive summary with word count, reading time, and key points.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "max_points": { "type": "integer", "default": 5 }
                },
                "required": ["path"]
            }
        },
        {
            "name": "pdf_insert_blank",
            "description": "Insert a blank A4 page after the given 1-based page number (0 inserts at start).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "after": { "type": "integer", "minimum": 0, "default": 0 },
                    "output": { "type": "string" }
                },
                "required": ["input", "output"]
            }
        },
        {
            "name": "pdf_insert_image",
            "description": "Insert a PNG/JPEG/WebP image onto a PDF page at normalized coordinates (0..1).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "page": { "type": "integer", "minimum": 1, "default": 1 },
                    "image": { "type": "string" },
                    "x": { "type": "number", "default": 0.1 },
                    "y": { "type": "number", "default": 0.1 },
                    "width": { "type": "number", "default": 0.35 },
                    "height": { "type": "number", "default": 0.25 },
                    "output": { "type": "string" }
                },
                "required": ["input", "image", "output"]
            }
        }
    ])
}

fn dispatch_tool(name: &str, args: &Value, policy: &McpSecurityPolicy) -> Result<Value, String> {
    if !policy.is_tool_allowed(name) {
        return Err(format!(
            "Access denied: tool '{name}' is disabled in --read-only mode"
        ));
    }

    let get_str = |key: &str| -> Result<String, String> {
        args.get(key)
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .ok_or_else(|| format!("Missing required string argument '{key}'"))
    };

    match name {
        "pdf_inspect" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let meta = inspect_pdf(&path).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&meta).unwrap() }]))
        }
        "pdf_extract_text" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let pages = match args.get("pages").and_then(Value::as_str) {
                Some(spec) if !spec.trim().is_empty() => {
                    let meta = inspect_pdf(&path).map_err(|e| e.to_string())?;
                    Some(parse_page_ranges(spec, meta.page_count).map_err(|e| e.to_string())?)
                }
                _ => None,
            };
            let text = extract_text(&path, pages.as_deref()).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": text }]))
        }
        "pdf_render_page" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let page = args
                .get("page")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing required integer argument 'page'".to_string())?
                as u32;
            let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(1.25) as f32;
            let rendered = render_page_png(&path, page, scale).map_err(|e| e.to_string())?;
            Ok(json!([{
                "type": "image",
                "data": STANDARD.encode(&rendered.png_bytes),
                "mimeType": "image/png"
            }]))
        }
        "pdf_merge" => {
            let raw_inputs = args
                .get("inputs")
                .and_then(Value::as_array)
                .ok_or_else(|| "Missing array argument 'inputs'".to_string())?;
            let mut inputs = Vec::with_capacity(raw_inputs.len());
            for item in raw_inputs {
                let s = item
                    .as_str()
                    .ok_or_else(|| "Every entry in 'inputs' must be a string path".to_string())?;
                inputs.push(policy.check_read_path(s)?);
            }
            let output = policy.check_write_file(&get_str("output")?)?;
            let count = merge_pdfs(&inputs, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Merged {count} pages into {}", output.display()) }]),
            )
        }
        "pdf_split" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let pages = get_str("pages")?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let count = split_pdf(&input, &pages, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Extracted {count} pages into {}", output.display()) }]),
            )
        }
        "pdf_burst" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let pages_per_chunk = args
                .get("pages_per_chunk")
                .and_then(Value::as_u64)
                .unwrap_or(1) as u32;
            let output_dir = policy.check_write_dir(&get_str("output_dir")?)?;
            let parts =
                burst_pdf(&input, pages_per_chunk, &output_dir).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&parts).unwrap() }]))
        }
        "pdf_compress" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let preset = match args
                .get("preset")
                .and_then(Value::as_str)
                .unwrap_or("balanced")
            {
                "light" => CompressPreset::Light,
                "extreme" => CompressPreset::Extreme,
                _ => CompressPreset::Balanced,
            };
            let report = compress_pdf(&input, CompressOptions::from_preset(preset), &output)
                .map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&report).unwrap() }]))
        }
        "pdf_from_images" => {
            let raw_images = args
                .get("images")
                .and_then(Value::as_array)
                .ok_or_else(|| "Missing array argument 'images'".to_string())?;
            let mut images = Vec::with_capacity(raw_images.len());
            for item in raw_images {
                let s = item
                    .as_str()
                    .ok_or_else(|| "Every entry in 'images' must be a string path".to_string())?;
                images.push(policy.check_read_path(s)?);
            }
            let output = policy.check_write_file(&get_str("output")?)?;
            let count = images_to_pdf(&images, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Created {count}-page PDF at {}", output.display()) }]),
            )
        }
        "pdf_export_docx" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let pages = export_to_docx(&input, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Exported {pages} pages to DOCX at {}", output.display()) }]),
            )
        }
        "pdf_export_md" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let pages = export_to_markdown(&input, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Exported {pages} pages to Markdown at {}", output.display()) }]),
            )
        }
        "pdf_export_html" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let pages = export_to_html(&input, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Exported {pages} pages to HTML at {}", output.display()) }]),
            )
        }
        "pdf_preflight" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let report = preflight_audit(&path).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&report).unwrap() }]))
        }
        "pdf_bookmarks" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let items = list_bookmarks(&path).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&items).unwrap() }]))
        }
        "pdf_list_forms" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let fields = list_form_fields(&path).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&fields).unwrap() }]))
        }
        "pdf_fill_forms" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let obj = args
                .get("values")
                .and_then(Value::as_object)
                .ok_or_else(|| "Missing object argument 'values'".to_string())?;
            let mut map = HashMap::new();
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    map.insert(k.clone(), s.to_string());
                } else {
                    map.insert(k.clone(), v.to_string());
                }
            }
            let updated = fill_form_fields(&input, &map, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Updated {updated} form field(s) into {}", output.display()) }]),
            )
        }
        "pdf_crop" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let margins = CropMargins {
                top: args.get("top").and_then(Value::as_f64).unwrap_or(0.05) as f32,
                bottom: args.get("bottom").and_then(Value::as_f64).unwrap_or(0.05) as f32,
                left: args.get("left").and_then(Value::as_f64).unwrap_or(0.05) as f32,
                right: args.get("right").and_then(Value::as_f64).unwrap_or(0.05) as f32,
            };
            let pages = match args.get("pages").and_then(Value::as_str) {
                Some(spec) if !spec.trim().is_empty() => {
                    let meta = inspect_pdf(&input).map_err(|e| e.to_string())?;
                    Some(parse_page_ranges(spec, meta.page_count).map_err(|e| e.to_string())?)
                }
                _ => None,
            };
            let cropped = crop_pages(&input, margins, pages.as_deref(), &output)
                .map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Cropped {cropped} page(s) into {}", output.display()) }]),
            )
        }
        "pdf_bates" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let cfg = HeaderFooterConfig {
                header_text: args
                    .get("header")
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
                footer_text: args
                    .get("footer")
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
                page_label: None,
                include_page_numbers: args
                    .get("page_numbers")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                bates_prefix: args
                    .get("prefix")
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
                bates_start: args.get("start").and_then(Value::as_u64).unwrap_or(1) as u32,
                font_size: args.get("font_size").and_then(Value::as_f64).unwrap_or(9.0) as f32,
            };
            let count =
                add_header_footer_bates(&input, &cfg, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Applied headers/footers/Bates to {count} page(s) -> {}", output.display()) }]),
            )
        }
        "pdf_redact" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let texts = args.get("texts").and_then(Value::as_array);
            let rect = args.get("rect").and_then(Value::as_array);
            let report = match (texts, rect) {
                (Some(texts), None) => {
                    let texts = texts
                        .iter()
                        .map(|t| t.as_str().map(ToString::to_string))
                        .collect::<Option<Vec<String>>>()
                        .ok_or_else(|| "Every entry in 'texts' must be a string".to_string())?;
                    let report = redact_text(&input, &texts, &output).map_err(|e| e.to_string())?;
                    serde_json::to_string_pretty(&report).unwrap()
                }
                (None, Some(rect)) => {
                    let page = args
                        .get("page")
                        .and_then(Value::as_u64)
                        .and_then(|p| u32::try_from(p).ok())
                        .ok_or_else(|| "Missing integer argument 'page'".to_string())?;
                    let n: Vec<f32> = rect
                        .iter()
                        .filter_map(Value::as_f64)
                        .map(|v| v as f32)
                        .collect();
                    let [x, y, width, height] = n[..] else {
                        return Err("'rect' must have four numbers".to_string());
                    };
                    let area = NormalizedRect {
                        x,
                        y,
                        width,
                        height,
                    };
                    add_redact_rect(&input, page, area, &output).map_err(|e| e.to_string())?;
                    format!("Redacted an area of page {page} at {}", output.display())
                }
                _ => return Err("Give either 'texts' or 'page' and 'rect'".to_string()),
            };
            Ok(json!([{ "type": "text", "text": report }]))
        }
        "pdf_ocr" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let language = args.get("language").and_then(Value::as_str).unwrap_or("es");
            let report = ocr_pdf(&input, language, &output).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&report).unwrap() }]))
        }
        "pdf_export_xlsx" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let report = export_to_xlsx(&input, &output).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&report).unwrap() }]))
        }
        "pdf_comments" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let found = list_comments(&path).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&found).unwrap() }]))
        }
        "pdf_links" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let found = list_links(&path).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&found).unwrap() }]))
        }
        "pdf_signatures" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let found = list_signatures(&path).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&found).unwrap() }]))
        }
        "pdf_check_accessibility" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let found = check_accessibility(&path).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&found).unwrap() }]))
        }
        "pdf_make_accessible" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let texts = args.get("descriptions").and_then(Value::as_array);
            let options = AccessibilityOptions {
                title: get_str("title")?,
                language: args
                    .get("language")
                    .and_then(Value::as_str)
                    .unwrap_or("es")
                    .to_string(),
                descriptions: texts
                    .into_iter()
                    .flatten()
                    .map(|t| t.as_str().unwrap_or_default().to_string())
                    .collect(),
            };
            make_accessible(&input, &options, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Prepared for screen readers -> {}", output.display()) }]),
            )
        }
        "pdf_convert_pdfa" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let report = convert_to_pdfa(&input, &output).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&report).unwrap() }]))
        }
        "pdf_export_pptx" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let slides = export_to_pptx(&input, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Exported {slides} slide(s) -> {}", output.display()) }]),
            )
        }
        "pdf_from_office" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let pages = office_to_pdf(&input, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Converted into {pages} page(s) -> {}", output.display()) }]),
            )
        }
        "pdf_sanitize" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let stripped = sanitize_metadata(&input, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Stripped {stripped} metadata object(s) -> {}", output.display()) }]),
            )
        }
        "pdf_compare" => {
            let a = policy.check_read_path(&get_str("a")?)?;
            let b = policy.check_read_path(&get_str("b")?)?;
            let page = args.get("page").and_then(Value::as_u64).unwrap_or(1) as u32;
            let report = compare_pdfs(&a, &b, page).map_err(|e| e.to_string())?;
            let meta = json!({
                "page_number": report.page_number,
                "pages_a": report.pages_a,
                "pages_b": report.pages_b,
                "diff_pixel_percent": report.diff_pixel_percent,
                "added_lines": report.added_lines,
                "removed_lines": report.removed_lines
            });
            Ok(json!([
                { "type": "text", "text": serde_json::to_string_pretty(&meta).unwrap() },
                {
                    "type": "image",
                    "data": STANDARD.encode(&report.diff_png_bytes),
                    "mimeType": "image/png"
                }
            ]))
        }
        "pdf_summary" => {
            let path = policy.check_read_path(&get_str("path")?)?;
            let max_points = args.get("max_points").and_then(Value::as_u64).unwrap_or(5) as usize;
            let summary = summarize_pdf(&path, max_points).map_err(|e| e.to_string())?;
            Ok(json!([{ "type": "text", "text": serde_json::to_string_pretty(&summary).unwrap() }]))
        }
        "pdf_insert_blank" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let after = args.get("after").and_then(Value::as_u64).unwrap_or(0) as u32;
            let output = policy.check_write_file(&get_str("output")?)?;
            let total = insert_blank_page(&input, after, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Inserted blank page after page {after} (now {total} pages) -> {}", output.display()) }]),
            )
        }
        "pdf_insert_image" => {
            let input = policy.check_read_path(&get_str("input")?)?;
            let image = policy.check_read_path(&get_str("image")?)?;
            let output = policy.check_write_file(&get_str("output")?)?;
            let page = args.get("page").and_then(Value::as_u64).unwrap_or(1) as u32;
            let rect = NormalizedRect {
                x: args.get("x").and_then(Value::as_f64).unwrap_or(0.1) as f32,
                y: args.get("y").and_then(Value::as_f64).unwrap_or(0.1) as f32,
                width: args.get("width").and_then(Value::as_f64).unwrap_or(0.35) as f32,
                height: args.get("height").and_then(Value::as_f64).unwrap_or(0.25) as f32,
            };
            insert_image_on_page(&input, page, &image, rect, &output).map_err(|e| e.to_string())?;
            Ok(
                json!([{ "type": "text", "text": format!("Inserted image on page {page} -> {}", output.display()) }]),
            )
        }
        _ => Err(format!("Unknown tool: {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdf_core::create_sample_pdf;

    #[test]
    fn mcp_security_policy_blocks_escape_and_read_only_writes() {
        let base = std::env::temp_dir().join(format!("quinti-sec-{}", std::process::id()));
        let allowed = base.join("allowed");
        let outside = base.join("outside");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let inside_pdf = allowed.join("ok.pdf");
        let outside_pdf = outside.join("secret.pdf");
        create_sample_pdf(&inside_pdf, 1).unwrap();
        create_sample_pdf(&outside_pdf, 1).unwrap();

        let policy =
            McpSecurityPolicy::new(vec![allowed.clone()], vec![allowed.clone()], false, 10)
                .unwrap();

        // Inside root succeeds
        assert!(policy.check_read_path(inside_pdf.to_str().unwrap()).is_ok());
        // Outside root is blocked
        let err = policy
            .check_read_path(outside_pdf.to_str().unwrap())
            .unwrap_err();
        assert!(err.contains("Access denied"));

        // Parent traversal in write path is blocked
        let traversal = allowed.join("..").join("outside").join("evil.pdf");
        assert!(
            policy
                .check_write_file(traversal.to_str().unwrap())
                .is_err()
        );

        // Outside write path is blocked
        assert!(
            policy
                .check_write_file(outside.join("out.pdf").to_str().unwrap())
                .is_err()
        );
        // Inside write path succeeds
        assert!(
            policy
                .check_write_file(allowed.join("out.pdf").to_str().unwrap())
                .is_ok()
        );

        // Read-only mode hides and blocks mutating tools
        let ro = McpSecurityPolicy::new(vec![allowed.clone()], vec![], true, 10).unwrap();
        let ro_tools = filtered_tool_definitions(&ro);
        assert_eq!(ro_tools.as_array().unwrap().len(), READ_ONLY_TOOLS.len());
        let ro_err = dispatch_tool(
            "pdf_merge",
            &json!({ "inputs": [], "output": "x.pdf" }),
            &ro,
        )
        .unwrap_err();
        assert!(ro_err.contains("--read-only"));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn mcp_bounded_line_reader_discards_oversized_frames_safely() {
        let stream = b"{\"ok\":1}\n0123456789ABCDEF0123456789ABCDEF\n{\"ok\":2}\n";
        let mut cursor = io::Cursor::new(&stream[..]);
        let mut buf = Vec::new();

        assert_eq!(
            read_bounded_line(&mut cursor, 16, &mut buf).unwrap(),
            Some(true)
        );
        assert_eq!(std::str::from_utf8(&buf).unwrap().trim(), "{\"ok\":1}");

        // Second line is 33 bytes (> 16) — must be cleanly drained without exceeding cap
        assert_eq!(
            read_bounded_line(&mut cursor, 16, &mut buf).unwrap(),
            Some(false)
        );
        assert!(buf.is_empty());

        // Subsequent normal frame still reads cleanly
        assert_eq!(
            read_bounded_line(&mut cursor, 16, &mut buf).unwrap(),
            Some(true)
        );
        assert_eq!(std::str::from_utf8(&buf).unwrap().trim(), "{\"ok\":2}");

        assert_eq!(read_bounded_line(&mut cursor, 16, &mut buf).unwrap(), None);
    }
}
