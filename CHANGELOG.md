# Changelog

All notable changes to Quinti are documented in this file.

## 1.2.1

### New in 1.2.1
- **Print window of its own**: printer, copies, paper, pages, size, direction, one, two or four pages per side, color and both sides, with a preview that is laid out by the same code that prints. Pages come out at their real size, and smaller only when they do not fit on the paper. The options of the printer itself (tray, quality) are one click away.
- The command palette can be used with the arrows and Enter.

### Fixed in 1.2.1
- Printing a second time could print the window of Quinti instead of the document.
- "Insert image", "Compare", "Clean hidden metadata" and "Extract all text" did nothing when opened from "All tools".
- Templates lost their accents. They also ask where to be saved: before, a new invoice replaced the last one.
- Only the languages that are complete are offered: Spanish and English. About thirty messages were still in English.
- The command palette and other fields take the cursor each time they are opened, not just the first time.
- With many tabs, the one that is opened comes into view.
- The message of a tool no longer stays when another one is opened.
- F5 and the browser menu could reload the window and lose the work.
- In narrow windows the tabs keep their room and no button is cut.
- A page number that does not exist is no longer left written in the page box.
- The page no longer opens under the floating bar of tools when it almost fits.

## 1.2.0

### New in 1.2.0
- **Digital signatures** with a certificate, from a `.pfx`/`.p12` file or installed in Windows (PAdES, without time stamp), and a check of the signatures of others: whether the content changed and whether Windows trusts the issuer.
- **Comments panel**: read, answer, edit and delete the comments of a document.
- **Links** can be clicked, both to web addresses and to other pages.
- **Printing** goes through the system dialog and prints the document, not the window.
- **Create forms**: text, checkboxes, options and drop-down lists, and remove fields.
- **Whole paragraphs** can be edited, and their text flows into new lines.
- **Two pages** side by side, with or without a cover.
- **Excel and PowerPoint files** open as PDF; PDF **exports to PowerPoint** with editable text.
- **PDF/A-2b** conversion for long-term archiving, checked with veraPDF.
- **Accessibility**: structure, title, language and picture descriptions for screen readers.
- **OCR** reads small letters several times and keeps the reading that repeats the most.
- **Installer** with the look of Quinti. Opening the installer of a newer version closes the app, updates it and opens it again without questions.
- The app can look for a new version, only when asked to.
- CLI: `comments`, `links`, `signatures`, `certificates`, `sign-digital`, `archive`, `check-accessibility`, `make-accessible`, `export-pptx`, `from-office`. MCP: eight more tools.

### Fixed in 1.2.0
- Quitting with unsaved changes no longer loses them: they are offered the next time, and saved where the original was.
- Closing a tab with unsaved changes asks first.
- "Save" on a converted Word file asks where to save it, instead of saving it in a temporary folder.
- Signs such as `…`, `Œ`, `Š` or `‰` were written as `?`.

