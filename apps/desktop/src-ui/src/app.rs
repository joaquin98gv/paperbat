use crate::components::about_modal::{
    AboutModal, NewVersion, VERSION, check_for_updates, checks_at_start,
};
use crate::components::all_tools_view::AllToolsView;
use crate::components::document_studio::DocumentStudio;
use crate::components::home_view::HomeView;
use crate::components::pdf_spaces_view::PdfSpacesView;
use crate::i18n::{Lang, t, tp, tv};
use crate::icons::*;
use crate::tauri_api::{
    self, format_bytes, listen_tauri_event, now_hhmm, set_document_theme, storage_get,
    storage_remove, storage_set,
};
use crate::types::{OpenTab, RecentFileEntry, SavedSessionTab, StatusKind, StatusMsg};
use leptos::prelude::*;
use std::collections::HashMap;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

const RECENT_STORAGE_KEY: &str = "quinti.recent.v1";
const THEME_STORAGE_KEY: &str = "quinti.theme.v1";
const LANG_STORAGE_KEY: &str = "quinti.lang.v1";
const SESSION_STORAGE_KEY: &str = "quinti.session.v1";

fn load_recents() -> Vec<RecentFileEntry> {
    storage_get(RECENT_STORAGE_KEY)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn load_theme() -> String {
    match storage_get(THEME_STORAGE_KEY).as_deref() {
        Some("light") => "light".to_string(),
        _ => "dark".to_string(),
    }
}

fn load_lang() -> Lang {
    storage_get(LANG_STORAGE_KEY)
        .map(|c| Lang::from_code(&c))
        .unwrap_or(Lang::Es)
}

fn load_saved_session() -> Vec<SavedSessionTab> {
    storage_get(SESSION_STORAGE_KEY)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// `std::path` does not know the separator of Windows in WebAssembly.
fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Every edit is a temporary file: the tab keeps the name of the document.
fn show_version(tab: &mut OpenTab, meta: tauri_api::PdfMetadata) {
    let name = std::mem::take(&mut tab.meta.file_name);
    tab.meta = meta;
    tab.meta.file_name = name;
}

/// Scroll only what is needed to see an element.
fn bring_into_view(element: &web_sys::Element) {
    let how = web_sys::ScrollIntoViewOptions::new();
    how.set_inline(web_sys::ScrollLogicalPosition::Nearest);
    how.set_block(web_sys::ScrollLogicalPosition::Nearest);
    element.scroll_into_view_with_scroll_into_view_options(&how);
}

/// Commands that match a text, those that have it in their name first.
fn palette_matches(query: &str) -> Vec<&'static PaletteItem> {
    let query = query.trim().to_lowercase();
    let has = |text: &'static str| {
        text.to_lowercase().contains(&query) || t(text).to_lowercase().contains(&query)
    };
    let mut found: Vec<&PaletteItem> = PALETTE_ITEMS
        .iter()
        .filter(|item| [item.title, item.subtitle, item.badge].into_iter().any(has))
        .collect();
    found.sort_by_key(|item| !has(item.title));
    found
}

/// Whether the file is in the temporary folder, which is emptied.
fn is_temporary(path: &str) -> bool {
    path.contains("quinti-session-")
}

fn save_session_tabs(tabs: &[OpenTab]) {
    if tabs.is_empty() {
        storage_remove(SESSION_STORAGE_KEY);
        return;
    }
    let snapshot: Vec<SavedSessionTab> = tabs
        .iter()
        .map(|t| SavedSessionTab {
            original_path: t.original_path.clone(),
            working_path: t.meta.file_path.clone(),
            file_name: t.meta.file_name.clone(),
            dirty: t.dirty,
        })
        .collect();
    if let Ok(json) = serde_json::to_string(&snapshot) {
        storage_set(SESSION_STORAGE_KEY, &json);
    }
}

struct PaletteItem {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    badge: &'static str,
}

const PALETTE_ITEMS: &[PaletteItem] = &[
    PaletteItem {
        id: "open",
        title: "Open PDF File...",
        subtitle: "Browse local disk (Ctrl+O)",
        badge: "File",
    },
    PaletteItem {
        id: "sample",
        title: "New Sample PDF",
        subtitle: "Generate a clean multi-page test document",
        badge: "Create",
    },
    PaletteItem {
        id: "all_tools",
        title: "All Tools Directory",
        subtitle: "Browse all PDF tools",
        badge: "View",
    },
    PaletteItem {
        id: "spaces",
        title: "PDF Spaces (Work Across Files)",
        subtitle: "Group PDFs and search across all of them",
        badge: "View",
    },
    PaletteItem {
        id: "home",
        title: "Go to Home Dashboard",
        subtitle: "Recent files, templates & quick actions",
        badge: "View",
    },
    PaletteItem {
        id: "edit",
        title: "Edit PDF (In-Place Text & Images)",
        subtitle: "Click existing text or images directly in stream",
        badge: "Edit",
    },
    PaletteItem {
        id: "ocr",
        title: "Recognize Text (OCR)",
        subtitle: "Make scanned pages searchable. Offline, nothing leaves your computer.",
        badge: "Convert",
    },
    PaletteItem {
        id: "export",
        title: "Export PDF (Word, Excel, PowerPoint, images…)",
        subtitle: "Convert to Word, Excel, PowerPoint, Markdown, HTML or images",
        badge: "Convert",
    },
    PaletteItem {
        id: "print",
        title: "Print",
        subtitle: "Choose the printer, the paper and the size, and see how it comes out",
        badge: "File",
    },
    PaletteItem {
        id: "organize",
        title: "Organize Pages Grid",
        subtitle: "Reorder, rotate, duplicate, extract & insert blank",
        badge: "Pages",
    },
    PaletteItem {
        id: "combine",
        title: "Combine / Merge PDFs",
        subtitle: "Merge multiple PDFs into one file",
        badge: "Pages",
    },
    PaletteItem {
        id: "compress",
        title: "Compress PDF",
        subtitle: "Downsample images & compact streams",
        badge: "Optimize",
    },
    PaletteItem {
        id: "sign",
        title: "Fill & Sign (Draw / Type)",
        subtitle: "Transparent /SMask signature stamp",
        badge: "Sign",
    },
    PaletteItem {
        id: "preflight",
        title: "Print & Archival Preflight Audit",
        subtitle: "0–100 score: fonts, images, metadata & encryption",
        badge: "Inspect",
    },
    PaletteItem {
        id: "compare",
        title: "Visual Compare (Pixel + Text Diff)",
        subtitle: "Side-by-side magenta visual diff",
        badge: "Inspect",
    },
    PaletteItem {
        id: "bates",
        title: "Headers, Footers & Bates Numbering",
        subtitle: "Legal exhibit prefixes & page numbering",
        badge: "Pages",
    },
    PaletteItem {
        id: "protect",
        title: "Protect PDF (AES-256 Encryption)",
        subtitle: "Lock PDF with PDF 2.0 AES-256 password",
        badge: "Secure",
    },
    PaletteItem {
        id: "redact",
        title: "Redact Permanently",
        subtitle: "Black out sensitive regions",
        badge: "Secure",
    },
    PaletteItem {
        id: "sanitize",
        title: "Sanitize Hidden Metadata",
        subtitle: "Strip /Info dictionary and XMP metadata",
        badge: "Secure",
    },
    PaletteItem {
        id: "theme",
        title: "Toggle Dark / Light Theme",
        subtitle: "Switch between Dark Studio & Light Paper",
        badge: "UI",
    },
    PaletteItem {
        id: "shortcuts",
        title: "Keyboard Shortcuts Cheat Sheet",
        subtitle: "View all keyboard shortcuts (?)",
        badge: "Help",
    },
];

