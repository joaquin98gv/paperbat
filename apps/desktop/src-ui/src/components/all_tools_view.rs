use crate::i18n::{Lang, t, tp, tv};
use crate::icons::*;
use leptos::prelude::*;

#[derive(Clone, Copy)]
struct ToolDef {
    id: &'static str,
    label: &'static str,
    description: &'static str,
    color: &'static str,
    keywords: &'static [&'static str],
    icon: &'static str,
}

#[derive(Clone, Copy)]
struct ToolCategory {
    id: &'static str,
    title: &'static str,
    tools: &'static [ToolDef],
}

/// How many tools the directory lists
pub fn tool_count() -> usize {
    ALL_TOOLS_CATEGORIES.iter().map(|c| c.tools.len()).sum()
}

const ALL_TOOLS_CATEGORIES: &[ToolCategory] = &[
    ToolCategory {
        id: "edit",
        title: "Edit & Annotate",
        tools: &[
            ToolDef {
                id: "edit",
                label: "Edit PDF",
                description: "Edit existing text and images in-place directly on the page.",
                color: "#38bdf8",
                keywords: &["edit", "text", "image", "in-place", "replace", "modify"],
                icon: IC_EDIT,
            },
            ToolDef {
                id: "add_text",
                label: "Add Text Box",
                description: "Insert crisp custom text blocks anywhere on any page.",
                color: "#60a5fa",
                keywords: &["type", "text", "box", "label", "write"],
                icon: IC_TYPE,
            },
            ToolDef {
                id: "comment",
                label: "Sticky Note Comment",
                description: "Pin review comments and feedback notes to exact coordinates.",
                color: "#f59e0b",
                keywords: &["note", "sticky", "comment", "review", "annotation"],
                icon: IC_COMMENT,
            },
            ToolDef {
                id: "highlight",
                label: "Highlight",
                description: "Draw translucent marker highlights over important passages.",
                color: "#eab308",
                keywords: &["highlight", "marker", "yellow", "annotate"],
                icon: IC_HIGHLIGHT,
            },
            ToolDef {
                id: "draw",
                label: "Freehand Ink Draw",
                description: "Sketch smooth vector ink annotations with custom colors.",
                color: "#fb7185",
                keywords: &["draw", "ink", "pen", "freehand", "sketch"],
                icon: IC_PEN,
            },
            ToolDef {
                id: "stamp",
                label: "Add Stamp",
                description: "Place APPROVED, CONFIDENTIAL, DRAFT, or PAID visual stamps.",
                color: "#ef4444",
                keywords: &["stamp", "approved", "confidential", "draft", "paid"],
                icon: IC_STAMP,
            },
            ToolDef {
                id: "watermark",
                label: "Add Watermark",
                description: "Apply tiled or centered diagonal text watermarks across pages.",
                color: "#22d3ee",
                keywords: &["watermark", "branding", "diagonal", "opacity"],
                icon: IC_DROPLET,
            },
            ToolDef {
                id: "insert_image",
                label: "Insert Image",
                description: "Embed PNG or JPEG graphics and logos onto any PDF page.",
                color: "#a78bfa",
                keywords: &["image", "photo", "logo", "picture", "png", "jpeg"],
                icon: IC_IMAGE,
            },
        ],
    },
    ToolCategory {
        id: "create",
        title: "Create & Convert",
        tools: &[
            ToolDef {
                id: "export_docx",
                label: "Export to Word (.docx)",
                description: "Convert PDF content into an editable Microsoft Word document.",
                color: "#2563eb",
                keywords: &["word", "docx", "convert", "export", "document"],
                icon: IC_FILE,
            },
            ToolDef {
                id: "export_xlsx",
                label: "Export to Excel (.xlsx)",
                description: "Turn the tables of the PDF into a spreadsheet, one sheet per table.",
                color: "#22c55e",
                keywords: &["excel", "xlsx", "table", "tabla", "planilla", "spreadsheet"],
                icon: IC_GRID,
            },
            ToolDef {
                id: "export_pptx",
                label: "Export to PowerPoint (.pptx)",
                description: "One slide per page, with text you can edit.",
                color: "#f97316",
                keywords: &[
                    "powerpoint",
                    "pptx",
                    "slides",
                    "diapositivas",
                    "presentación",
                ],
                icon: IC_LAYERS,
            },
            ToolDef {
                id: "ocr",
                label: "Recognize Text (OCR)",
                description: "Make scanned pages searchable. Offline, nothing leaves your computer.",
                color: "#38bdf8",
                keywords: &["ocr", "scan", "escaneado", "texto", "text"],
                icon: IC_SCAN,
            },
            ToolDef {
                id: "export_md",
                label: "Export to Markdown (.md)",
                description: "Extract structured Markdown text ready for docs and notes.",
                color: "#10b981",
                keywords: &["markdown", "md", "notes", "obsidian", "export"],
                icon: IC_EXPORT,
            },
            ToolDef {
                id: "export_html",
                label: "Export to HTML",
                description: "Export clean web-ready HTML with preserved document structure.",
                color: "#f97316",
                keywords: &["html", "web", "browser", "export"],
                icon: IC_GLOBE,
            },
            ToolDef {
                id: "export_images",
                label: "Export to PNG / JPEG",
                description: "Render every PDF page as crisp high-DPI PNG or JPEG images.",
                color: "#f43f5e",
                keywords: &["png", "jpeg", "jpg", "image", "render", "raster"],
                icon: IC_IMAGE,
            },
            ToolDef {
                id: "images_to_pdf",
                label: "Images to PDF",
                description: "Bundle multiple PNG or JPEG photos into a single clean PDF.",
                color: "#8b5cf6",
                keywords: &["create", "images", "photos", "scan", "convert"],
                icon: IC_UPLOAD,
            },
            ToolDef {
                id: "create_template",
                label: "Create from Template",
                description: "Generate Invoice, Resume, Meeting Notes, or Event Flyer PDFs.",
                color: "#ec4899",
                keywords: &["template", "invoice", "resume", "flyer", "meeting"],
                icon: IC_GRID,
            },
        ],
    },
    ToolCategory {
        id: "organize",
        title: "Organize & Assemble",
        tools: &[
            ToolDef {
                id: "combine",
                label: "Combine Files (Merge)",
                description: "Merge two or more PDFs into one unified document.",
                color: "#fb7185",
                keywords: &["merge", "combine", "join", "bind", "append"],
                icon: IC_LAYERS,
            },
            ToolDef {
                id: "organize",
                label: "Organize Pages Grid",
                description: "Visually reorder, rotate, duplicate, or delete pages in a grid.",
                color: "#38bdf8",
                keywords: &["organize", "reorder", "rotate", "delete", "grid", "pages"],
                icon: IC_GRID,
            },
            ToolDef {
                id: "split",
                label: "Split / Extract Pages",
                description: "Pull specific page ranges out into a new standalone PDF.",
                color: "#0ea5e9",
                keywords: &["split", "extract", "range", "separate"],
                icon: IC_SCISSORS,
            },
            ToolDef {
                id: "burst",
                label: "Burst Into Chunks",
                description: "Automatically split a large PDF into equal multi-page chunks.",
                color: "#14b8a6",
                keywords: &["burst", "chunk", "batch", "divide"],
                icon: IC_COPY,
            },
            ToolDef {
                id: "compress",
                label: "Compress PDF",
                description: "Reduce file size with fast, lossless, or balanced compression.",
                color: "#f97316",
                keywords: &["compress", "shrink", "optimize", "size", "reduce"],
                icon: IC_COMPRESS,
            },
            ToolDef {
                id: "crop",
                label: "Crop Pages",
                description: "Trim excess whitespace and adjust page margins cleanly.",
                color: "#84cc16",
                keywords: &["crop", "trim", "margin", "resize"],
                icon: IC_CROP,
            },
            ToolDef {
                id: "insert_blank",
                label: "Insert Blank Page",
                description: "Add a fresh blank sheet after any page in your document.",
                color: "#6366f1",
                keywords: &["blank", "insert", "add page", "new page"],
                icon: IC_PLUS,
            },
            ToolDef {
                id: "bates",
                label: "Headers / Footers & Bates",
                description: "Stamp page numbers, custom headers, footers, or legal Bates IDs.",
                color: "#a855f7",
                keywords: &["header", "footer", "bates", "numbering", "legal"],
                icon: IC_HASH,
            },
        ],
    },
    ToolCategory {
        id: "sign_secure",
        title: "Sign & Secure",
        tools: &[
            ToolDef {
                id: "sign",
                label: "Fill & Sign",
                description: "Draw or type a transparent signature and place it anywhere.",
                color: "#a78bfa",
                keywords: &["sign", "signature", "draw", "type", "autograph"],
                icon: IC_PEN,
            },
            ToolDef {
                id: "digital_sign",
                label: "Digital signatures",
                description: "Sign with a certificate and check the signatures of a document.",
                color: "#8b5cf6",
                keywords: &[
                    "certificate",
                    "certificado",
                    "firma",
                    "signature",
                    "pfx",
                    "token",
                ],
                icon: IC_BADGE,
            },
            ToolDef {
                id: "forms",
                label: "Create and fill forms",
                description: "Add text fields, checkboxes and lists, or fill those of the PDF.",
                color: "#3b82f6",
                keywords: &["form", "acroform", "fields", "fill", "checkbox"],
                icon: IC_CLIPBOARD,
            },
            ToolDef {
                id: "protect",
                label: "Protect PDF (AES-256)",
                description: "Encrypt your PDF with AES-256 password protection.",
                color: "#22c55e",
                keywords: &["protect", "encrypt", "password", "aes", "lock", "security"],
                icon: IC_LOCK,
            },
            ToolDef {
                id: "unlock",
                label: "Unlock PDF",
                description: "Remove password protection from a PDF you have access to.",
                color: "#eab308",
                keywords: &["unlock", "decrypt", "remove password"],
                icon: IC_UNLOCK,
            },
            ToolDef {
                id: "redact",
                label: "Redact PDF",
                description: "Permanently black out sensitive regions before sharing.",
                color: "#ef4444",
                keywords: &["redact", "blackout", "privacy", "censor", "sensitive"],
                icon: IC_EYE_OFF,
            },
            ToolDef {
                id: "sanitize",
                label: "Sanitize Hidden Metadata",
                description: "Strip author names, tool history, and hidden metadata tags.",
                color: "#14b8a6",
                keywords: &["sanitize", "metadata", "clean", "privacy", "strip"],
                icon: IC_SHIELD,
            },
        ],
    },
    ToolCategory {
        id: "review",
        title: "Review & Inspect",
        tools: &[
            ToolDef {
                id: "compare",
                label: "Compare Files (Visual Diff)",
                description: "Compare two PDF revisions side by side to spot every change.",
                color: "#f43f5e",
                keywords: &["compare", "diff", "changes", "revisions", "visual"],
                icon: IC_COMPARE,
            },
            ToolDef {
                id: "preflight",
                label: "Preflight Print Audit",
                description: "Inspect fonts, page sizes, color spaces, and print readiness.",
                color: "#f59e0b",
                keywords: &["preflight", "print", "audit", "fonts", "inspect"],
                icon: IC_PRINT,
            },
            ToolDef {
                id: "bookmarks",
                label: "Bookmarks & Outline",
                description: "Browse and jump through the document table of contents.",
                color: "#06b6d4",
                keywords: &["bookmarks", "outline", "toc", "chapters", "navigation"],
                icon: IC_BOOKMARK,
            },
            ToolDef {
                id: "text",
                label: "Extract All Text",
                description: "Pull clean plain text from every page for copying or analysis.",
                color: "#60a5fa",
                keywords: &["extract", "text", "plain", "copy", "ocr"],
                icon: IC_LIST,
            },
        ],
    },
    ToolCategory {
        id: "ai_offline",
        title: "Inspect & Multi-File",
        tools: &[
            ToolDef {
                id: "spaces",
                label: "PDF Spaces",
                description: "Group multiple PDFs to cross-search, summarize, and combine locally.",
                color: "#ec4899",
                keywords: &[
                    "spaces",
                    "multi-file",
                    "collection",
                    "cross-search",
                    "workspace",
                ],
                icon: IC_LAYERS,
            },
            ToolDef {
                id: "summary",
                label: "Document Summary",
                description: "Extract key sentences, word counts, and reading time.",
                color: "#a855f7",
                keywords: &["summary", "ai", "offline", "key points", "tldr", "insights"],
                icon: IC_SPARKLES,
            },
        ],
    },
];