### New
- **Find and redact** text in the whole document, in the app, CLI (`redact`) and MCP (`pdf_redact`). Only the matching letters and image pixels are removed; the rest of the line stays.
- **OCR** of scanned pages with the engine built into Windows: `ocr`, `pdf_ocr` and the app. On pages that also have text, only their images are read. Low resolution images are enlarged first, which finds many more words.
- **Excel export** with tables as cells and numbers (`export-xlsx`, `pdf_export_xlsx`); Word export now keeps tables.
- Merging keeps bookmarks and form fields.
- The app, templates and sample document are in Spanish by default.
- The project is now called **Quinti** (from *q'inti*, hummingbird in Quechua), with a new logo. The command is `quinti`. Stamps no longer carry the product name.
- Page numbers read "Página N de M"; the text can be changed with `page_label`.

### App fixes
- **Pages scroll continuously**, one below the other, instead of jumping at the edge of each page. Zoom keeps your place, and text can be selected on any visible page.
- Going back to a tab returns to the page, position and zoom you left.
- "Open with Quinti" works when the app is already open or waiting in the tray.
- "Fit width" and "Fit page" use the whole window.
- An edit that finishes after you move to another tab is applied to the document it was started on.
- "All tools" and the command palette act on the document you were looking at, not on the last one opened.
- Editing no longer rebuilds the document view, which repeated the last tool and could crash the window.
- The tab shows when a document has unsaved changes.
- `cargo tauri build` finds the interface folder.

### Redaction fixes
- **All fragments of a line are removed**: only the first operator of a merged text line was deleted; the rest stayed extractable under the box.
- **Form XObjects are redacted**: text and images drawn through (nested) forms were only covered.
- **No leftovers in the file**: image data, superseded content streams, form field values (`/V`, XFA), pop-ups, page thumbnails and `/ActualText`-style copies are deleted, even when resource dictionaries are shared between pages.
- **Fails closed**: if the page cannot be analysed an error is returned instead of drawing a box over intact content.
- **Correct placement** of the box on rotated or cropped pages.

### Other fixes
- Merging PDFs no longer loses page size, rotation, crop or fonts stored in the page tree, nor overwrites the first objects of the first file.
- Splitting, reordering and inserting pages keep inherited rotation and crop.
- Accented text is written correctly in added text, stamps, watermarks, headers, notes, properties, form fields and opened Word files.
- Text, highlights, ink, notes, stamps, signatures, images and crop margins land where they were placed on rotated or cropped pages.
- Checkboxes and radio buttons use the state names defined by the form.
- Compression leaves CMYK and custom `/Decode` images untouched and writes its output atomically.
- Adding or editing text, inserting images or numbering pages no longer discards resources inherited from the page tree.
- Deleting an image also deletes its data.
- `Cargo.lock` is committed and CI runs on every push and pull request.

## 1.1.3

### Direct PDF Text Selection, Open Word (.docx) Files, Resizable Sidebars & UI Polish
- **Direct On-Page Text Selection**: Added a transparent 1:1 aligned `.pdf-text-layer` over every rendered PDF page in Select mode, sorted in natural reading order so users can highlight, double-click, `Ctrl+C` copy, and `Ctrl+A` select text directly on the page (and across all inspector panels).
- **Open Word (`.docx`) Documents Directly Offline**: Pure-Rust `pdf_core::docx_to_pdf` reads `word/document.xml` in memory (capped at 16 MiB, zero disk extraction) and converts Word files into multi-page selectable PDFs via File Open (`Ctrl+O`), CLI arguments, or drag-and-drop.
- **Draggable Resizable Sidebars**: Left and right sidebars across Home Dashboard and Document Studio can be smoothly dragged wider/narrower (persisted in `localStorage`, double-click divider to reset) with full word-wrapping in Extracted Text.
- **Exact `±10%` `Ctrl+Scroll` Zoom**: Calibrated discrete mouse-wheel `Ctrl+Scroll`, `Ctrl+=`/`Ctrl+-`, and right-rail buttons to exact `10%` steps (`30%–400%`) while preserving smooth proportional touchpad pinch-to-zoom.
- **Flagship UI Polish**: Fixed responsive Home grid at 125% Windows DPI, removed promotional copy from app chrome, and compacted the top bar language switcher.

## 1.1.2

### Security Patch & Hardening Release (0 CVEs across 615 locked crates)
- **Dependency Security Patches (`0 CVEs` verified via OSV.dev / RustSec)**:
  - Upgraded `zip` `2.6.1` → `9.9.0` (eliminates `CVE-2026-115905`, `CVE-2026-115909`, `CVE-2026-115906`, `RUSTSEC-2026-0367/0368/0369`).
  - Upgraded `base64` `0.22` → `0.23`.
- **True Content-Stream Redaction (`crates/pdf-core/src/annotate.rs`)**:
  - Upgraded `add_redact_rect` from visual-only masking to permanent forensic redaction: strips every underlying text (`Tj`/`TJ`/`'`/`"`) and embedded image (`Do`) operator whose bounding box intersects the redaction rectangle, removes overlapping `/Annots` annotations, and burns the opaque black box on top — verified by regression test confirming zero extractable secret leakage.
- **Hardened MCP Stdio Server (`apps/cli/src/mcp.rs`)**:
  - Blocked overwriting pre-existing symlinks inside `--write-root` in `check_write_file`.
  - Replaced unbounded `stdin.lock().lines()` with a fixed-budget `read_bounded_line` reader (`MAX_JSONRPC_LINE_BYTES = 4 MiB`) that drains oversized frames without unbounded memory allocation.
- **Atomic Saves & Key Scrubbing (`crates/pdf-core`)**:
  - Switched all `pdf-core` PDF mutations to atomic write-temp-and-rename (`save_doc_atomic`), preventing source corruption on interrupted or in-place saves.
  - Explicitly scrubbed stack 256-bit `file_key` buffers immediately after AES-256 PDF encryption.

## 1.1.1

### Acrobat Shortcuts, PowerPoint Slide Navigation, Presentation Mode & Binary Minimization
- **Full Acrobat & PowerPoint Slide Navigation**:
  - `ArrowDown` / `Enter` / `Space` scroll down smoothly and automatically flip to the next slide/page at the bottom edge (or immediately on full-viewport 16:9 PowerPoint slides); `ArrowUp` / `Shift+Space` flip back at the top edge.
  - `ArrowRight` / `PageDown` / `N` / `J` and `ArrowLeft` / `PageUp` / `P` / `K` flip slides/pages immediately; `Home` / `End` jump to first/last page.
  - Mouse wheel / trackpad scroll flips slides cleanly at viewport edges with cooldown protection.
  - **`F11` / `Ctrl+L` Fullscreen Presentation Mode**: hides sidebars and enters native fullscreen (`Esc` exits cleanly), plus dedicated right-rail button.
  - **`H` Hand Pan Tool**: click-and-drag panning on zoomed documents (with quick-rail toggle button and `V`/`Esc` return to Select).
  - **Dynamic `Ctrl+0` (Fit Page) & `Ctrl+2` (Fit Width)** calculated from live viewport and PDF page dimensions; **`Ctrl+Shift+=` / `Ctrl+Shift+-`** rotate pages CW/CCW; **`F4` / `F8`** toggle left/right panels.
  - **60 FPS Touchpad & Touchscreen Pinch-to-Zoom**: smooth CSS transform preview with 130 ms debounced `hayro` re-render and clickable live zoom `%` pill.
- **Editable Document Properties (`Ctrl+D`)**: live editing of PDF Title, Author, Subject, and Keywords directly inside the Metadata inspector drawer (`pdf_core::update_metadata`).
- **Realistic Hand-Tilted Vector Rubber Stamps**: `-6.5°` rotated double-bordered vector ink stamps with translucent wash, 5-point flanking stars, dividers, and deterministic ink micro-flecks.
- **24–26% Smaller Binaries with Zero Feature Loss**:
  - Removed unused `lopdf/embed_image` feature that pulled in `rav1e` (AV1 encoder), `exr`, `tiff`, `gif`, `qoi`, `dds`, `hdr`, `pnm`, `tga` while keeping 100% of PNG/JPEG/WebP/BMP support.
  - Hybrid release profile (`opt-level = "s"` globally with `opt-level = 3` preserved on `pdf-core`, `hayro`, `hayro-interpret`, `vello_cpu`, `image`, `flate2`), shrinking NSIS installer to **4.61 MB**, MSI to **6.22 MB**, Portable to **11.32 MB**, and CLI+MCP to **7.50 MB**.
  - Zero clippy warnings across all 4 crates (`pdf-core`, `paperbat-cli`, `paperbat-desktop`, `paperbat-ui`) and untracked auto-generated Tauri schema files.

## 1.1.0

### 100% Pure-Rust UI Rewrite & Security Hardening
- **Pure-Rust Leptos WASM Frontend (`apps/desktop/src-ui`, `#![forbid(unsafe_code)]`)**: Replaced the entire TypeScript/React/Node.js frontend with pure-Rust **Leptos 0.8 + Trunk** WebAssembly — zero TypeScript, zero Node.js, zero `node_modules`, keeping the exact Acrobat-grade visual design and all 34 tools.
- **`Ctrl+K` Command Palette**: Instant fuzzy-searchable launcher for every tool, view, and action.
- **Autosave & Crash Recovery**: Automatically saves active session tabs and offers one-click recovery after unexpected closure.
- **10-Language UI (`i18n`)**: English, Bahasa Indonesia, Español, Deutsch, Français, 日本語, 中文, Português, Русский, and Italiano.
- **Bespoke Origami-Bat Icon**: New app emblem across desktop icons, taskbar, System Tray, wordmarks, and social banner.
- **Hardened MCP Sandboxing & Release Security**:
  - Added `--read-root`, `--write-root`, `--read-only`, and `--max-file-mb` path-jail access gating to `paperbat mcp`.
  - Enforced workspace-wide `#![forbid(unsafe_code)]`, release `overflow-checks = true`, `lto = "fat"`, `strip = true`, `panic = "abort"`, strict zero-network Tauri CSP (`connect-src 'none'`), atomic `.pdf` saves, and session temp cleanup on exit.

## 1.0.0

Initial public release of **Paperbat** — a free, 100% offline Adobe Acrobat alternative built in pure Rust (`#![forbid(unsafe_code)]`), shipping as a native Desktop PDF Studio, single-binary CLI, and 22-tool MCP server.

### Highlights
- **Pure-Rust Engine (`crates/pdf-core`, `#![forbid(unsafe_code)]`)**:
  - CPU rasterization via `hayro 0.10` with embedded fonts and CMaps (`34.6 ms` for 150 DPI PNG).
  - True in-place PDF content-stream editing (`edit_in_place`): click existing text to edit, re-color, bold, move, or delete directly from the stream; Find & Replace; replace or delete embedded image XObjects.
  - Native PDF `/SMask` soft-mask transparency for drawn/typed signatures and inserted RGBA images.
  - PDF 2.0 AES-256 encryption & decryption, permanent black redaction, and `/Info` + XMP metadata sanitization.
  - Pure-Rust offline exporters: editable Word (`.docx` OOXML ZIP), Markdown (`.md`), standalone HTML5 (`.html`), PNG, and JPEG.
  - Pro tools: visual pixel + text diff (`compare`), 0–100 print preflight audit, AcroForm listing & filling, bookmarks/outlines, `/CropBox` cropping, headers/footers/page numbers/Bates numbering, burst split, 4 pure-Rust PDF templates, and offline TF extractive summary.
- **Desktop PDF Studio (`apps/desktop`, Tauri 2.0 + React 19)**:
  - Acrobat-grade 2-view workspace (Home Dashboard, Multi-Tab Studio, 34-tool All Tools Directory, Organize Pages drag-and-drop Grid, and PDF Spaces *"Work across files"*).
  - Live session Undo/Redo (`Ctrl+Z` / `Ctrl+Y`), Dark Studio & Light Paper themes + Document Paper Invert, native OS drag-and-drop, and standard Acrobat keyboard shortcuts.
  - Windows integration: **5.91 MB** NSIS installer & **8.45 MB** MSI installer with `.pdf` file association, single-instance tab forwarding, and lingering System Tray quick launcher.
- **CLI & 22-Tool MCP Server (`apps/cli`, `12.46 MB` single binary)**:
  - 30 CLI subcommands (29 PDF operations + `mcp`).
  - Built-in JSON-RPC 2.0 stdio MCP server (`paperbat mcp`) exposing 22 typed tools for Claude Code, Claude Desktop, Cursor, Codex, and Antigravity.