#[component]
pub fn App() -> impl IntoView {
    let (tabs, set_tabs) = signal::<Vec<OpenTab>>(Vec::new());
    let (active_tab_id, set_active_tab_id) = signal::<String>("home".to_string());
    let (recent_files, set_recent_files) = signal::<Vec<RecentFileEntry>>(load_recents());
    let (theme, set_theme) = signal::<String>(load_theme());
    let (lang, set_lang) = signal::<Lang>(load_lang());
    crate::i18n::follow(lang);
    let (menu_open, set_menu_open) = signal(false);
    let about_open = RwSignal::new(false);
    let update = RwSignal::new(NewVersion::Unknown);
    if checks_at_start() {
        wasm_bindgen_futures::spawn_local(async move {
            // Without internet there is nothing to tell
            if let found @ NewVersion::Newer(_) = check_for_updates().await {
                update.set(found);
            }
        });
    }
    let (shortcuts_open, set_shortcuts_open) = signal(false);
    let palette_pick = RwSignal::new(0_usize);
    let (palette_open, set_palette_open) = signal(false);
    let (palette_query, set_palette_query) = signal(String::new());
    let (drag_hover, set_drag_hover) = signal(false);
    let (recoverable_session, set_recoverable_session) =
        signal::<Vec<SavedSessionTab>>(load_saved_session());
    let (status, set_status) = signal(StatusMsg {
        kind: StatusKind::Idle,
        text: "Ready".to_string(),
    });

    let set_status_msg = Callback::new(move |(kind, text): (StatusKind, String)| {
        set_status.set(StatusMsg { kind, text });
    });

    // Apply theme to <html data-theme="...">
    Effect::new(move |_| {
        let t = theme.get();
        set_document_theme(&t);
        storage_set(THEME_STORAGE_KEY, &t);
    });

    // Persist language
    Effect::new(move |_| {
        storage_set(LANG_STORAGE_KEY, lang.get().code());
    });

    // Persist recents
    Effect::new(move |_| {
        let list = recent_files.get();
        let trimmed: Vec<_> = list.into_iter().take(30).collect();
        if let Ok(json) = serde_json::to_string(&trimmed) {
            storage_set(RECENT_STORAGE_KEY, &json);
        }
    });

    // Autosave active session snapshot for crash recovery
    Effect::new(move |_| {
        let current = tabs.get();
        if !current.is_empty() {
            save_session_tabs(&current);
        }
        // Quitting keeps the edited files, to offer them the next time
        let unsaved = current.iter().any(|t| t.dirty);
        wasm_bindgen_futures::spawn_local(async move {
            let _ = tauri_api::set_unsaved(unsaved).await;
        });
    });

    // Open a PDF path in a new or existing tab
    let open_path_as = move |path: String,
                             initial_tool: Option<String>,
                             unsaved: Option<SavedSessionTab>| {
        let existing_id = tabs.with_untracked(|list| {
            list.iter()
                .find(|t| t.original_path == path || t.meta.file_path == path)
                .map(|t| t.id.clone())
        });
        if let Some(id) = existing_id {
            if let Some(tool) = initial_tool {
                set_tabs.update(|list| {
                    if let Some(t) = list.iter_mut().find(|t| t.id == id) {
                        t.initial_tool = Some(tool);
                    }
                });
            }
            set_active_tab_id.set(id);
            return;
        }
        let is_office = tauri_api::is_office(&path);
        set_status.set(StatusMsg {
            kind: StatusKind::Idle,
            text: if is_office {
                "Converting the document to PDF…".to_string()
            } else {
                "Opening PDF…".to_string()
            },
        });
        wasm_bindgen_futures::spawn_local(async move {
            let effective_path = if is_office {
                match tauri_api::create_temp_output("office").await {
                    Ok(tmp_pdf) => match tauri_api::office_to_pdf(&path, &tmp_pdf).await {
                        Ok(_) => tmp_pdf,
                        Err(err) => {
                            set_status.set(StatusMsg {
                                kind: StatusKind::Err,
                                text: format!("Could not open the document: {err}"),
                            });
                            return;
                        }
                    },
                    Err(err) => {
                        set_status.set(StatusMsg {
                            kind: StatusKind::Err,
                            text: err,
                        });
                        return;
                    }
                }
            } else {
                path.clone()
            };

            // Where it is saved, which for recovered work is not the file that is opened
            let original = unsaved
                .as_ref()
                .map_or(&path, |saved| &saved.original_path)
                .clone();
            match tauri_api::inspect_pdf(&effective_path).await {
                Ok(mut meta) => {
                    if let Some(saved) = &unsaved {
                        meta.file_name = saved.file_name.clone();
                    }
                    if is_office {
                        meta.file_name = base_name(&path).to_string();
                    }
                    let tab_id = format!(
                        "tab-{}-{}",
                        js_sys::Date::now() as u64,
                        (js_sys::Math::random() * 10000.0) as u32
                    );
                    let entry = RecentFileEntry {
                        path: original.clone(),
                        name: meta.file_name.clone(),
                        pages: meta.page_count,
                        size_bytes: meta.file_size_bytes,
                        opened_at: now_hhmm(),
                        starred: recent_files
                            .with_untracked(|r| r.iter().any(|x| x.path == original && x.starred)),
                    };
                    let msg = format!(
                        "Opened {} ({} pages · {})",
                        meta.file_name,
                        meta.page_count,
                        format_bytes(meta.file_size_bytes)
                    );
                    let new_tab = OpenTab {
                        id: tab_id.clone(),
                        original_path: if is_office {
                            effective_path
                        } else {
                            original.clone()
                        },
                        meta,
                        undo_stack: Vec::new(),
                        redo_stack: Vec::new(),
                        dirty: is_office || unsaved.as_ref().is_some_and(|saved| saved.dirty),
                        initial_tool,
                    };
                    set_tabs.update(|list| list.push(new_tab));
                    set_active_tab_id.set(tab_id);
                    if !is_temporary(&original) {
                        set_recent_files.update(|list| {
                            list.retain(|x| x.path != original);
                            list.insert(0, entry);
                        });
                    }
                    set_recoverable_session.set(Vec::new());
                    set_status.set(StatusMsg {
                        kind: StatusKind::Ok,
                        text: msg,
                    });
                }
                Err(err) => {
                    set_status.set(StatusMsg {
                        kind: StatusKind::Err,
                        text: err,
                    });
                }
            }
        });
    };

    let open_path_with_tool =
        move |path: String, initial_tool: Option<String>| open_path_as(path, initial_tool, None);

    let open_path_cb = Callback::new(move |path: String| {
        open_path_with_tool(path, None);
    });

    let open_file_dialog = Callback::new(move |_: ()| {
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(p) = tauri_api::pick_open_pdf().await {
                open_path_with_tool(p, None);
            }
        });
    });

    // Made by Quinti: it asks where to save it, and until then it lives in the temporary folder
    let open_new = move |path: String, name: String| {
        let new = SavedSessionTab {
            original_path: path.clone(),
            working_path: path.clone(),
            file_name: format!("{name}.pdf"),
            dirty: false,
        };
        open_path_as(path, None, Some(new));
    };

    let create_sample_cb = Callback::new(move |_: ()| {
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_sample_pdf().await {
                Ok(path) => open_new(path, t("Sample document").to_string()),
                Err(err) => set_status.set(StatusMsg {
                    kind: StatusKind::Err,
                    text: err,
                }),
            }
        });
    });

    let create_template_cb = Callback::new(move |kind: String| {
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_template_pdf(&kind).await {
                Ok(path) => {
                    let name = match kind.as_str() {
                        "invoice" => t("Invoice"),
                        "resume" => t("Resume"),
                        "flyer" => t("Event Flyer"),
                        _ => t("Meeting Notes"),
                    };
                    open_new(path, name.to_string());
                }
                Err(err) => set_status.set(StatusMsg {
                    kind: StatusKind::Err,
                    text: err,
                }),
            }
        });
    });

    let combine_files_cb = Callback::new(move |_: ()| {
        wasm_bindgen_futures::spawn_local(async move {
            let files = tauri_api::pick_multiple_pdfs().await;
            if files.len() < 2 {
                return;
            }
            if let Some(out) = tauri_api::pick_save_pdf("combined.pdf").await {
                match tauri_api::merge_pdfs(&files, &out).await {
                    Ok(pages) => {
                        set_status.set(StatusMsg {
                            kind: StatusKind::Ok,
                            text: format!("Combined {} files ({pages} pages)", files.len()),
                        });
                        open_path_with_tool(out, None);
                    }
                    Err(err) => set_status.set(StatusMsg {
                        kind: StatusKind::Err,
                        text: err,
                    }),
                }
            }
        });
    });

    let images_to_pdf_cb = Callback::new(move |_: ()| {
        wasm_bindgen_futures::spawn_local(async move {
            let imgs = tauri_api::pick_images().await;
            if imgs.is_empty() {
                return;
            }
            if let Some(out) = tauri_api::pick_save_pdf("images.pdf").await {
                match tauri_api::images_to_pdf(&imgs, &out).await {
                    Ok(pages) => {
                        set_status.set(StatusMsg {
                            kind: StatusKind::Ok,
                            text: format!("Created {pages}-page PDF from images"),
                        });
                        open_path_with_tool(out, None);
                    }
                    Err(err) => set_status.set(StatusMsg {
                        kind: StatusKind::Err,
                        text: err,
                    }),
                }
            }
        });
    });

    let quick_action_cb = Callback::new(move |tool: String| {
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(path) = tauri_api::pick_open_pdf().await {
                open_path_with_tool(path, Some(tool));
            }
        });
    });

    let toggle_star_cb = Callback::new(move |path: String| {
        set_recent_files.update(|list| {
            if let Some(item) = list.iter_mut().find(|r| r.path == path) {
                item.starred = !item.starred;
            }
        });
    });

    // Apply live edit -> push current file onto undo stack
    // The edit belongs to the document it was started on, even if the user has moved to another tab
    let apply_edit = move |cur_id: String, new_path: String, label: String| {
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::inspect_pdf(&new_path).await {
                Ok(new_meta) => {
                    set_tabs.update(|list| {
                        if let Some(tab) = list.iter_mut().find(|t| t.id == cur_id) {
                            let prev_path = tab.meta.file_path.clone();
                            tab.undo_stack.push(prev_path);
                            tab.redo_stack.clear();
                            show_version(tab, new_meta);
                            tab.dirty = true;
                        }
                    });
                    set_status.set(StatusMsg {
                        kind: StatusKind::Ok,
                        text: format!("{label} — Ctrl+Z to Undo · Ctrl+S to Save"),
                    });
                }
                Err(err) => set_status.set(StatusMsg {
                    kind: StatusKind::Err,
                    text: err,
                }),
            }
        });
    };

    let undo_cb = Callback::new(move |_: ()| {
        let cur_id = active_tab_id.get_untracked();
        let target = tabs.with_untracked(|list| {
            list.iter()
                .find(|t| t.id == cur_id)
                .and_then(|t| t.undo_stack.last().cloned())
        });
        let Some(prev_path) = target else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(meta) = tauri_api::inspect_pdf(&prev_path).await {
                set_tabs.update(|list| {
                    if let Some(tab) = list.iter_mut().find(|t| t.id == cur_id)
                        && let Some(popped) = tab.undo_stack.pop()
                    {
                        tab.redo_stack.push(tab.meta.file_path.clone());
                        tab.dirty = popped != tab.original_path;
                        show_version(tab, meta);
                    }
                });
                set_status.set(StatusMsg {
                    kind: StatusKind::Ok,
                    text: "Undid last edit".to_string(),
                });
            }
        });
    });

    let redo_cb = Callback::new(move |_: ()| {
        let cur_id = active_tab_id.get_untracked();
        let target = tabs.with_untracked(|list| {
            list.iter()
                .find(|t| t.id == cur_id)
                .and_then(|t| t.redo_stack.last().cloned())
        });
        let Some(next_path) = target else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(meta) = tauri_api::inspect_pdf(&next_path).await {
                set_tabs.update(|list| {
                    if let Some(tab) = list.iter_mut().find(|t| t.id == cur_id)
                        && let Some(popped) = tab.redo_stack.pop()
                    {
                        tab.undo_stack.push(tab.meta.file_path.clone());
                        tab.dirty = popped != tab.original_path;
                        show_version(tab, meta);
                    }
                });
                set_status.set(StatusMsg {
                    kind: StatusKind::Ok,
                    text: "Redid edit".to_string(),
                });
            }
        });
    });

    let save_as_cb = Callback::new(move |_: ()| {
        let cur_id = active_tab_id.get_untracked();
        let pair = tabs.with_untracked(|list| {
            list.iter()
                .find(|t| t.id == cur_id)
                .map(|t| (t.meta.file_path.clone(), t.meta.file_name.clone()))
        });
        let Some((working, name)) = pair else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let name = std::path::Path::new(&name).with_extension("pdf");
            if let Some(dest) = tauri_api::pick_save_pdf(&name.to_string_lossy()).await {
                match tauri_api::copy_file(&working, &dest).await {
                    Ok(()) => {
                        set_tabs.update(|list| {
                            if let Some(t) = list.iter_mut().find(|t| t.id == cur_id) {
                                t.original_path = dest.clone();
                                t.meta.file_name = base_name(&dest).to_string();
                                t.dirty = false;
                            }
                        });
                        set_status.set(StatusMsg {
                            kind: StatusKind::Ok,
                            text: format!("Saved copy to {dest}"),
                        });
                    }
                    Err(err) => set_status.set(StatusMsg {
                        kind: StatusKind::Err,
                        text: err,
                    }),
                }
            }
        });
    });

    let save_cb = Callback::new(move |_: ()| {
        let cur_id = active_tab_id.get_untracked();
        let pair = tabs.with_untracked(|list| {
            list.iter().find(|t| t.id == cur_id).map(|t| {
                (
                    t.meta.file_path.clone(),
                    t.original_path.clone(),
                    t.meta.file_name.clone(),
                )
            })
        });
        let Some((working, orig, name)) = pair else {
            return;
        };
        // Made by Quinti, such as a converted Word file: it has no place of its own yet
        if is_temporary(&orig) {
            save_as_cb.run(());
            return;
        }
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::copy_file(&working, &orig).await {
                Ok(()) => {
                    set_tabs.update(|list| {
                        if let Some(t) = list.iter_mut().find(|t| t.id == cur_id) {
                            t.dirty = false;
                        }
                    });
                    set_status.set(StatusMsg {
                        kind: StatusKind::Ok,
                        text: format!("Saved {name}"),
                    });
                }
                Err(err) => set_status.set(StatusMsg {
                    kind: StatusKind::Err,
                    text: err,
                }),
            }
        });
    });

    let close_now = move |id: String| {
        set_tabs.update(|list| list.retain(|t| t.id != id));
        if active_tab_id.get_untracked() == id {
            let fallback = tabs.with_untracked(|list| {
                list.last()
                    .map(|t| t.id.clone())
                    .unwrap_or_else(|| "home".to_string())
            });
            set_active_tab_id.set(fallback);
        }
        if tabs.with_untracked(|l| l.is_empty()) {
            storage_remove(SESSION_STORAGE_KEY);
        }
    };

    let close_tab = move |id: String| {
        let unsaved = tabs.with_untracked(|list| {
            let tab = list.iter().find(|t| t.id == id && t.dirty);
            tab.map(|t| t.meta.file_name.clone())
        });
        let Some(name) = unsaved else {
            close_now(id);
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let question = tp(&format!("{name} has changes that were not saved."));
            if tauri_api::confirm(&question, t("Close without saving"), t("Cancel")).await {
                close_now(id);
            }
        });
    };

    // Startup files + Tauri events (file association, System Tray, OS drag-and-drop)
    Effect::new(move |_| {
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(files) = tauri_api::get_startup_files().await {
                for f in files {
                    open_path_with_tool(f, None);
                }
            }
        });

        listen_tauri_event("open-file", move |payload| {
            if let Some(path) = payload.as_str() {
                open_path_with_tool(path.to_string(), None);
            }
        });

        listen_tauri_event("tray-action", move |payload| match payload.as_str() {
            Some("open_pdf") => open_file_dialog.run(()),
            Some("combine_pdfs") => combine_files_cb.run(()),
            Some("images_to_pdf") => images_to_pdf_cb.run(()),
            _ => {}
        });

        listen_tauri_event("tauri://drag-enter", move |_| set_drag_hover.set(true));
        listen_tauri_event("tauri://drag-leave", move |_| set_drag_hover.set(false));
        listen_tauri_event("tauri://drag-drop", move |payload| {
            set_drag_hover.set(false);
            if let Some(arr) = payload.get("paths").and_then(|v| v.as_array()) {
                let paths: Vec<String> = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(ToString::to_string))
                    .collect();
                let docs: Vec<String> = paths
                    .iter()
                    .filter(|p| p.to_ascii_lowercase().ends_with(".pdf") || tauri_api::is_office(p))
                    .cloned()
                    .collect();
                let imgs: Vec<String> = paths
                    .iter()
                    .filter(|p| {
                        let lo = p.to_ascii_lowercase();
                        lo.ends_with(".png")
                            || lo.ends_with(".jpg")
                            || lo.ends_with(".jpeg")
                            || lo.ends_with(".webp")
                    })
                    .cloned()
                    .collect();
                for p in docs {
                    open_path_with_tool(p, None);
                }
                if !imgs.is_empty() {
                    wasm_bindgen_futures::spawn_local(async move {
                        if let Ok(tmp) = tauri_api::create_temp_output("dropped_images").await
                            && tauri_api::images_to_pdf(&imgs, &tmp).await.is_ok()
                        {
                            open_path_with_tool(tmp, None);
                        }
                    });
                }
            }
        });
    });

    // Global keyboard shortcuts (Ctrl+K Command Palette, Ctrl+O, Ctrl+S, Ctrl+Z, Ctrl+Y, Ctrl+W, ?)
    Effect::new(move |_| {
        if let Some(win) = web_sys::window() {
            let closure = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
                move |e: web_sys::KeyboardEvent| {
                    let ctrl = e.ctrl_key() || e.meta_key();
                    let key = e.key();
                    let tag = e
                        .target()
                        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                        .map(|el| el.tag_name())
                        .unwrap_or_default();
                    let in_input = tag == "INPUT" || tag == "TEXTAREA" || tag == "SELECT";

                    if ctrl && key.eq_ignore_ascii_case("k") {
                        e.prevent_default();
                        set_palette_open.update(|v| *v = !*v);
                        set_palette_query.set(String::new());
                        palette_pick.set(0);
                        return;
                    }
                    if key == "Escape" {
                        if palette_open.get_untracked() {
                            set_palette_open.set(false);
                            return;
                        }
                        if about_open.get_untracked() {
                            about_open.set(false);
                            return;
                        }
                        if shortcuts_open.get_untracked() {
                            set_shortcuts_open.set(false);
                            return;
                        }
                        if menu_open.get_untracked() {
                            set_menu_open.set(false);
                            return;
                        }
                    }
                    // Without a document there is nothing to print, and the web view would print
                    // the window itself
                    if ctrl && key.eq_ignore_ascii_case("p") {
                        e.prevent_default();
                    }
                    if ctrl && key.eq_ignore_ascii_case("o") {
                        e.prevent_default();
                        open_file_dialog.run(());
                    } else if ctrl && key.eq_ignore_ascii_case("s") {
                        e.prevent_default();
                        if e.shift_key() {
                            save_as_cb.run(());
                        } else {
                            save_cb.run(());
                        }
                    } else if ctrl && !in_input && key.eq_ignore_ascii_case("z") {
                        e.prevent_default();
                        if e.shift_key() {
                            redo_cb.run(());
                        } else {
                            undo_cb.run(());
                        }
                    } else if ctrl && !in_input && key.eq_ignore_ascii_case("y") {
                        e.prevent_default();
                        redo_cb.run(());
                    } else if ctrl && key.eq_ignore_ascii_case("w") {
                        let cur = active_tab_id.get_untracked();
                        if cur != "home" && cur != "spaces" && cur != "all_tools" {
                            e.prevent_default();
                            close_tab(cur);
                        }
                    } else if !in_input && key == "?" {
                        e.prevent_default();
                        set_shortcuts_open.update(|v| *v = !*v);
                    }
                },
            );
            let _ =
                win.add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref());
            closure.forget();
        }
    });

    let active_tab_signal: Signal<Option<OpenTab>> = Signal::derive(move || {
        let id = active_tab_id.get();
        tabs.get().into_iter().find(|t| t.id == id)
    });

    // Changes only when another view is shown, so edits do not rebuild the open document
    let current_view = Memo::new(move |_| {
        let id = active_tab_id.get();
        let known = matches!(id.as_str(), "home" | "spaces" | "all_tools")
            || tabs.with(|list| list.iter().any(|t| t.id == id));
        if known { id } else { "home".to_string() }
    });
    let reading_places = StoredValue::new(HashMap::new());
    let app_owner = StoredValue::new(Owner::current().unwrap_or_default());

    // With many tabs, the one that is opened comes into view
    Effect::new(move |_| {
        active_tab_id.track();
        tabs.with(Vec::len);
        request_animation_frame(|| {
            let document = web_sys::window().and_then(|w| w.document());
            let tab = document.and_then(|d| d.query_selector(".doc-tab.active").ok().flatten());
            if let Some(tab) = tab {
                bring_into_view(&tab);
            }
        });
    });

    // The tools directory acts on the document the user was looking at
    let (last_doc_id, set_last_doc_id) = signal(String::new());
    Effect::new(move |_| {
        let id = active_tab_id.get();
        if !matches!(id.as_str(), "home" | "spaces" | "all_tools") {
            set_last_doc_id.set(id);
        }
    });

    let active_doc_name: Signal<Option<String>> = Signal::derive(move || {
        let id = last_doc_id.get();
        tabs.with(|l| {
            let tab = l.iter().find(|t| t.id == id).or_else(|| l.last());
            tab.map(|t| t.meta.file_name.clone())
        })
    });

    // The menu of the web view offers to print or reload the window, which makes no sense here.
    // Text fields keep theirs, and selected text can be copied.
    let (copy_menu, set_copy_menu) = signal(None::<(i32, i32, String)>);
    let on_menu = window_event_listener(leptos::ev::contextmenu, move |e| {
        let target = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok());
        if target.is_some_and(|el| matches!(el.tag_name().as_str(), "INPUT" | "TEXTAREA")) {
            return;
        }
        e.prevent_default();
        let selected = web_sys::window().and_then(|w| w.get_selection().ok().flatten());
        let text = selected
            .map(|s| String::from(s.to_string()))
            .unwrap_or_default();
        // Near the edges it moves inside the window
        let edge = |side: Option<Result<wasm_bindgen::JsValue, _>>| {
            side.and_then(Result::ok)
                .and_then(|v| v.as_f64())
                .unwrap_or(9e9) as i32
        };
        let window = web_sys::window();
        let place = (
            e.client_x()
                .min(edge(window.as_ref().map(|w| w.inner_width())) - 100),
            e.client_y()
                .min(edge(window.as_ref().map(|w| w.inner_height())) - 48),
        );
        set_copy_menu.set((!text.trim().is_empty()).then_some((place.0, place.1, text)));
    });
    let on_press = window_event_listener(leptos::ev::pointerdown, move |e| {
        let target = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok());
        let inside = target.is_some_and(|el| el.closest(".copy-menu").ok().flatten().is_some());
        if !inside && copy_menu.with_untracked(Option::is_some) {
            set_copy_menu.set(None);
        }
    });
    on_cleanup(move || {
        on_menu.remove();
        on_press.remove();
    });

    // The chosen command stays in view while the arrows go through the list
    let scrolls_into_view = move |i: usize| {
        let row = NodeRef::<leptos::html::Button>::new();
        Effect::new(move |_| {
            if palette_pick.get() == i
                && let Some(row) = row.get()
            {
                bring_into_view(&row);
            }
        });
        row
    };

    let run_command = move |cmd: &str| {
        set_palette_open.set(false);
        match cmd {
            "open" => open_file_dialog.run(()),
            "sample" => create_sample_cb.run(()),
            "all_tools" => set_active_tab_id.set("all_tools".to_string()),
            "spaces" => set_active_tab_id.set("spaces".to_string()),
            "home" | "create_template" => set_active_tab_id.set("home".to_string()),
            "combine" => combine_files_cb.run(()),
            "images_to_pdf" => images_to_pdf_cb.run(()),
            "theme" => set_theme.update(|t| {
                *t = if t == "dark" {
                    "light".to_string()
                } else {
                    "dark".to_string()
                }
            }),
            "shortcuts" => set_shortcuts_open.set(true),
            tool => {
                let current = last_doc_id.get_untracked();
                let target = tabs.with_untracked(|l| {
                    l.iter()
                        .find(|t| t.id == current)
                        .or_else(|| l.last())
                        .cloned()
                });
                if let Some(tab) = target {
                    let id = tab.id.clone();
                    let tool_s = tool.to_string();
                    set_tabs.update(|list| {
                        if let Some(t) = list.iter_mut().find(|x| x.id == id) {
                            t.initial_tool = Some(tool_s);
                        }
                    });
                    set_active_tab_id.set(id);
                } else {
                    quick_action_cb.run(tool.to_string());
                }
            }
        }
    };

    let select_tool_from_dir = Callback::new(move |tool_id: String| {
        run_command(&tool_id);
    });

    view! {
                 <div class="app-shell">
                     // Top Chrome Bar (Acrobat-style multi-tab navigation)
                     <header class="chrome-bar">
                         <div class="chrome-left">
                             <div style="position:relative">
                                 <button
                                     type="button"
                                     class="chrome-btn"
                                     on:click=move |_| set_menu_open.update(|v| *v = !*v)
                                 >
                                     {svg_icon(IC_MENU, 15, "currentColor")}
                                     <span>{tv("Menu")}</span>
                                 </button>
                                 <Show when=move || menu_open.get()>
                                     <div class="dropdown-menu">
                                         <button type="button" on:click=move |_| { set_menu_open.set(false); open_file_dialog.run(()); }>
                                             {tv("Open PDF… (Ctrl+O)")}
                                         </button>
                                         <button type="button" on:click=move |_| { set_menu_open.set(false); create_sample_cb.run(()); }>
                                             {tv("New Sample PDF")}
                                         </button>
                                         <button type="button" on:click=move |_| { set_menu_open.set(false); run_command("print"); }>
                                             {tv("Print… (Ctrl+P)")}
                                         </button>
                                         <button type="button" on:click=move |_| { set_menu_open.set(false); combine_files_cb.run(()); }>
                                             {tv("Combine PDFs…")}
                                         </button>
                                         <button type="button" on:click=move |_| { set_menu_open.set(false); set_palette_open.set(true); }>
                                             {tv("Command Palette (Ctrl+K)")}
                                         </button>
                                         <button type="button" on:click=move |_| { set_menu_open.set(false); set_shortcuts_open.set(true); }>
                                             {tv("Keyboard Shortcuts (?)")}
                                         </button>
                                         <button type="button" on:click=move |_| { set_menu_open.set(false); about_open.set(true); }>
                                             {tv("About and new versions…")}
                                         </button>
                                         <div class="dropdown-divider" />
                                         <button type="button" style="color:var(--danger)" on:click=move |_| {
                                             set_menu_open.set(false);
                                             wasm_bindgen_futures::spawn_local(async { let _ = tauri_api::quit_app().await; });
                                         }>
                                             {tv("Quit Quinti")}
                                         </button>
                                     </div>
                                 </Show>
                             </div>

                             <button
                                 type="button"
                                 class=move || if active_tab_id.get() == "home" { "chrome-btn active" } else { "chrome-btn" }
                                 title=tv("Home")
                                 on:click=move |_| set_active_tab_id.set("home".to_string())
                             >
                                 {svg_icon(IC_HOME, 15, "currentColor")}
                             </button>

                             <button
                                 type="button"
                                 class=move || if active_tab_id.get() == "all_tools" { "chrome-btn active" } else { "chrome-btn" }
                                 title=move || lang.get().all_tools()
                                 on:click=move |_| set_active_tab_id.set("all_tools".to_string())
                             >
                                 {svg_icon(IC_GRID, 15, "currentColor")}
                                 <span>{move || lang.get().all_tools()}</span>
                             </button>

                             <div class="doc-tabs">
                                 <For
                                     each=move || tabs.get()
                                     key=|t| t.id.clone()
                                     children=move |tab| {
                                         let tid = tab.id.clone();
                                         let tid_click = tab.id.clone();
                                         let tid_close = tab.id.clone();
                                         let fname = tab.meta.file_name.clone();
                                         let tid_dirty = tab.id.clone();
    let dirty = move || tabs.with(|l| l.iter().any(|t| t.id == tid_dirty && t.dirty));
                                         view! {
                                             <div
                                                 class=move || if active_tab_id.get() == tid { "doc-tab active" } else { "doc-tab" }
                                                 on:click=move |_| set_active_tab_id.set(tid_click.clone())
                                             >
                                                 {svg_icon(IC_STAR, 12, "#f59e0b")}
                                                 <span class="doc-tab-name">{fname}</span>
                                                 {move || dirty().then(|| view! { <span title=tv("Unsaved edits") style="color:#f59e0b;font-weight:700">"●"</span> })}
                                                 <button
                                                     type="button"
                                                     class="doc-tab-close"
                                                     title=tv("Close tab (Ctrl+W)")
                                                     on:click=move |ev| {
                                                         ev.stop_propagation();
                                                         close_tab(tid_close.clone());
                                                     }
                                                 >
                                                     {svg_icon(IC_X, 12, "currentColor")}
                                                 </button>
                                             </div>
                                         }
                                     }
                                 />
                             </div>

                             <button
                                 type="button"
                                 class=move || if active_tab_id.get() == "spaces" { "chrome-btn spaces-pill active" } else { "chrome-btn spaces-pill" }
                                 title=move || lang.get().work_across_files()
                                 on:click=move |_| set_active_tab_id.set("spaces".to_string())
                             >
                                 {svg_icon(IC_LAYERS, 14, "#f472b6")}
                                 <span>{move || lang.get().work_across_files()}</span>
                             </button>

                             <button
                                 type="button"
                                 class="chrome-btn chrome-btn-outline"
                                 title=tv("Create")
                                 on:click=move |_| create_sample_cb.run(())
                             >
                                 {svg_icon(IC_PLUS, 14, "currentColor")}
                                 <span>{tv("Create")}</span>
                             </button>
                         </div>

                         <div class="chrome-right">
                             <button
                                 type="button"
                                 class="chrome-btn chrome-btn-outline"
                                 title=tv("Command Palette (Ctrl+K)")
                                 on:click=move |_| {
                                     set_palette_query.set(String::new());
                                     set_palette_open.set(true);
                                 }
                             >
                                 {svg_icon(IC_SEARCH, 13, "currentColor")}
                                 <span style="font-size:11.5px;opacity:0.85">{tv("Search")}</span>
                                 <kbd>"Ctrl+K"</kbd>
                             </button>

                             <select
                                 aria-label=tv("Language")
                                 title=move || lang.get().label()
                                 class="lang-select"
                                 on:change=move |ev| {
                                     let val = event_target_value(&ev);
                                     set_lang.set(Lang::from_code(&val));
                                 }
                             >
                                 {Lang::ALL.iter().map(|l| {
                                     let code = l.code();
                                     let upper = code.to_ascii_uppercase();
                                     let lbl = l.label();
                                     view! {
                                         <option value=code title=lbl selected=move || lang.get().code() == code>
                                             {upper}
                                         </option>
                                     }
                                 }).collect_view()}
                             </select>

                             <button
                                 type="button"
                                 class="rail-btn"
                                 title=tv("Keyboard Shortcuts (?)")
                                 on:click=move |_| set_shortcuts_open.set(true)
                             >
                                 {svg_icon(IC_KEYBOARD, 15, "currentColor")}
                             </button>

                             <button
                                 type="button"
                                 class="rail-btn"
                                 title=tv("Toggle Dark / Light theme")
                                 on:click=move |_| set_theme.update(|t| {
                                     *t = if t == "dark" { "light".to_string() } else { "dark".to_string() };
                                 })
                             >
                                 {move || if theme.get() == "dark" {
                                     svg_icon(IC_SUN, 15, "currentColor")
                                 } else {
                                     svg_icon(IC_MOON, 15, "currentColor")
                                 }}
                             </button>
                         </div>
                     </header>

                     // Crash Recovery Banner (if a prior unsaved session exists)
                     <Show when=move || !recoverable_session.get().is_empty() && tabs.get().is_empty()>
                         <div style="display:flex;align-items:center;justify-content:space-between;padding:8px 16px;background:rgba(59,130,246,0.14);border-bottom:1px solid rgba(59,130,246,0.35);font-size:13px">
                             <span>
                                 {tv("Recovered previous session (")}
                                 {move || recoverable_session.get().len()}
                                 {tv(" document tab(s)). Would you like to restore?")}
                             </span>
                             <div style="display:flex;gap:8px">
                                 <button
                                     type="button"
                                     class="btn btn-primary"
                                     on:click=move |_| {
                                         let saved = recoverable_session.get_untracked();
                                         set_recoverable_session.set(Vec::new());
                                         for item in saved {
                                             if item.dirty {
                                                 open_path_as(item.working_path.clone(), None, Some(item));
                                             } else {
                                                 open_path_with_tool(item.original_path, None);
                                             }
                                         }
                                     }
                                 >
                                     {tv("Restore Session")}
                                 </button>
                                 <button
                                     type="button"
                                     class="btn"
                                     on:click=move |_| {
                                         set_recoverable_session.set(Vec::new());
                                         storage_remove(SESSION_STORAGE_KEY);
                                     }
                                 >
                                     {tv("Dismiss")}
                                 </button>
                             </div>
                         </div>
                     </Show>

                     // Main Active View (direct flex child matching styles.css)
                     <div style="flex:1;min-height:0;display:flex;flex-direction:column;overflow:hidden">
                         {move || {
                             let view_id = current_view.get();
                             if view_id == "home" {
                                 view! {
                                     <HomeView
                                         lang=lang
                                         recent_files=recent_files
                                         on_open_file=open_file_dialog
                                         on_open_path=open_path_cb
                                         on_open_spaces=Callback::new(move |_| set_active_tab_id.set("spaces".to_string()))
                                         on_open_all_tools=Callback::new(move |_| set_active_tab_id.set("all_tools".to_string()))
                                         on_toggle_star=toggle_star_cb
                                         on_combine_files=combine_files_cb
                                         on_images_to_pdf=images_to_pdf_cb
                                         on_create_sample=create_sample_cb
                                         on_create_template=create_template_cb
                                         on_quick_action=quick_action_cb
                                     />
                                 }.into_any()
                             } else if view_id == "all_tools" {
                                 view! {
                                     <AllToolsView
                                         lang=lang
                                         active_doc_name=active_doc_name
                                         on_select_tool=select_tool_from_dir
                                         on_back=Callback::new(move |_| set_active_tab_id.set("home".to_string()))
                                     />
                                 }.into_any()
                             } else if view_id == "spaces" {
                                 view! {
                                     <PdfSpacesView
                                         on_open_pdf=open_path_cb
                                         on_status=set_status_msg
                                     />
                                 }.into_any()
                             } else if let Some(mut last_seen) = active_tab_signal.get_untracked() {
                              // While the view closes it must keep its own document and not repeat its tool
                              last_seen.initial_tool = None;
                              let tab_id = view_id.clone();
                              let tab_sig = Signal::derive(move || {
                                  tabs.with(|list| list.iter().find(|t| t.id == tab_id).cloned())
                                      .unwrap_or_else(|| last_seen.clone())
                              });
                                 // These outlive the view: a slow task may finish after the user leaves the tab
                                 let on_apply_edit = app_owner.get_value().with(|| {
                                     let id = view_id.clone();
                                     Callback::new(move |(path, label): (String, String)| {
                                         apply_edit(id.clone(), path, label);
                                     })
                                 });
                                 let on_tool_opened = app_owner.get_value().with(|| {
                                     let id = view_id.clone();
                                     Callback::new(move |()| {
                                         set_tabs.update(|list| {
                                             if let Some(t) = list.iter_mut().find(|t| t.id == id) {
                                                 t.initial_tool = None;
                                             }
                                         });
                                     })
                                 });
                                 view! {
                                     <DocumentStudio
                                         tab=tab_sig
                                         reading_places=reading_places
                                         on_apply_edit=on_apply_edit
       on_tool_opened=on_tool_opened
                                         on_undo=undo_cb
                                         on_redo=redo_cb
                                         on_save=save_cb
                                         on_save_as=save_as_cb
                                         on_open_path=open_path_cb
                                         on_status=set_status_msg
                                     />
                                 }.into_any()
                             } else {
                                 view! {
                                     <HomeView
                                         lang=lang
                                         recent_files=recent_files
                                         on_open_file=open_file_dialog
                                         on_open_path=open_path_cb
                                         on_open_spaces=Callback::new(move |_| set_active_tab_id.set("spaces".to_string()))
                                         on_open_all_tools=Callback::new(move |_| set_active_tab_id.set("all_tools".to_string()))
                                         on_toggle_star=toggle_star_cb
                                         on_combine_files=combine_files_cb
                                         on_images_to_pdf=images_to_pdf_cb
                                         on_create_sample=create_sample_cb
                                         on_create_template=create_template_cb
                                         on_quick_action=quick_action_cb
                                     />
                                 }.into_any()
                             }
                         }}
                     </div>

                     {move || copy_menu.get().map(|(x, y, text)| view! {
                         <div class="copy-menu" style=format!("left:{x}px;top:{y}px")>
                             <button type="button" on:click=move |_| {
                                 let _ = crate::components::document_studio::copy_to_clipboard(&text);
                                 set_copy_menu.set(None);
                             }>
                                 {tv("Copy")}
                             </button>
                         </div>
                     })}

                     // Bottom Status Bar
                     <footer class="status-bar">
                         <span class=move || match status.get().kind {
                             StatusKind::Ok => "status-ok",
                             StatusKind::Err => "status-err",
                             StatusKind::Idle => "",
                         }>
                             {move || tp(&status.get().text)}
                         </span>
                         <span>
                             <Show when=move || matches!(update.get(), NewVersion::Newer(_))>
                                 <button type="button" class="link-btn" on:click=move |_| about_open.set(true)>
                                     {tv("There is a new version")}
                                 </button>
                                 " · "
                             </Show>
                             {format!("Quinti {VERSION} · ")}
                             <kbd>"Ctrl+K"</kbd>{tv(" Command Palette · ")}
                             <kbd>"?"</kbd>{tv(" Shortcuts")}
                         </span>
                     </footer>

                     // Native OS Drag-and-Drop Overlay
                     <Show when=move || drag_hover.get()>
                         <div class="dropzone-overlay">
                             <div class="dropzone-card">
                                 {svg_icon(IC_UPLOAD, 42, "#e5484d")}
                                 <h3>{tv("Drop PDFs, Word, Excel, PowerPoint or images anywhere")}</h3>
                                 <p>{tv("PDF and Word documents open in a new tab · PNG, JPEG, and WebP convert to PDF")}</p>
                             </div>
                         </div>
                     </Show>

                     <Show when=move || about_open.get()>
                         <AboutModal update=update on_close=Callback::new(move |()| about_open.set(false)) />
                     </Show>

                     // Ctrl+K Command Palette Modal
                     <Show when=move || palette_open.get()>
                         <div class="modal-backdrop" on:click=move |_| set_palette_open.set(false)>
                             <div class="modal" style="max-width:580px;width:92%" on:click=move |e| e.stop_propagation()>
                                 <div style="display:flex;align-items:center;gap:10px;padding-bottom:12px;border-bottom:1px solid var(--border)">
                                     {svg_icon(IC_SEARCH, 16, "#94a3b8")}
                                     <input
                                         type="text"
                                         node_ref=crate::components::takes_focus()
                                         placeholder=move || lang.get().command_palette_placeholder()
                                         prop:value=move || palette_query.get()
                                         on:input=move |ev| {
                                             set_palette_query.set(event_target_value(&ev));
                                             palette_pick.set(0);
                                         }
                                         on:keydown=move |ev| {
                                             let found = palette_matches(&palette_query.get_untracked());
                                             let last = found.len().saturating_sub(1);
                                             match ev.key().as_str() {
                                                 "ArrowDown" => palette_pick.update(|n| *n = (*n + 1).min(last)),
                                                 "ArrowUp" => palette_pick.update(|n| *n = n.saturating_sub(1)),
                                                 "Enter" => {
                                                     if let Some(item) = found.get(palette_pick.get_untracked()) {
                                                         run_command(item.id);
                                                     }
                                                 }
                                                 _ => return,
                                             }
                                             ev.prevent_default();
                                         }
                                         style="flex:1;background:transparent;border:none;outline:none;color:var(--text);font-size:15px"
                                     />
                                     <kbd>"Esc"</kbd>
                                 </div>
                                 <div style="max-height:360px;overflow-y:auto;margin-top:8px;display:flex;flex-direction:column;gap:4px">
                                     {move || {
                                         palette_matches(&palette_query.get())
                                             .into_iter()
                                             .enumerate()
                                             .map(|(i, item)| {
                                                 let id = item.id;
                                                 view! {
                                                     <button
                                                         type="button"
                                                         class=move || if palette_pick.get() == i { "tool-row active" } else { "tool-row" }
                                                         node_ref=scrolls_into_view(i)
                                                         style="display:flex;justify-content:space-between;align-items:center;padding:10px 12px;border-radius:8px"
                                                         on:click=move |_| run_command(id)
                                                     >
                                                         <div style="text-align:left">
                                                             <div style="font-weight:600;font-size:13px">{tv(item.title)}</div>
                                                             <div style="font-size:11px;color:var(--text-muted)">{tv(item.subtitle)}</div>
                                                         </div>
                                                         <span style="font-size:11px;padding:2px 8px;border-radius:999px;background:var(--bg-card);border:1px solid var(--border);color:var(--text-muted)">
                                                             {tv(item.badge)}
                                                         </span>
                                                     </button>
                                                 }
                                             })
                                             .collect_view()
                                     }}
                                 </div>
                             </div>
                         </div>
                     </Show>

                     // Keyboard Shortcuts Cheat Sheet Modal
                     <Show when=move || shortcuts_open.get()>
                         <div class="modal-backdrop" on:click=move |_| set_shortcuts_open.set(false)>
                             <div class="modal" style="max-width:540px;width:92%" on:click=move |e| e.stop_propagation()>
                                 <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:14px">
                                     <h3 style="margin:0">{tv("Keyboard Shortcuts")}</h3>
                                     <button type="button" class="mini-btn" on:click=move |_| set_shortcuts_open.set(false)>
                                         {svg_icon(IC_X, 15, "currentColor")}
                                     </button>
                                 </div>
                                 <div style="display:grid;grid-template-columns:1fr 1fr;gap:8px 18px;font-size:13px">
                                     <div><kbd>"Ctrl+K"</kbd>{tv(" Command Palette")}</div>
                                     <div><kbd>"Ctrl+O"</kbd>{tv(" Open PDF")}</div>
                                     <div><kbd>"Ctrl+S"</kbd>" / "<kbd>"Ctrl+Shift+S"</kbd>{tv(" Save / As")}</div>
                                     <div><kbd>"Ctrl+Z"</kbd>" / "<kbd>"Ctrl+Y"</kbd>{tv(" Undo / Redo")}</div>
                                     <div><kbd>"Ctrl+F"</kbd>{tv(" Find in PDF")}</div>
                                     <div><kbd>"Ctrl+D"</kbd>{tv(" Edit Properties")}</div>
                                     <div><kbd>"Ctrl+P"</kbd>{tv(" Print PDF")}</div>
                                     <div><kbd>"F11"</kbd>" / "<kbd>"Ctrl+L"</kbd>{tv(" Presentation Mode")}</div>
                                     <div><kbd>"Ctrl+0"</kbd>" / "<kbd>"1"</kbd>" / "<kbd>"2"</kbd>{tv(" Fit / 100% / Width")}</div>
                                     <div><kbd>{tv("Pinch")}</kbd>" / "<kbd>{tv("Ctrl+Wheel")}</kbd>{tv(" Smooth Zoom")}</div>
                                     <div><kbd>"↑ ↓ ← →"</kbd>" / "<kbd>{tv("Space")}</kbd>{tv(" Scroll & Slides")}</div>
                                     <div><kbd>"Ctrl+Shift+±"</kbd>{tv(" Rotate CW / CCW")}</div>
                                     <div><kbd>"V"</kbd>" / "<kbd>"H"</kbd>" / "<kbd>"E"</kbd>{tv(" Select / Hand / Edit")}</div>
                                     <div><kbd>"T"</kbd>" / "<kbd>"U"</kbd>" / "<kbd>"S"</kbd>" / "<kbd>"D"</kbd>{tv(" Annotate")}</div>
                                     <div><kbd>"F4"</kbd>" / "<kbd>"F8"</kbd>{tv(" Toggle Sidebars")}</div>
                                     <div><kbd>"Ctrl+W"</kbd>" / "<kbd>"?"</kbd>{tv(" Close Tab / Help")}</div>
                                 </div>
                             </div>
                         </div>
                     </Show>
                 </div>
             }
}