#[component]
pub fn AllToolsView(
    lang: ReadSignal<Lang>,
    active_doc_name: Signal<Option<String>>,
    on_select_tool: Callback<String>,
    on_back: Callback<()>,
) -> impl IntoView {
    let (query, set_query) = signal(String::new());
    let (active_category, set_active_category) = signal::<&'static str>("all");

    let total_count: usize = ALL_TOOLS_CATEGORIES.iter().map(|c| c.tools.len()).sum();

    let filtered_categories = Signal::derive(move || {
        let q = query.get().trim().to_lowercase();
        let cat_filter = active_category.get();

        ALL_TOOLS_CATEGORIES
            .iter()
            .filter(|cat| cat_filter == "all" || cat.id == cat_filter)
            .filter_map(|cat| {
                let matched: Vec<ToolDef> = if q.is_empty() {
                    cat.tools.to_vec()
                } else {
                    cat.tools
                        .iter()
                        .copied()
                        .filter(|tool| {
                            [tool.label, tool.description, cat.title]
                                .iter()
                                .any(|text| {
                                    text.to_lowercase().contains(&q)
                                        || t(text).to_lowercase().contains(&q)
                                })
                                || tool.keywords.iter().any(|kw| kw.contains(q.as_str()))
                        })
                        .collect()
                };
                if matched.is_empty() {
                    None
                } else {
                    Some((cat.id, cat.title, matched))
                }
            })
            .collect::<Vec<_>>()
    });

    let match_count = Signal::derive(move || {
        filtered_categories
            .get()
            .iter()
            .map(|(_, _, tools)| tools.len())
            .sum::<usize>()
    });

    view! {
        <div class="all-tools-page">
            <div class="all-tools-container">
                <header class="all-tools-header">
                    <div>
                        <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
                            <button
                                type="button"
                                class="btn btn-sm"
                                on:click=move |_| on_back.run(())
                                title=tv("Back")
                            >
                                {svg_icon(IC_ARROW_LEFT, 14, "currentColor")}
                                <span>{tv("Back")}</span>
                            </button>
                            <h1 class="all-tools-title">{move || lang.get().all_tools()}</h1>
                            {move || {
                                active_doc_name.get().map(|doc| {
                                    view! {
                                        <span class="organize-badge accent" title=tv("Tools will open directly on this PDF")>
                                            {svg_icon(IC_FILE, 12, "currentColor")}
                                            <span>{format!(" {doc}")}</span>
                                        </span>
                                    }
                                })
                            }}
                        </div>
                        <p class="all-tools-subtitle">
                            {tp(&format!("{total_count} tools for editing, converting, organizing, and securing PDFs."))}
                        </p>
                    </div>

                    <button
                        type="button"
                        class="rail-btn"
                        on:click=move |_| on_back.run(())
                        title=tv("Close All Tools")
                        aria-label=tv("Close All Tools")
                    >
                        {svg_icon(IC_X, 16, "currentColor")}
                    </button>
                </header>

                <div class="all-tools-controls">
                    <div class="all-tools-search">
                        {svg_icon(IC_SEARCH, 15, "currentColor")}
                        <input
                            type="text"
                            node_ref=crate::components::takes_focus()
                            prop:value=move || query.get()
                            on:input=move |ev| set_query.set(event_target_value(&ev))
                            placeholder=tv("Search tools (e.g. sign, merge, docx, redact, bates)…")
                        />
                        <Show when=move || !query.get().is_empty()>
                            <button
                                type="button"
                                class="all-tools-clear-btn"
                                on:click=move |_| set_query.set(String::new())
                                aria-label=tv("Clear search")
                            >
                                {svg_icon(IC_X, 14, "currentColor")}
                            </button>
                        </Show>
                    </div>

                    <div class="all-tools-pills" role="tablist" aria-label=tv("Tool categories")>
                        <button
                            type="button"
                            role="tab"
                            aria-selected=move || if active_category.get() == "all" { "true" } else { "false" }
                            class=move || if active_category.get() == "all" { "all-tools-pill active" } else { "all-tools-pill" }
                            on:click=move |_| set_active_category.set("all")
                        >
                            {tp(&format!("All ({total_count})"))}
                        </button>
                        {ALL_TOOLS_CATEGORIES
                            .iter()
                            .map(|cat| {
                                let cid = cat.id;
                                let title = cat.title;
                                view! {
                                    <button
                                        type="button"
                                        role="tab"
                                        aria-selected=move || if active_category.get() == cid { "true" } else { "false" }
                                        class=move || if active_category.get() == cid { "all-tools-pill active" } else { "all-tools-pill" }
                                        on:click=move |_| set_active_category.set(cid)
                                    >
                                        {tv(title)}
                                    </button>
                                }
                            })
                            .collect_view()}
                    </div>
                </div>

                <Show when=move || !query.get().trim().is_empty()>
                    <div style="font-size:12px;color:var(--text-muted)">
                        {tv("Showing ")}
                        <strong>{move || match_count.get()}</strong>
                        {move || {
                            let c = match_count.get();
                            let trimmed = query.get().trim().to_string();
                            tp(&format!(" tool{} matching \u{201C}{trimmed}\u{201D}", if c == 1 { "" } else { "s" }))
                        }}
                    </div>
                </Show>

                {move || {
                    let cats = filtered_categories.get();
                    if cats.is_empty() {
                        let q_display = query.get();
                        view! {
                            <div class="all-tools-empty">
                                <div style="opacity:0.5">{svg_icon(IC_SEARCH, 26, "currentColor")}</div>
                                <strong style="color:var(--text);font-size:14px">
                                    {tp(&format!("No tools match \u{201C}{q_display}\u{201D}"))}
                                </strong>
                                <p style="font-size:12.5px">
                                    {tv("Try searching for \u{201C}merge\u{201D}, \u{201C}sign\u{201D}, \u{201C}word\u{201D}, \u{201C}compress\u{201D}, or \u{201C}redact\u{201D}.")}
                                </p>
                                <button
                                    type="button"
                                    class="btn btn-sm"
                                    on:click=move |_| {
                                        set_query.set(String::new());
                                        set_active_category.set("all");
                                    }
                                >
                                    {tv("Reset filters")}
                                </button>
                            </div>
                        }
                        .into_any()
                    } else {
                        cats.into_iter()
                            .map(|(_cat_id, cat_title, tools)| {
                                let count = tools.len();
                                view! {
                                    <section class="all-tools-category">
                                        <div class="all-tools-category-header">
                                            <h2>{tv(cat_title)}</h2>
                                            <span class="all-tools-category-count">{count}</span>
                                        </div>
                                        <div class="all-tools-grid">
                                            {tools
                                                .into_iter()
                                                .map(|tool| {
                                                    let tid = tool.id;
                                                    view! {
                                                        <button
                                                            type="button"
                                                            class="all-tools-card"
                                                            on:click=move |_| on_select_tool.run(tid.to_string())
                                                        >
                                                            <div
                                                                class="all-tools-card-icon"
                                                                style=format!("color:{}", tool.color)
                                                            >
                                                                {svg_icon(tool.icon, 19, "currentColor")}
                                                            </div>
                                                            <div class="all-tools-card-body">
                                                                <span class="all-tools-card-title">{tv(tool.label)}</span>
                                                                <span class="all-tools-card-desc">{tv(tool.description)}</span>
                                                            </div>
                                                        </button>
                                                    }
                                                })
                                                .collect_view()}
                                        </div>
                                    </section>
                                }
                            })
                            .collect_view()
                            .into_any()
                    }
                }}
            </div>
        </div>
    }
}
