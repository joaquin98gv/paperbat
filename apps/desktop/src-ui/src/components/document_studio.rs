use crate::components::archive_panel::ArchivePanel;
use crate::components::comments_panel::{self, CommentsPanel, kind_label};
use crate::components::edit_ctx::EditCtx;
use crate::components::forms_panel::FormsPanel;
use crate::components::organize_grid_view::OrganizeGridView;
use crate::components::page_loader::{
    Columns, KEEP_AROUND, PageFlow, PageLoader, Wanted, page_at, page_top,
};
use crate::components::print_modal::PrintModal;
use crate::components::signature_modal::SignatureModal;
use crate::components::signatures_panel::SignaturesPanel;
use crate::i18n::{t, tp, tv};
use crate::icons::*;
use crate::tauri_api::{
    self, BookmarkItem, CommentInfo, CompareReport, CropMargins, EditableImageBlock,
    EditableTextBlock, FormFieldInfo, HeaderFooterConfig, NormPoint, NormalizedRect,
    PageEditableContent, PageLink, PageTransform, ParagraphLook, PdfSummary, PreflightReport,
    RgbColor, SearchHit, SignatureInfo, format_bytes,
};
use crate::types::{OpenTab, OrganizeGridItem, StatusKind};
use leptos::prelude::*;
use std::collections::HashMap;
use wasm_bindgen::{JsCast, JsValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StudioToolId {
    Summary,
    Export,
    Edit,
    AddText,
    InsertImage,
    Combine,
    Organize,
    Burst,
    Comment,
    Draw,
    Sign,
    DigitalSign,
    Forms,
    Compress,
    Crop,
    Bates,
    Watermark,
    Stamp,
    Compare,
    Preflight,
    Bookmarks,
    Protect,
    Unlock,
    Redact,
    Sanitize,
    Text,
    Ocr,
    Highlight,
    Print,
}

impl StudioToolId {
    /// Tools without options: they start as soon as they are chosen
    fn acts_at_once(self) -> bool {
        matches!(
            self,
            Self::Ocr
                | Self::InsertImage
                | Self::Compare
                | Self::Sanitize
                | Self::Text
                | Self::Print
        )
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "summary" => Some(Self::Summary),
            name if name.starts_with("export") => Some(Self::Export),
            "edit" => Some(Self::Edit),
            "add_text" => Some(Self::AddText),
            "insert_image" => Some(Self::InsertImage),
            "combine" => Some(Self::Combine),
            "organize" | "insert_blank" => Some(Self::Organize),
            "burst" | "split" => Some(Self::Burst),
            "highlight" => Some(Self::Highlight),
            "comment" => Some(Self::Comment),
            "draw" => Some(Self::Draw),
            "sign" => Some(Self::Sign),
            "forms" => Some(Self::Forms),
            "digital_sign" => Some(Self::DigitalSign),
            "compress" => Some(Self::Compress),
            "crop" => Some(Self::Crop),
            "bates" => Some(Self::Bates),
            "watermark" => Some(Self::Watermark),
            "stamp" => Some(Self::Stamp),
            "compare" => Some(Self::Compare),
            "preflight" => Some(Self::Preflight),
            "bookmarks" => Some(Self::Bookmarks),
            "protect" => Some(Self::Protect),
            "unlock" => Some(Self::Unlock),
            "redact" => Some(Self::Redact),
            "sanitize" => Some(Self::Sanitize),
            "text" => Some(Self::Text),
            "ocr" => Some(Self::Ocr),
            "print" => Some(Self::Print),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuickMode {
    Select,
    Hand,
    EditContent,
    Comment,
    Highlight,
    Draw,
    Text,
    InsertImage,
    Sign,
    Stamp,
    Redact,
    /// Place of a signature made with a certificate
    DigitalSign,
    /// Place of a new form field
    FormField,
}

impl QuickMode {
    fn label(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Hand => "hand",
            Self::EditContent => "edit_content",
            Self::Comment => "comment",
            Self::Highlight => "highlight",
            Self::Draw => "draw",
            Self::Text => "text",
            Self::InsertImage => "insert_image",
            Self::Sign => "sign",
            Self::Stamp => "stamp",
            Self::Redact => "redact",
            Self::DigitalSign => "digital_sign",
            Self::FormField => "form_field",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RightDrawerTab {
    Thumbnails,
    Comments,
    Bookmarks,
    Signatures,
    Forms,
    Preflight,
    Metadata,
    Summary,
    Text,
    Search,
}

#[derive(Debug, Clone, Copy)]
struct StampPreset {
    label: &'static str,
    color: RgbColor,
    css: &'static str,
}

const STAMP_PRESETS: &[StampPreset] = &[
    StampPreset {
        label: "APPROVED",
        color: RgbColor {
            r: 0.08,
            g: 0.58,
            b: 0.25,
        },
        css: "#15803d",
    },
    StampPreset {
        label: "CONFIDENTIAL",
        color: RgbColor {
            r: 0.82,
            g: 0.12,
            b: 0.18,
        },
        css: "#dc2626",
    },
    StampPreset {
        label: "DRAFT",
        color: RgbColor {
            r: 0.15,
            g: 0.38,
            b: 0.85,
        },
        css: "#2563eb",
    },
    StampPreset {
        label: "PAID",
        color: RgbColor {
            r: 0.48,
            g: 0.22,
            b: 0.78,
        },
        css: "#7c3aed",
    },
];

#[derive(Debug, Clone, Copy, PartialEq)]
struct ColorSwatch {
    css: &'static str,
    rgb: RgbColor,
}

const TEXT_COLORS: &[ColorSwatch] = &[
    ColorSwatch {
        css: "#111111",
        rgb: RgbColor {
            r: 0.07,
            g: 0.07,
            b: 0.08,
        },
    },
    ColorSwatch {
        css: "#1d4ed8",
        rgb: RgbColor {
            r: 0.11,
            g: 0.31,
            b: 0.85,
        },
    },
    ColorSwatch {
        css: "#dc2626",
        rgb: RgbColor {
            r: 0.86,
            g: 0.15,
            b: 0.15,
        },
    },
    ColorSwatch {
        css: "#15803d",
        rgb: RgbColor {
            r: 0.08,
            g: 0.50,
            b: 0.24,
        },
    },
];

#[derive(Debug, Clone, Copy)]
enum DragKind {
    Move,
    Resize,
}

#[derive(Debug, Clone, Copy)]
struct DragInteraction {
    kind: DragKind,
    start_x: f32,
    start_y: f32,
    orig: NormalizedRect,
}

fn build_page_items(tab: &OpenTab) -> Vec<OrganizeGridItem> {
    let stamp = js_sys::Date::now() as u64;
    tab.meta
        .pages
        .iter()
        .map(|p| OrganizeGridItem {
            id: format!("pg-{}-{stamp}", p.page_number),
            source_page: p.page_number,
            rotate_delta: 0,
        })
        .collect()
}

fn strip_pdf_ext(name: &str) -> String {
    if name.len() >= 4 && name[name.len() - 4..].eq_ignore_ascii_case(".pdf") {
        name[..name.len() - 4].to_string()
    } else {
        name.to_string()
    }
}

/// Place of something on its page, from fractions of the page.
fn area_style(x: f32, y: f32, width: f32, height: f32) -> String {
    let [x, y, w, h] = [x, y, width, height].map(|v| v * 100.0);
    format!("left:{x:.3}%;top:{y:.3}%;width:{w:.3}%;height:{h:.3}%")
}

fn css_font_family(family: &str) -> &'static str {
    match family {
        "serif" => "'Times New Roman', Times, Georgia, serif",
        "mono" => "'Courier New', Courier, monospace",
        _ => "Helvetica, Arial, sans-serif",
    }
}

/// Measure the browser's natural width (in px at 100px font size) for a PDF text span using
/// a cached offscreen 2D canvas so `.pdf-text-span` can apply an exact `scaleX(...)` transform
/// that locks selection highlights 1:1 onto the rendered PDF glyphs at any zoom or DPI.
fn measure_text_width_at_100px(
    text: &str,
    family: &str,
    is_bold: bool,
    is_italic: bool,
) -> Option<f32> {
    thread_local! {
        static MEASURE_CTX: std::cell::RefCell<Option<web_sys::CanvasRenderingContext2d>> =
            const { std::cell::RefCell::new(None) };
    }
    MEASURE_CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.is_none()
            && let Some(doc) = web_sys::window().and_then(|w| w.document())
            && let Ok(el) = doc.create_element("canvas")
            && let Ok(canvas) = el.dyn_into::<web_sys::HtmlCanvasElement>()
            && let Ok(Some(ctx_obj)) = canvas.get_context("2d")
            && let Ok(ctx) = ctx_obj.dyn_into::<web_sys::CanvasRenderingContext2d>()
        {
            *guard = Some(ctx);
        }
        let ctx = guard.as_ref()?;
        let style = if is_italic { "italic " } else { "" };
        let weight = if is_bold { "700 " } else { "400 " };
        let font_spec = format!("{style}{weight}100px {}", css_font_family(family));
        ctx.set_font(&font_spec);
        ctx.measure_text(text).ok().map(|m| m.width() as f32)
    })
}

/// Horizontal position when the user has not moved the page. It is centered, but while the page
/// almost fits it stays clear of the floating bar on the left.
fn resting_left(viewer: &web_sys::HtmlElement) -> f32 {
    /// Room on both sides of the page, in `.viewer-scroll`
    const SIDES: f32 = 128.0;
    let hidden = (viewer.scroll_width() - viewer.client_width()) as f32;
    (hidden / 2.0).min((hidden - SIDES).max(0.0))
}

pub fn copy_to_clipboard(text: &str) -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    let nav = win.navigator();
    if let Ok(clip) = js_sys::Reflect::get(&nav, &JsValue::from_str("clipboard"))
        && !clip.is_undefined()
        && !clip.is_null()
        && let Ok(write_fn) = js_sys::Reflect::get(&clip, &JsValue::from_str("writeText"))
        && let Ok(func) = write_fn.dyn_into::<js_sys::Function>()
    {
        let _ = func.call1(&clip, &JsValue::from_str(text));
        return true;
    }
    false
}

/// Where the reader was in a document, to return there when its tab is opened again.
#[derive(Clone, Copy)]
pub struct ReadingPlace {
    page_index: usize,
    zoom: f32,
    scroll_top: f32,
    center_dx: f32,
}

#[component]
pub fn DocumentStudio(
    tab: Signal<OpenTab>,
    /// Reading place of every open document, by tab id
    reading_places: StoredValue<HashMap<String, ReadingPlace>>,
    on_apply_edit: Callback<(String, String)>,
    on_tool_opened: Callback<()>,
    on_undo: Callback<()>,
    on_redo: Callback<()>,
    on_save: Callback<()>,
    on_save_as: Callback<()>,
    on_open_path: Callback<String>,
    on_status: Callback<(StatusKind, String)>,
) -> impl IntoView {
    let initial_tab = tab.get_untracked();
    let initial_pages = build_page_items(&initial_tab);
    let saved_place = reading_places.with_value(|m| m.get(&initial_tab.id).copied());
    let initial_zoom = saved_place.map_or(1.2_f32, |p| p.zoom);
    let initial_index = saved_place.map_or(0, |p| {
        p.page_index.min(initial_pages.len().saturating_sub(1))
    });
    let initial_split = format!("1-{}", initial_tab.meta.page_count.clamp(1, 2));

    // Layout & active mode signals
    let (left_open, set_left_open) = signal(true);
    let (active_tool, set_active_tool) = signal::<Option<StudioToolId>>(None);
    let (quick_mode, set_quick_mode) = signal(QuickMode::Select);
    let (right_tab, set_right_tab) = signal::<Option<RightDrawerTab>>(None);
    let (invert_page_dark, set_invert_page_dark) = signal(false);
    let (organize_grid_open, set_organize_grid_open) = signal(false);
    let (presentation_mode, set_presentation_mode) = signal(false);
    let (view_columns, set_view_columns) = signal(
        tauri_api::storage_get("quinti.studio.columns")
            .map(|c| Columns::from_name(&c))
            .unwrap_or_default(),
    );

    // Resizable left & right drawer widths (persisted in localStorage, double-click handle to reset)
    let init_left_w = tauri_api::storage_get("quinti.studio.left_w")
        .and_then(|s| s.parse::<f32>().ok())
        .map(|v| v.clamp(180.0, 480.0))
        .unwrap_or(252.0);
    let init_right_w = tauri_api::storage_get("quinti.studio.right_w")
        .and_then(|s| s.parse::<f32>().ok())
        .map(|v| v.clamp(220.0, 680.0))
        .unwrap_or(288.0);
    let (left_drawer_w, set_left_drawer_w) = signal::<f32>(init_left_w);
    let (right_drawer_w, set_right_drawer_w) = signal::<f32>(init_right_w);
    let (resizing_left, set_resizing_left) = signal(false);
    let (resizing_right, set_resizing_right) = signal(false);
    let resize_anchor = StoredValue::new_local(None::<(f32, f32)>);

    // Editable Document Properties (Ctrl+D)
    let (meta_title, set_meta_title) = signal(initial_tab.meta.title.clone().unwrap_or_default());
    let (meta_author, set_meta_author) =
        signal(initial_tab.meta.author.clone().unwrap_or_default());
    let (meta_subject, set_meta_subject) =
        signal(initial_tab.meta.subject.clone().unwrap_or_default());
    let (meta_keywords, set_meta_keywords) = signal(String::new());

    // Pages & render state
    let (pages, set_pages) = signal::<Vec<OrganizeGridItem>>(initial_pages);
    let (dirty_order, set_dirty_order) = signal(false);
    let (active_index, set_active_index) = signal::<usize>(initial_index);
    let (zoom, set_zoom) = signal::<f32>(initial_zoom);
    let (visual_zoom, set_visual_zoom) = signal::<f32>(initial_zoom);
    let zoom_debounce_id = StoredValue::new_local(None::<i32>);
    let pinch_start_dist = StoredValue::new_local(None::<f64>);
    let pinch_start_zoom = StoredValue::new_local(initial_zoom);
    let loader = PageLoader::new(on_status);
    // First and last page currently on screen
    let (visible_range, set_visible_range) = signal::<(usize, usize)>((0, 0));
    let (thumbnails, set_thumbnails) = signal::<HashMap<u32, String>>(HashMap::new());
    let (busy, set_busy) = signal(false);

    // Tool configuration parameters
    let (split_spec, set_split_spec) = signal(initial_split);
    let (burst_size, set_burst_size) = signal::<u32>(1);
    let (compress_preset, set_compress_preset) = signal("balanced".to_string());
    let (export_format, set_export_format) = signal("docx".to_string());
    let (password_input, set_password_input) = signal(String::new());
    let (watermark_text, set_watermark_text) = signal(t("CONFIDENTIAL").to_string());
    let (watermark_opacity, set_watermark_opacity) = signal::<f32>(0.2);
    let (crop_margin_pct, set_crop_margin_pct) = signal::<u32>(5);
    let (header_text, set_header_text) = signal(String::new());
    let (footer_text, set_footer_text) = signal(String::new());
    let (include_page_nums, set_include_page_nums) = signal(true);
    let (bates_prefix, set_bates_prefix) = signal("DOC-".to_string());

    // Interactive overlays
    let (sig_modal_open, set_sig_modal_open) = signal(false);
    let (pending_sig, set_pending_sig) = signal::<Option<String>>(None);
    let (pending_insert_image, set_pending_insert_image) = signal::<Option<String>>(None);
    let (overlay_rect, set_overlay_rect) = signal(NormalizedRect {
        x: 0.54,
        y: 0.72,
        width: 0.28,
        height: 0.09,
    });
    let (text_draft, set_text_draft) = signal(t("Reviewed by Quinti").to_string());
    let (text_size, set_text_size) = signal::<f32>(14.0);
    let (text_pos, set_text_pos) = signal(NormPoint { x: 0.12, y: 0.15 });
    let (redact_query, set_redact_query) = signal(String::new());
    let (note_comment, set_note_comment) =
        signal(t("Please double-check this section.").to_string());
    let (note_pos, set_note_pos) = signal(NormPoint { x: 0.20, y: 0.22 });
    let (stamp_index, set_stamp_index) = signal::<usize>(0);

    // Freehand ink drawing
    let (ink_strokes, set_ink_strokes) = signal::<Vec<Vec<NormPoint>>>(Vec::new());
    let drawing_ink = StoredValue::new(false);
    let (ink_color, set_ink_color) = signal(TEXT_COLORS[2]);

    // Search, Summary, Compare, Bookmarks, Forms, Preflight & Extracted Text
    let (search_query, set_search_query) = signal(String::new());
    let (search_hits, set_search_hits) = signal::<Vec<SearchHit>>(Vec::new());
    let (extracted_text, set_extracted_text) = signal::<Option<String>>(None);
    let (summary, set_summary) = signal::<Option<PdfSummary>>(None);
    let (compare_report, set_compare_report) = signal::<Option<CompareReport>>(None);
    let (bookmarks, set_bookmarks) = signal::<Option<Vec<BookmarkItem>>>(None);
    let (form_fields, set_form_fields) = signal::<Option<Vec<FormFieldInfo>>>(None);
    let (form_draft, set_form_draft) = signal::<HashMap<String, String>>(HashMap::new());
    let (preflight, set_preflight) = signal::<Option<PreflightReport>>(None);

    let (links, set_links) = signal::<HashMap<u32, Vec<PageLink>>>(HashMap::new());
    let (comments, set_comments) = signal::<Option<Vec<CommentInfo>>>(None);
    let selected_comment = RwSignal::new(None::<String>);
    let (signatures, set_signatures) = signal::<Option<Vec<SignatureInfo>>>(None);
    let ctx = EditCtx {
        tab,
        busy,
        set_busy,
        on_apply_edit,
        on_status,
    };

    // In-place Edit Mode state
    let (editable_content, set_editable_content) = signal::<Option<PageEditableContent>>(None);
    let (selected_text_block, set_selected_text_block) = signal::<Option<EditableTextBlock>>(None);
    let (selected_image_block, set_selected_image_block) =
        signal::<Option<EditableImageBlock>>(None);
    let (edit_block_value, set_edit_block_value) = signal(String::new());
    let (edit_block_font_size, set_edit_block_font_size) = signal::<f32>(12.0);
    let (edit_block_bold, set_edit_block_bold) = signal(false);
    let (edit_block_color, set_edit_block_color) = signal(TEXT_COLORS[0]);
    // Text keeps its colour unless another one is picked
    let (edit_color_picked, set_edit_color_picked) = signal(false);
    let (edit_paragraphs, set_edit_paragraphs) = signal(true);
    let (find_text_val, set_find_text_val) = signal(String::new());
    let (replace_text_val, set_replace_text_val) = signal(String::new());

    // DOM refs & non-reactive tracking values
    let search_input_ref = NodeRef::<leptos::html::Input>::new();
    let page_jump_ref = NodeRef::<leptos::html::Input>::new();
    let viewer_ref = NodeRef::<leptos::html::Div>::new();
    let stage_ref = NodeRef::<leptos::html::Div>::new();
    let drag_interaction = StoredValue::new(None::<DragInteraction>);
    let hand_pan_origin = StoredValue::new(None::<(i32, i32, i32, i32)>);

    // Continuous scrolling: where the viewer is, and at which zoom that position was measured
    let last_scroll_top = StoredValue::new(0.0_f32);
    let last_center_dx = StoredValue::new(0.0_f32);
    let view_zoom = StoredValue::new(initial_zoom);
    // Position set by the app itself; its scroll event must not pick another active page
    let own_scroll_top = StoredValue::new(None::<i32>);
    // Page that became active by scrolling or clicking, so the viewer must not move to it
    let active_in_place = StoredValue::new(None::<usize>);
    let last_active = StoredValue::new(None::<usize>);
    let show_whole_page = StoredValue::new(false);
    // The scroller may be reused from the previous document and still hold its position
    let viewer_placed = StoredValue::new(false);

    let last_file_path = StoredValue::new(initial_tab.meta.file_path.clone());
    let inspect_gen = StoredValue::new(0u64);
    let thumb_gen = StoredValue::new(0u64);

    // Derived active page item & source page
    let current_source_page = Signal::derive(move || {
        let idx = active_index.get();
        pages
            .with(|list| list.get(idx).map(|p| p.source_page))
            .unwrap_or(1)
    });

    // Helper: activate interactive quick mode
    let activate_mode = move |mode: QuickMode| {
        set_quick_mode.set(mode);
        set_selected_text_block.set(None);
        set_selected_image_block.set(None);
        match mode {
            QuickMode::Sign => set_sig_modal_open.set(true),
            QuickMode::Highlight => set_overlay_rect.set(NormalizedRect {
                x: 0.14,
                y: 0.25,
                width: 0.42,
                height: 0.045,
            }),
            QuickMode::Redact => set_overlay_rect.set(NormalizedRect {
                x: 0.14,
                y: 0.30,
                width: 0.34,
                height: 0.05,
            }),
            QuickMode::Stamp => set_overlay_rect.set(NormalizedRect {
                x: 0.56,
                y: 0.12,
                width: 0.28,
                height: 0.075,
            }),
            QuickMode::DigitalSign => set_overlay_rect.set(NormalizedRect {
                x: 0.54,
                y: 0.80,
                width: 0.36,
                height: 0.09,
            }),
            QuickMode::FormField => set_overlay_rect.set(NormalizedRect {
                x: 0.14,
                y: 0.20,
                width: 0.40,
                height: 0.03,
            }),
            QuickMode::Draw => set_ink_strokes.set(Vec::new()),
            _ => {}
        }
    };

    // Helper: rotate a page in the local page list
    let rotate_page = move |idx: usize| {
        set_pages.update(|list| {
            if let Some(p) = list.get_mut(idx) {
                p.rotate_delta = (p.rotate_delta + 90) % 360;
            }
        });
        set_dirty_order.set(true);
    };

    let move_page = move |idx: usize, dir: isize| {
        let len = pages.with_untracked(Vec::len);
        let target = idx as isize + dir;
        if target < 0 || target as usize >= len {
            return;
        }
        let target = target as usize;
        set_pages.update(|list| {
            list.swap(idx, target);
        });
        set_active_index.set(target);
        set_dirty_order.set(true);
    };

    let delete_page = move |idx: usize| {
        let len = pages.with_untracked(Vec::len);
        if len <= 1 {
            return;
        }
        set_pages.update(|list| {
            if idx < list.len() {
                list.remove(idx);
            }
        });
        set_active_index.update(|c| {
            let max_idx = len.saturating_sub(2);
            if *c > max_idx {
                *c = max_idx;
            }
        });
        set_dirty_order.set(true);
    };

    // Asked for from another screen: it runs once everything below is ready
    let (tool_to_run, set_tool_to_run) = signal(None::<StudioToolId>);

    let run_ocr = move || {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        set_busy.set(true);
        on_status.run((
            StatusKind::Idle,
            "Recognizing text… this may take a while.".to_string(),
        ));
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("ocr").await {
                Ok(out) => match tauri_api::ocr_pdf(&path, "es", &out).await {
                    Ok(r) => on_apply_edit.run((
                        out,
                        format!(
                            "Recognized {} word(s) on {} page(s)",
                            r.words,
                            r.pages.len()
                        ),
                    )),
                    Err(err) => on_status.run((StatusKind::Err, err)),
                },
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    // Sync pages and reset caches whenever a new PDF path / snapshot arrives
    Effect::new(move |_| {
        let current = tab.get();
        let path = current.meta.file_path.clone();
        if path != last_file_path.get_value() {
            last_file_path.set_value(path);
            let new_pages = build_page_items(&current);
            let page_count = current.meta.page_count;
            if pages.with_untracked(Vec::len) != new_pages.len() {
                loader.clear();
            }
            set_pages.set(new_pages);
            set_dirty_order.set(false);
            set_active_index.update(|cur| {
                let max_idx = (page_count as usize).saturating_sub(1);
                if *cur > max_idx {
                    *cur = max_idx;
                }
            });
            set_thumbnails.set(HashMap::new());
            set_extracted_text.set(None);
            set_summary.set(None);
            set_bookmarks.set(None);
            set_form_fields.set(None);
            set_preflight.set(None);
            set_ink_strokes.set(Vec::new());
            set_editable_content.set(None);
            set_selected_text_block.set(None);
            set_selected_image_block.set(None);
            set_split_spec.set(format!("1-{}", page_count.clamp(1, 2)));
        }

        // React to initial_tool routed from Home / AllToolsView / Command Palette
        if current.initial_tool.is_some() {
            on_tool_opened.run(());
            if let Some(tool_name) = current.initial_tool.as_deref()
                && let Some(tool) = StudioToolId::from_name(tool_name)
            {
                on_status.run((StatusKind::Idle, "Ready".to_string()));
                if tool.acts_at_once() {
                    set_active_tool.set(None);
                    set_tool_to_run.set(Some(tool));
                    return;
                }
                set_active_tool.set(Some(tool));
                set_left_open.set(true);
                match tool {
                    StudioToolId::Organize => set_organize_grid_open.set(true),
                    StudioToolId::Sign => {
                        set_quick_mode.set(QuickMode::Sign);
                        set_sig_modal_open.set(true);
                    }
                    StudioToolId::Edit => set_quick_mode.set(QuickMode::EditContent),
                    StudioToolId::AddText => set_quick_mode.set(QuickMode::Text),
                    StudioToolId::Comment => set_quick_mode.set(QuickMode::Comment),
                    StudioToolId::Draw => set_quick_mode.set(QuickMode::Draw),
                    StudioToolId::Redact => {
                        set_quick_mode.set(QuickMode::Redact);
                        set_overlay_rect.set(NormalizedRect {
                            x: 0.14,
                            y: 0.30,
                            width: 0.34,
                            height: 0.05,
                        });
                    }
                    StudioToolId::Stamp => {
                        set_quick_mode.set(QuickMode::Stamp);
                        set_overlay_rect.set(NormalizedRect {
                            x: 0.56,
                            y: 0.12,
                            width: 0.28,
                            height: 0.075,
                        });
                    }
                    StudioToolId::Highlight => {
                        set_quick_mode.set(QuickMode::Highlight);
                        set_overlay_rect.set(NormalizedRect {
                            x: 0.14,
                            y: 0.30,
                            width: 0.34,
                            height: 0.05,
                        });
                    }
                    StudioToolId::Export => {
                        if let Some(format) = tool_name.strip_prefix("export_") {
                            let format = if format == "images" { "png" } else { format };
                            set_export_format.set(format.to_string());
                        }
                    }
                    StudioToolId::DigitalSign => {
                        set_right_tab.set(Some(RightDrawerTab::Signatures))
                    }
                    StudioToolId::Forms => set_right_tab.set(Some(RightDrawerTab::Forms)),
                    StudioToolId::Bookmarks => set_right_tab.set(Some(RightDrawerTab::Bookmarks)),
                    StudioToolId::Preflight => set_right_tab.set(Some(RightDrawerTab::Preflight)),
                    StudioToolId::Summary => set_right_tab.set(Some(RightDrawerTab::Summary)),
                    _ => {}
                }
            }
        }
    });

    // Size of every page at 100 %, in the order shown
    let page_dims = Memo::new(move |_| {
        let from_file: HashMap<u32, (f32, f32)> = tab.with(|t| {
            t.meta
                .pages
                .iter()
                .map(|p| (p.page_number, (p.width_pt, p.height_pt)))
                .collect()
        });
        let sizes = loader.sizes.with(|drawn| {
            pages.with(|list| {
                list.iter()
                    .map(|p| {
                        let (w, h) = drawn
                            .get(&p.source_page)
                            .or_else(|| from_file.get(&p.source_page))
                            .copied()
                            .unwrap_or((595.0, 842.0));
                        if p.rotate_delta % 180 == 0 {
                            (w, h)
                        } else {
                            (h, w)
                        }
                    })
                    .collect::<Vec<_>>()
            })
        });
        // Slides are shown one by one
        let columns = if presentation_mode.get() {
            Columns::One
        } else {
            view_columns.get()
        };
        PageFlow { sizes, columns }
    });

    // Load the pages on screen first, then their neighbours
    Effect::new(move |_| {
        let path = tab.with(|t| t.meta.file_path.clone());
        let (first, last) = visible_range.get();
        let zoom = zoom.get();
        let wanted = pages.with(|list| {
            let source = |i: usize| list.get(i).map(|p| p.source_page);
            let near = (first..=last)
                .chain([last + 1, last + 2])
                .chain(first.checked_sub(1));
            let keep = first.saturating_sub(KEEP_AROUND)..=last + KEEP_AROUND;
            Wanted {
                path,
                zoom,
                pages: near.filter_map(source).collect(),
                keep: keep.filter_map(source).collect(),
            }
        });
        loader.request(wanted);
    });

    let update_visible_range = move || {
        let Some(el) = viewer_ref.try_get_untracked().flatten() else {
            return;
        };
        let top = el.scroll_top() as f32;
        let z = visual_zoom.get_untracked();
        let range = page_dims.with_untracked(|d| {
            (page_at(d, z, top).0, {
                let (last, _) = page_at(d, z, top + el.client_height() as f32);
                d.row(d.row_of(last)).end.saturating_sub(1)
            })
        });
        if visible_range.get_untracked() != range {
            set_visible_range.set(range);
        }
    };

    let scroll_viewer_to = move |top: f32| {
        if let Some(el) = viewer_ref.try_get_untracked().flatten() {
            el.set_scroll_top(top.round() as i32);
            viewer_placed.set_value(true);
            own_scroll_top.set_value(Some(el.scroll_top()));
            last_scroll_top.set_value(el.scroll_top() as f32);
            update_visible_range();
        }
    };

    let scroll_to_page = move |idx: usize| {
        // Runs on the next frame, when the document may already be closed
        let Some(z) = visual_zoom.try_get_untracked() else {
            return;
        };
        let top = page_dims.with_untracked(|d| match d.row_of(idx) {
            0 => 0.0,
            _ => page_top(d, z, idx) - 12.0,
        });
        scroll_viewer_to(top);
    };

    let activate_in_place = move |idx: usize| {
        if active_index.get_untracked() != idx {
            active_in_place.set_value(Some(idx));
            set_active_index.set(idx);
        }
    };

    // Bring the active page into view when it changes by any means other than scrolling
    Effect::new(move |_| {
        let idx = active_index.get();
        let in_place = active_in_place.get_value() == Some(idx);
        active_in_place.set_value(None);
        if last_active.get_value() == Some(idx) {
            return;
        }
        let first_run = last_active.get_value().is_none();
        last_active.set_value(Some(idx));
        if first_run && let Some(place) = saved_place {
            request_animation_frame(move || {
                scroll_viewer_to(place.scroll_top);
                if let Some(el) = viewer_ref.try_get_untracked().flatten() {
                    let middle = resting_left(&el);
                    el.set_scroll_left((middle + place.center_dx).round() as i32);
                    last_center_dx.set_value(place.center_dx);
                }
            });
        } else if !in_place {
            request_animation_frame(move || scroll_to_page(idx));
        }
    });

    // Changing the number of columns moves the pages: go on with the same one
    Effect::new(move |previous: Option<Columns>| {
        let columns = view_columns.get();
        if previous.is_some_and(|p| p != columns) {
            tauri_api::storage_set("quinti.studio.columns", columns.name());
            request_animation_frame(move || scroll_to_page(active_index.get_untracked()));
        }
        columns
    });

    // Zooming keeps the point at the middle of the screen where it was
    Effect::new(move |_| {
        visual_zoom.track();
        page_dims.track();
        request_animation_frame(move || {
            let Some(el) = viewer_ref.try_get_untracked().flatten() else {
                return;
            };
            let (from, to) = (view_zoom.get_value(), visual_zoom.get_untracked());
            let whole_page = show_whole_page.get_value();
            show_whole_page.set_value(false);
            if whole_page {
                view_zoom.set_value(to);
                scroll_to_page(active_index.get_untracked());
            } else if from != to {
                view_zoom.set_value(to);
                let half = el.client_height() as f32 / 2.0;
                let old_top = last_scroll_top.get_value();
                let dx = last_center_dx.get_value() * to / from;
                let top = page_dims.with_untracked(|d| {
                    let (idx, part) = page_at(d, from, old_top + half);
                    let height = d.row_height(d.row_of(idx)) * to;
                    page_top(d, to, idx) + part * height - half
                });
                scroll_viewer_to(if old_top < 1.0 { 0.0 } else { top });
                let left = resting_left(&el) + dx;
                el.set_scroll_left(left.round() as i32);
                last_center_dx.set_value(dx);
            } else {
                update_visible_range();
            }
        });
    });

    let place_id = initial_tab.id.clone();
    on_cleanup(move || {
        if viewer_placed.try_get_value() != Some(true) {
            return;
        }
        let place = ReadingPlace {
            page_index: active_index.get_untracked(),
            zoom: view_zoom.get_value(),
            scroll_top: last_scroll_top.get_value(),
            center_dx: last_center_dx.get_value(),
        };
        reading_places.update_value(|m| {
            m.insert(place_id, place);
        });
    });

    let resize_handle = window_event_listener(leptos::ev::resize, move |_| update_visible_range());
    on_cleanup(move || resize_handle.remove());

    let on_viewer_scroll = move |_: leptos::ev::Event| {
        let Some(el) = viewer_ref.try_get_untracked().flatten() else {
            return;
        };
        let z = visual_zoom.get_untracked();
        // Mid-zoom the browser may clamp the position; the zoom effect restores it
        if view_zoom.get_value() != z || !viewer_placed.get_value() {
            return;
        }
        let (top, view_h) = (el.scroll_top(), el.client_height());
        last_scroll_top.set_value(top as f32);
        last_center_dx.set_value(el.scroll_left() as f32 - resting_left(&el));
        update_visible_range();
        if own_scroll_top
            .get_value()
            .is_some_and(|own| (own - top).abs() <= 1)
        {
            return;
        }
        own_scroll_top.set_value(None);

        let count = pages.with_untracked(Vec::len);
        let active = active_index.get_untracked();
        let (start, end) = (top as f32, (top + view_h) as f32);
        let mode = quick_mode.get_untracked();
        if !matches!(mode, QuickMode::Select | QuickMode::Hand) {
            // Whatever is being placed stays on its page while that page is reasonably in view
            if mode == QuickMode::Draw && !ink_strokes.with_untracked(Vec::is_empty) {
                return;
            }
            let shown = page_dims.with_untracked(|d| {
                let page_start = page_top(d, z, active);
                let page_end =
                    page_start + d.sizes.get(active).map(|s| s.1 * z).unwrap_or_default();
                page_end.min(end) - page_start.max(start)
            });
            if shown > view_h as f32 * 0.2 {
                return;
            }
        }
        let idx = if top <= 1 {
            0
        } else if top + view_h >= el.scroll_height() - 1 {
            count.saturating_sub(1)
        } else {
            page_dims.with_untracked(|d| page_at(d, z, (start + end) / 2.0).0)
        };
        // Of two pages side by side, either may be the active one
        if page_dims.with_untracked(|d| d.row_of(idx) != d.row_of(active)) {
            activate_in_place(idx);
        }
    };

    // Find the editable text & images of the active page for Edit PDF Content mode
    // (the selectable text of every visible page comes from the page loader).
    Effect::new(move |prev_page: Option<u32>| {
        let mode = quick_mode.get();
        let path = tab.with(|t| t.meta.file_path.clone());
        let page_num = current_source_page.get();
        let my_gen = inspect_gen.get_value().wrapping_add(1);
        inspect_gen.set_value(my_gen);
        set_selected_text_block.set(None);
        set_selected_image_block.set(None);
        if prev_page != Some(page_num) {
            set_editable_content.set(None);
        }
        if mode != QuickMode::EditContent {
            return page_num;
        }

        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::inspect_page_elements(&path, page_num).await {
                Ok(res) => {
                    if inspect_gen.try_get_value() != Some(my_gen) {
                        return;
                    }
                    let txt_n = res.text_blocks.len();
                    let img_n = res.image_blocks.len();
                    set_editable_content.set(Some(res));
                    if mode == QuickMode::EditContent {
                        if txt_n == 0 && img_n == 0 {
                            on_status.run((
                                StatusKind::Idle,
                                "No vector text/image objects on this page (possibly a flat scan). Use Add Text or Redact."
                                    .to_string(),
                            ));
                        } else {
                            on_status.run((
                                StatusKind::Ok,
                                format!(
                                    "In-Place Edit: {txt_n} text block(s) & {img_n} image(s) detected. Click any box to edit live."
                                ),
                            ));
                        }
                    }
                }
                Err(err) => {
                    if inspect_gen.try_get_value() == Some(my_gen) && mode == QuickMode::EditContent
                    {
                        on_status.run((
                            StatusKind::Err,
                            format!("Could not inspect page content: {err}"),
                        ));
                    }
                }
            }
        });
        page_num
    });

    // Lazy-load thumbnails when Thumbnail drawer or Organize Grid opens
    Effect::new(move |_| {
        let rtab = right_tab.get();
        let grid_open = organize_grid_open.get();
        let (path, page_count) = tab.with(|t| (t.meta.file_path.clone(), t.meta.page_count));
        if rtab != Some(RightDrawerTab::Thumbnails) && !grid_open {
            return;
        }
        let my_gen = thumb_gen.get_value().wrapping_add(1);
        thumb_gen.set_value(my_gen);
        let cap = page_count.min(40);

        wasm_bindgen_futures::spawn_local(async move {
            for p in 1..=cap {
                if thumb_gen.try_get_value() != Some(my_gen) {
                    return;
                }
                if thumbnails.try_with_untracked(|m| m.contains_key(&p)) != Some(false) {
                    continue;
                }
                if let Ok(t) = tauri_api::render_page(&path, p, 0.34).await {
                    if thumb_gen.try_get_value() != Some(my_gen) {
                        return;
                    }
                    set_thumbnails.update(|m| {
                        m.insert(p, t.data_url);
                    });
                }
            }
        });
    });

    // Auto-load right drawer inspector data (Bookmarks, Forms, Preflight, Summary)
    Effect::new(move |_| {
        let rtab = right_tab.get();
        let path = tab.with(|t| t.meta.file_path.clone());
        match rtab {
            Some(RightDrawerTab::Bookmarks) if bookmarks.with_untracked(Option::is_none) => {
                wasm_bindgen_futures::spawn_local(async move {
                    match tauri_api::list_bookmarks(&path).await {
                        Ok(list) => set_bookmarks.set(Some(list)),
                        Err(err) => on_status.run((StatusKind::Err, err)),
                    }
                });
            }
            Some(RightDrawerTab::Forms) if form_fields.with_untracked(Option::is_none) => {
                wasm_bindgen_futures::spawn_local(async move {
                    match tauri_api::list_form_fields(&path).await {
                        Ok(fields) => {
                            let mut init = HashMap::new();
                            for f in &fields {
                                init.insert(f.name.clone(), f.value.clone());
                            }
                            set_form_draft.set(init);
                            set_form_fields.set(Some(fields));
                        }
                        Err(err) => on_status.run((StatusKind::Err, err)),
                    }
                });
            }
            Some(RightDrawerTab::Preflight) if preflight.with_untracked(Option::is_none) => {
                wasm_bindgen_futures::spawn_local(async move {
                    match tauri_api::preflight_audit(&path).await {
                        Ok(rep) => set_preflight.set(Some(rep)),
                        Err(err) => on_status.run((StatusKind::Err, err)),
                    }
                });
            }
            Some(RightDrawerTab::Summary) if summary.with_untracked(Option::is_none) => {
                wasm_bindgen_futures::spawn_local(async move {
                    match tauri_api::summarize_pdf(&path, 5).await {
                        Ok(sum) => set_summary.set(Some(sum)),
                        Err(err) => on_status.run((StatusKind::Err, err)),
                    }
                });
            }
            _ => {}
        }
    });

    // Links and comments belong to the pages, so they are read with every version of the file
    let file_path = Memo::new(move |_| tab.with(|t| t.meta.file_path.clone()));
    Effect::new(move |_| {
        let path = file_path.get();
        wasm_bindgen_futures::spawn_local(async move {
            let is_current =
                |path: &String| file_path.try_with_untracked(|p| p == path).unwrap_or(false);
            let found = tauri_api::list_links(&path).await.unwrap_or_default();
            if !is_current(&path) {
                return;
            }
            set_links.set(found);
            let found = tauri_api::list_comments(&path).await;
            if !is_current(&path) {
                return;
            }
            match found {
                Ok(list) => set_comments.set(Some(list)),
                Err(err) => {
                    set_comments.set(Some(Vec::new()));
                    on_status.run((StatusKind::Err, err));
                }
            }
            let found = tauri_api::list_signatures(&path).await.unwrap_or_default();
            if !is_current(&path) {
                return;
            }
            if !found.is_empty() && tab.with_untracked(|t| t.undo_stack.is_empty()) {
                on_status.run((
                    StatusKind::Idle,
                    "This document is digitally signed: changing it breaks the signature."
                        .to_string(),
                ));
            }
            set_signatures.set(Some(found));
        });
    });

    let go_to_source_page = move |page: u32| {
        if let Some(idx) = pages.with_untracked(|l| l.iter().position(|p| p.source_page == page)) {
            set_active_index.set(idx);
        }
    };

    let page_transforms = move || -> Vec<PageTransform> {
        pages.with_untracked(|list| {
            list.iter()
                .map(|p| PageTransform {
                    source_page: p.source_page,
                    rotate_delta: p.rotate_delta,
                })
                .collect()
        })
    };

    // Document shown in the print window
    let (print_file, set_print_file) = signal(None::<String>);
    let print_document = move || {
        if print_file.with_untracked(Option::is_some) {
            return;
        }
        let path = ctx.path();
        // Pages turned or moved but not applied yet are printed as they are seen
        let changed = dirty_order.get_untracked().then(page_transforms);
        on_status.run((StatusKind::Idle, "Preparing to print…".to_string()));
        wasm_bindgen_futures::spawn_local(async move {
            let ready = match changed {
                None => Ok(path),
                Some(transforms) => match tauri_api::create_temp_output("print").await {
                    Ok(out) => tauri_api::save_organized(&path, &transforms, &out)
                        .await
                        .map(|_| out),
                    Err(err) => Err(err),
                },
            };
            match ready {
                Ok(path) => {
                    on_status.run((StatusKind::Idle, "Ready".to_string()));
                    set_print_file.set(Some(path));
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
        });
    };

    // Keyboard shortcuts scoped to DocumentStudio (cleaned up cleanly on unmount)
    let key_handle =
        window_event_listener(leptos::ev::keydown, move |e: web_sys::KeyboardEvent| {
            let tag = e
                .target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                .map(|el| el.tag_name())
                .unwrap_or_default();
            let typing = tag == "INPUT" || tag == "TEXTAREA" || tag == "SELECT";
            let ctrl = e.ctrl_key() || e.meta_key();
            let key = e.key();
            // The print window has its own controls
            if key != "Escape" && print_file.with_untracked(Option::is_some) {
                if ctrl && key.eq_ignore_ascii_case("p") {
                    e.prevent_default();
                }
                return;
            }

            if ctrl && key.eq_ignore_ascii_case("f") {
                e.prevent_default();
                if let Some(el) = search_input_ref.get_untracked() {
                    let _ = el.focus();
                }
                return;
            }
            if ctrl && e.shift_key() && (key == "=" || key == "+") {
                e.prevent_default();
                rotate_page(active_index.get_untracked());
                return;
            }
            if ctrl && e.shift_key() && (key == "-" || key == "_") {
                e.prevent_default();
                let idx = active_index.get_untracked();
                set_pages.update(|list| {
                    if let Some(p) = list.get_mut(idx) {
                        p.rotate_delta = (p.rotate_delta + 270) % 360;
                    }
                });
                set_dirty_order.set(true);
                return;
            }
            if ctrl && (key == "=" || key == "+") {
                e.prevent_default();
                set_zoom.update(|z| {
                    let snapped = (*z * 10.0).round() / 10.0;
                    *z = (snapped + 0.10).clamp(0.3, 4.0);
                });
                return;
            }
            if ctrl && key == "-" {
                e.prevent_default();
                set_zoom.update(|z| {
                    let snapped = (*z * 10.0).round() / 10.0;
                    *z = (snapped - 0.10).clamp(0.3, 4.0);
                });
                return;
            }
            if key == "F11" || (ctrl && key.eq_ignore_ascii_case("l")) {
                e.prevent_default();
                let next_pres = !presentation_mode.get_untracked();
                set_presentation_mode.set(next_pres);
                if next_pres {
                    set_left_open.set(false);
                    set_right_tab.set(None);
                } else {
                    set_left_open.set(true);
                }
                wasm_bindgen_futures::spawn_local(async {
                    let _ = tauri_api::toggle_fullscreen().await;
                });
                return;
            }
            if ctrl && key.eq_ignore_ascii_case("p") {
                e.prevent_default();
                print_document();
                return;
            }
            if ctrl && key.eq_ignore_ascii_case("d") {
                e.prevent_default();
                set_right_tab.update(|t| {
                    *t = if *t == Some(RightDrawerTab::Metadata) {
                        None
                    } else {
                        Some(RightDrawerTab::Metadata)
                    };
                });
                return;
            }
            if ctrl && e.shift_key() && key.eq_ignore_ascii_case("n") {
                e.prevent_default();
                if let Some(el) = page_jump_ref.get_untracked() {
                    let _ = el.focus();
                    el.select();
                }
                return;
            }
            if ctrl && e.shift_key() && key.eq_ignore_ascii_case("r") {
                e.prevent_default();
                rotate_page(active_index.get_untracked());
                return;
            }
            if key == "F4" {
                e.prevent_default();
                set_left_open.update(|o| *o = !*o);
                return;
            }
            if key == "F8" {
                e.prevent_default();
                set_right_tab.update(|t| {
                    *t = if t.is_some() {
                        None
                    } else {
                        Some(RightDrawerTab::Thumbnails)
                    };
                });
                return;
            }
            if ctrl && key == "1" {
                e.prevent_default();
                set_zoom.set(1.0);
                return;
            }
            if ctrl && key == "2" {
                e.prevent_default();
                // Dynamic Fit Width based on viewer viewport & PDF page width
                let fit_w = viewer_ref
                    .get_untracked()
                    .map(|el| {
                        let vw = (el.client_width() as f32 - 132.0).max(240.0);
                        let active = active_index.get_untracked();
                        let (pw, _) = page_dims.with_untracked(|d| d.row_size(active));
                        (vw / pw).clamp(0.4, 3.0)
                    })
                    .unwrap_or(1.35);
                set_zoom.set(fit_w);
                return;
            }
            if ctrl && key == "0" {
                e.prevent_default();
                // Dynamic Fit Page (ideal for PowerPoint 16:9 slide PDFs)
                let fit_p = viewer_ref
                    .get_untracked()
                    .map(|el| {
                        let vw = (el.client_width() as f32 - 132.0).max(240.0);
                        let vh = (el.client_height() as f32 - 48.0).max(240.0);
                        let active = active_index.get_untracked();
                        let (pw, ph) = page_dims.with_untracked(|d| d.row_size(active));
                        let sx = vw / pw;
                        let sy = vh / ph;
                        sx.min(sy).clamp(0.4, 3.0)
                    })
                    .unwrap_or(1.15);
                show_whole_page.set_value(true);
                set_zoom.set(fit_p);
                return;
            }
            if key == "Escape" {
                if print_file.with_untracked(Option::is_some) {
                    set_print_file.set(None);
                    return;
                }
                if presentation_mode.get_untracked() {
                    set_presentation_mode.set(false);
                    set_left_open.set(true);
                    wasm_bindgen_futures::spawn_local(async {
                        let _ = tauri_api::toggle_fullscreen().await;
                    });
                    return;
                }
                set_quick_mode.set(QuickMode::Select);
                set_selected_text_block.set(None);
                set_selected_image_block.set(None);
                set_pending_sig.set(None);
                set_pending_insert_image.set(None);
                set_ink_strokes.set(Vec::new());
                set_compare_report.set(None);
                set_organize_grid_open.set(false);
                return;
            }
            if typing || ctrl {
                return;
            }

            let page_len = pages.with_untracked(Vec::len);
            // Pages side by side are passed together
            let go_next_page = || {
                let cur = active_index.get_untracked();
                let next = page_dims.with_untracked(|d| d.row(d.row_of(cur) + 1).start);
                if next < page_len {
                    set_active_index.set(next);
                }
            };
            let go_prev_page = || {
                let cur = active_index.get_untracked();
                let row = page_dims.with_untracked(|d| d.row_of(cur));
                if row > 0 {
                    set_active_index.set(page_dims.with_untracked(|d| d.row(row - 1).start));
                }
            };
            // Presentation mode goes slide by slide; reading scrolls through the pages
            let presenting = presentation_mode.get_untracked();
            let scroll_by = |part: f32, fixed: i32| {
                if let Some(el) = viewer_ref.get_untracked() {
                    let step = (el.client_height() as f32 * part) as i32 + fixed;
                    el.set_scroll_top(el.scroll_top() + step);
                }
            };

            match key.as_str() {
                "Home" => {
                    e.prevent_default();
                    activate_in_place(0);
                    scroll_viewer_to(0.0);
                }
                "End" => {
                    e.prevent_default();
                    activate_in_place(page_len.saturating_sub(1));
                    if let Some(el) = viewer_ref.get_untracked() {
                        scroll_viewer_to(el.scroll_height() as f32);
                    }
                }
                "PageDown" | "ArrowRight" | "n" | "N" | "j" | "J" => {
                    e.prevent_default();
                    go_next_page();
                }
                "PageUp" | "ArrowLeft" | "p" | "P" | "k" | "K" => {
                    e.prevent_default();
                    go_prev_page();
                }
                "ArrowDown" | "Enter" => {
                    e.prevent_default();
                    if presenting {
                        go_next_page();
                    } else {
                        scroll_by(0.0, 90);
                    }
                }
                "ArrowUp" => {
                    e.prevent_default();
                    if presenting {
                        go_prev_page();
                    } else {
                        scroll_by(0.0, -90);
                    }
                }
                " " => {
                    e.prevent_default();
                    match (presenting, e.shift_key()) {
                        (true, false) => go_next_page(),
                        (true, true) => go_prev_page(),
                        (false, false) => scroll_by(0.8, 0),
                        (false, true) => scroll_by(-0.8, 0),
                    }
                }
                "v" | "V" => set_quick_mode.set(QuickMode::Select),
                "h" | "H" => set_quick_mode.set(QuickMode::Hand),
                "e" | "E" => activate_mode(QuickMode::EditContent),
                "s" | "S" => activate_mode(QuickMode::Comment),
                "u" | "U" => activate_mode(QuickMode::Highlight),
                "d" | "D" => activate_mode(QuickMode::Draw),
                "t" | "T" => activate_mode(QuickMode::Text),
                _ => {}
            }
        });
    on_cleanup(move || key_handle.remove());

    // Keep visual_zoom synced whenever crisp zoom is changed via buttons or shortcuts
    Effect::new(move |_| {
        set_visual_zoom.set(zoom.get());
    });

    // Smooth 60 FPS visual pinch-zoom with 130ms debounced crisp hayro re-render
    let schedule_pinch_zoom = move |target: f32| {
        let clamped = target.clamp(0.3, 4.0);
        set_visual_zoom.set(clamped);
        if let Some(win) = web_sys::window() {
            if let Some(old_id) = zoom_debounce_id.get_value() {
                win.clear_timeout_with_handle(old_id);
            }
            let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
                set_zoom.set(clamped);
            });
            if let Ok(id) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                130,
            ) {
                zoom_debounce_id.set_value(Some(id));
            }
        }
    };

    // Windows Precision Touchpad / macOS Trackpad pinch-to-zoom + exact ±10% Ctrl+MouseWheel
    if let Some(win) = web_sys::window() {
        let wheel_cb = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::WheelEvent)>::new(
            move |e: web_sys::WheelEvent| {
                let dy = e.delta_y() as f32;
                if e.ctrl_key() || e.meta_key() {
                    e.prevent_default();
                    let cur = visual_zoom.get_untracked();
                    // Discrete mouse wheel notches (deltaMode != 0 or |deltaY| >= 48) step by exact ±10%.
                    // Fine continuous deltas from precision touchpad pinch zoom smoothly.
                    let is_discrete_wheel = e.delta_mode() != 0 || dy.abs() >= 48.0;
                    let next = if is_discrete_wheel {
                        let snapped = (cur * 10.0).round() / 10.0;
                        if dy < 0.0 {
                            snapped + 0.10
                        } else if dy > 0.0 {
                            snapped - 0.10
                        } else {
                            cur
                        }
                    } else {
                        let factor = (-dy * 0.0045).exp();
                        cur * factor
                    };
                    schedule_pinch_zoom(next);
                }
            },
        );
        let opts = web_sys::AddEventListenerOptions::new();
        opts.set_passive(false);
        let _ = win.add_event_listener_with_callback_and_add_event_listener_options(
            "wheel",
            wheel_cb.as_ref().unchecked_ref(),
            &opts,
        );
        let wheel_cb_holder = StoredValue::new_local(Some(wheel_cb));
        on_cleanup(move || {
            let mut taken = None;
            wheel_cb_holder.update_value(|slot| {
                taken = slot.take();
            });
            if let Some(cb) = taken
                && let Some(w) = web_sys::window()
            {
                let _ = w.remove_event_listener_with_callback("wheel", cb.as_ref().unchecked_ref());
            }
            if let Some(old_id) = zoom_debounce_id.get_value()
                && let Some(w) = web_sys::window()
            {
                w.clear_timeout_with_handle(old_id);
            }
        });
    }

    // Coordinate conversion helper for page stage
    let get_norm_point = move |ev: &leptos::ev::PointerEvent| -> Option<NormPoint> {
        let (client_x, client_y) = (ev.client_x(), ev.client_y());
        let page = ev.current_target()?.dyn_into::<web_sys::Element>().ok()?;
        let rect = page.get_bounding_client_rect();
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return None;
        }
        let x = ((client_x as f64 - rect.left()) / rect.width()).clamp(0.0, 1.0) as f32;
        let y = ((client_y as f64 - rect.top()) / rect.height()).clamp(0.0, 1.0) as f32;
        Some(NormPoint { x, y })
    };

    // Draggable & Corner-Resizable Overlay Pointer Handlers
    let start_overlay_drag = move |ev: leptos::ev::PointerEvent, kind: DragKind| {
        ev.stop_propagation();
        if let Some(el) = ev
            .current_target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        {
            let _ = el.set_pointer_capture(ev.pointer_id());
        }
        drag_interaction.set_value(Some(DragInteraction {
            kind,
            start_x: ev.client_x() as f32,
            start_y: ev.client_y() as f32,
            orig: overlay_rect.get_untracked(),
        }));
    };

    let move_overlay_drag = move |ev: leptos::ev::PointerEvent| {
        let Some(active) = drag_interaction.get_value() else {
            return;
        };
        let Some(stage) = stage_ref.get_untracked() else {
            return;
        };
        let b = stage.get_bounding_client_rect();
        if b.width() <= 0.0 || b.height() <= 0.0 {
            return;
        }
        let dx = (ev.client_x() as f32 - active.start_x) / b.width() as f32;
        let dy = (ev.client_y() as f32 - active.start_y) / b.height() as f32;
        match active.kind {
            DragKind::Move => {
                set_overlay_rect.set(NormalizedRect {
                    x: (active.orig.x + dx).clamp(0.0, (1.0 - active.orig.width).max(0.0)),
                    y: (active.orig.y + dy).clamp(0.0, (1.0 - active.orig.height).max(0.0)),
                    width: active.orig.width,
                    height: active.orig.height,
                });
            }
            DragKind::Resize => {
                set_overlay_rect.set(NormalizedRect {
                    x: active.orig.x,
                    y: active.orig.y,
                    width: (active.orig.width + dx).clamp(0.05, (1.0 - active.orig.x).max(0.05)),
                    height: (active.orig.height + dy)
                        .clamp(0.025, (1.0 - active.orig.y).max(0.025)),
                });
            }
        }
    };

    let end_overlay_drag = move |_: leptos::ev::PointerEvent| {
        drag_interaction.set_value(None);
    };

    let on_stage_pointer_down = move |ev: leptos::ev::PointerEvent, idx: usize| {
        if idx != active_index.get_untracked() {
            if quick_mode.get_untracked() == QuickMode::Draw
                && !ink_strokes.with_untracked(Vec::is_empty)
            {
                on_status.run((
                    StatusKind::Idle,
                    "Apply or discard your drawing before drawing on another page.".to_string(),
                ));
                return;
            }
            activate_in_place(idx);
        }
        let Some(pt) = get_norm_point(&ev) else {
            return;
        };
        match quick_mode.get_untracked() {
            QuickMode::Text => set_text_pos.set(pt),
            QuickMode::Comment => set_note_pos.set(pt),
            QuickMode::Draw => {
                if let Some(el) = ev
                    .current_target()
                    .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                {
                    let _ = el.set_pointer_capture(ev.pointer_id());
                }
                drawing_ink.set_value(true);
                set_ink_strokes.update(|strokes| strokes.push(vec![pt]));
            }
            QuickMode::EditContent => {
                set_selected_text_block.set(None);
                set_selected_image_block.set(None);
            }
            QuickMode::Highlight
            | QuickMode::Redact
            | QuickMode::Stamp
            | QuickMode::Sign
            | QuickMode::DigitalSign
            | QuickMode::FormField
            | QuickMode::InsertImage => {
                set_overlay_rect.update(|r| {
                    r.x = (pt.x - r.width * 0.5).clamp(0.0, (1.0 - r.width).max(0.0));
                    r.y = (pt.y - r.height * 0.5).clamp(0.0, (1.0 - r.height).max(0.0));
                });
            }
            QuickMode::Select | QuickMode::Hand => {}
        }
    };

    let on_stage_pointer_move = move |ev: leptos::ev::PointerEvent| {
        if quick_mode.get_untracked() != QuickMode::Draw || !drawing_ink.get_value() {
            return;
        }
        let Some(pt) = get_norm_point(&ev) else {
            return;
        };
        set_ink_strokes.update(|strokes| {
            if let Some(last) = strokes.last_mut() {
                last.push(pt);
            } else {
                strokes.push(vec![pt]);
            }
        });
    };

    let on_stage_pointer_up = move |_: leptos::ev::PointerEvent| {
        drawing_ink.set_value(false);
    };

    // -----------------------------------------------------------------------
    // All Tool Actions
    // -----------------------------------------------------------------------

    let handle_run_search = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let query = search_query.get_untracked();
        if query.trim().is_empty() {
            return;
        }
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::search_text(&path, &query).await {
                Ok(hits) => {
                    let count = hits.len();
                    if let Some(first) = hits.first() {
                        let first_page = first.page_number;
                        let found_idx = pages.try_with_untracked(|list| {
                            list.iter().position(|p| p.source_page == first_page)
                        });
                        if let Some(idx) = found_idx.flatten() {
                            set_active_index.set(idx);
                        }
                        on_status
                            .run((StatusKind::Ok, format!("Found matches on {count} page(s).")));
                    } else {
                        on_status.run((StatusKind::Idle, format!("No matches for \"{query}\".")));
                    }
                    set_search_hits.set(hits);
                    set_right_tab.set(Some(RightDrawerTab::Search));
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_extract_text = move || {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::extract_text(&path, None).await {
                Ok(text) => {
                    let len = text.chars().count();
                    set_extracted_text.set(Some(text));
                    set_right_tab.set(Some(RightDrawerTab::Text));
                    on_status.run((StatusKind::Ok, format!("Extracted {len} characters.")));
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_compare = move || {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        let page = current_source_page.get_untracked();
        wasm_bindgen_futures::spawn_local(async move {
            let Some(other) = tauri_api::pick_open_pdf().await else {
                return;
            };
            set_busy.set(true);
            match tauri_api::compare_pdfs(&path, &other, page).await {
                Ok(rep) => {
                    let msg = format!(
                        "Compared page {}: {:.2}% visual change.",
                        rep.page_number, rep.diff_pixel_percent
                    );
                    set_compare_report.set(Some(rep));
                    on_status.run((StatusKind::Ok, msg));
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_export = move |_| {
        let (path, file_name) =
            tab.with_untracked(|t| (t.meta.file_path.clone(), t.meta.file_name.clone()));
        let fmt = export_format.get_untracked();
        let stem = strip_pdf_ext(&file_name);
        wasm_bindgen_futures::spawn_local(async move {
            set_busy.set(true);
            let result: Result<Option<String>, String> = match fmt.as_str() {
                "docx" => {
                    if let Some(out) = tauri_api::pick_save_with_ext(
                        &format!("{stem}.docx"),
                        t("Word Document"),
                        "docx",
                    )
                    .await
                    {
                        tauri_api::export_docx(&path, &out).await.map(|n| {
                            Some(format!(
                                "Exported {n} page(s) to editable Word (.docx) -> {out}"
                            ))
                        })
                    } else {
                        Ok(None)
                    }
                }
                "pptx" => {
                    if let Some(out) = tauri_api::pick_save_with_ext(
                        &format!("{stem}.pptx"),
                        t("PowerPoint Presentation"),
                        "pptx",
                    )
                    .await
                    {
                        tauri_api::export_pptx(&path, &out)
                            .await
                            .map(|n| Some(format!("Exported {n} slide(s) to PowerPoint -> {out}")))
                    } else {
                        Ok(None)
                    }
                }
                "xlsx" => {
                    if let Some(out) = tauri_api::pick_save_with_ext(
                        &format!("{stem}.xlsx"),
                        t("Excel Workbook"),
                        "xlsx",
                    )
                    .await
                    {
                        tauri_api::export_xlsx(&path, &out).await.map(|r| {
                            let pages: Vec<String> =
                                r.pages_without_text.iter().map(u32::to_string).collect();
                            Some(if !pages.is_empty() {
                                format!(
                                    "Exported to Excel; page(s) {} have no text: recognize it first (OCR) -> {out}",
                                    pages.join(", ")
                                )
                            } else if r.tables == 0 {
                                format!("Exported the text to Excel: no tables were found -> {out}")
                            } else {
                                format!(
                                    "Exported {} table(s), {} row(s) to Excel -> {out}",
                                    r.tables, r.rows
                                )
                            })
                        })
                    } else {
                        Ok(None)
                    }
                }
                "md" => {
                    if let Some(out) =
                        tauri_api::pick_save_with_ext(&format!("{stem}.md"), "Markdown", "md").await
                    {
                        tauri_api::export_markdown(&path, &out)
                            .await
                            .map(|n| Some(format!("Exported {n} page(s) to Markdown -> {out}")))
                    } else {
                        Ok(None)
                    }
                }
                "html" => {
                    if let Some(out) = tauri_api::pick_save_with_ext(
                        &format!("{stem}.html"),
                        t("HTML Document"),
                        "html",
                    )
                    .await
                    {
                        tauri_api::export_html(&path, &out)
                            .await
                            .map(|n| Some(format!("Exported {n} page(s) to HTML -> {out}")))
                    } else {
                        Ok(None)
                    }
                }
                img_fmt => {
                    if let Some(dir) = tauri_api::pick_output_dir().await {
                        tauri_api::export_images(&path, &dir, img_fmt, 150.0, None)
                            .await
                            .map(|files| {
                                Some(format!(
                                    "Exported {} {} images to {dir}",
                                    files.len(),
                                    img_fmt.to_ascii_uppercase()
                                ))
                            })
                    } else {
                        Ok(None)
                    }
                }
            };
            match result {
                Ok(Some(msg)) => on_status.run((StatusKind::Ok, msg)),
                Ok(None) => {}
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_burst = move |_| {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        let chunk = burst_size.get_untracked().max(1);
        wasm_bindgen_futures::spawn_local(async move {
            let Some(dir) = tauri_api::pick_output_dir().await else {
                return;
            };
            set_busy.set(true);
            match tauri_api::burst_pdf(&path, chunk, &dir).await {
                Ok(files) => on_status.run((
                    StatusKind::Ok,
                    format!(
                        "Split into {} PDF files ({chunk} page(s) each) in {dir}",
                        files.len()
                    ),
                )),
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_save_organized_live = move || {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        let transforms = page_transforms();
        let total = transforms.len();
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("organize").await {
                Ok(out) => match tauri_api::save_organized(&path, &transforms, &out).await {
                    Ok(_) => {
                        on_apply_edit
                            .run((out, format!("Applied page organization ({total} pages)")));
                        set_organize_grid_open.set(false);
                    }
                    Err(err) => on_status.run((StatusKind::Err, err)),
                },
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_insert_blank_page = move |after_page_1_based: u32| {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("blank").await {
                Ok(out) => {
                    match tauri_api::insert_blank_page(&path, after_page_1_based, &out).await {
                        Ok(_) => on_apply_edit.run((
                            out,
                            format!("Inserted blank A4 page after page {after_page_1_based}"),
                        )),
                        Err(err) => on_status.run((StatusKind::Err, err)),
                    }
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_extract_selected = move |page_numbers: Vec<u32>| {
        if page_numbers.is_empty() {
            return;
        }
        let (path, file_name) =
            tab.with_untracked(|t| (t.meta.file_path.clone(), t.meta.file_name.clone()));
        let spec = page_numbers
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        wasm_bindgen_futures::spawn_local(async move {
            let Some(out) = tauri_api::pick_save_pdf(&format!("extracted-{file_name}")).await
            else {
                return;
            };
            set_busy.set(true);
            match tauri_api::split_pdf(&path, &spec, &out).await {
                Ok(count) => on_status.run((
                    StatusKind::Ok,
                    format!("Extracted {count} page(s) -> {out}"),
                )),
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_merge = move |_| {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        wasm_bindgen_futures::spawn_local(async move {
            let picked = tauri_api::pick_multiple_pdfs().await;
            if picked.is_empty() {
                return;
            }
            set_busy.set(true);
            let mut inputs = vec![path];
            inputs.extend(picked);
            let total = inputs.len();
            match tauri_api::create_temp_output("merge").await {
                Ok(out) => match tauri_api::merge_pdfs(&inputs, &out).await {
                    Ok(_) => on_apply_edit.run((out, format!("Combined {total} PDFs"))),
                    Err(err) => on_status.run((StatusKind::Err, err)),
                },
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_split = move |_| {
        let (path, file_name) =
            tab.with_untracked(|t| (t.meta.file_path.clone(), t.meta.file_name.clone()));
        let spec = split_spec.get_untracked();
        wasm_bindgen_futures::spawn_local(async move {
            let Some(out) = tauri_api::pick_save_pdf(&format!("split-{file_name}")).await else {
                return;
            };
            set_busy.set(true);
            match tauri_api::split_pdf(&path, &spec, &out).await {
                Ok(count) => {
                    on_status.run((StatusKind::Ok, format!("Extracted {count} pages -> {out}")))
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_compress = move |_| {
        let (path, file_name) =
            tab.with_untracked(|t| (t.meta.file_path.clone(), t.meta.file_name.clone()));
        let preset = compress_preset.get_untracked();
        wasm_bindgen_futures::spawn_local(async move {
            let Some(out) = tauri_api::pick_save_pdf(&format!("compressed-{file_name}")).await
            else {
                return;
            };
            set_busy.set(true);
            match tauri_api::compress_pdf(&path, &preset, &out).await {
                Ok(r) => on_status.run((
                    StatusKind::Ok,
                    format!(
                        "Compressed {} -> {} ({:.1}% saved, {} images)",
                        format_bytes(r.original_bytes),
                        format_bytes(r.compressed_bytes),
                        r.reduction_percent,
                        r.images_recompressed
                    ),
                )),
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_start_insert_image = move || {
        wasm_bindgen_futures::spawn_local(async move {
            let Some(img_path) = tauri_api::pick_single_image().await else {
                return;
            };
            set_pending_insert_image.set(Some(img_path));
            set_overlay_rect.set(NormalizedRect {
                x: 0.25,
                y: 0.25,
                width: 0.35,
                height: 0.25,
            });
            set_quick_mode.set(QuickMode::InsertImage);
        });
    };

    let handle_images_to_pdf = move |_| {
        wasm_bindgen_futures::spawn_local(async move {
            let imgs = tauri_api::pick_images().await;
            if imgs.is_empty() {
                return;
            }
            let Some(out) = tauri_api::pick_save_pdf("images-combined.pdf").await else {
                return;
            };
            set_busy.set(true);
            match tauri_api::images_to_pdf(&imgs, &out).await {
                Ok(count) => {
                    on_status.run((StatusKind::Ok, format!("Created {count}-page PDF -> {out}")));
                    on_open_path.run(out);
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_save_text_block = move |delete_block: bool| {
        let Some(block) = selected_text_block.get_untracked() else {
            return;
        };
        set_selected_text_block.set(None);
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        let page = current_source_page.get_untracked();
        let new_text = if delete_block {
            String::new()
        } else {
            edit_block_value.get_untracked()
        };
        let new_size = if delete_block {
            None
        } else {
            Some(edit_block_font_size.get_untracked())
        };
        let new_color = if delete_block {
            None
        } else {
            edit_color_picked
                .get_untracked()
                .then(|| edit_block_color.get_untracked().rgb)
        };
        let whole = edit_paragraphs.get_untracked();
        let bold = edit_block_bold.get_untracked();
        let label = if delete_block {
            t("Deleted text from PDF")
        } else {
            t("Edited text directly inside PDF")
        };
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("edit-text").await {
                Ok(out) => {
                    let done = if whole {
                        let look = ParagraphLook {
                            font_size: new_size,
                            color: new_color,
                            bold: Some(bold),
                        };
                        tauri_api::edit_paragraph(
                            &path,
                            page,
                            block.op_index,
                            &new_text,
                            &look,
                            &out,
                        )
                        .await
                    } else {
                        tauri_api::edit_text_block(
                            &path,
                            page,
                            block.op_index,
                            &new_text,
                            new_size,
                            None,
                            None,
                            new_color,
                            bold,
                            &out,
                        )
                        .await
                    };
                    match done {
                        Ok(()) => on_apply_edit.run((out, label.to_string())),
                        Err(err) => on_status.run((StatusKind::Err, err)),
                    }
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_find_replace = move |_| {
        let find = find_text_val.get_untracked();
        if find.trim().is_empty() {
            return;
        }
        let replace = replace_text_val.get_untracked();
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("fnr").await {
                Ok(out) => {
                    match tauri_api::find_replace_text(&path, &find, &replace, None, &out).await {
                        Ok(count) => on_apply_edit
                            .run((out, format!("Replaced {count} occurrence(s) in place"))),
                        Err(err) => on_status.run((StatusKind::Err, err)),
                    }
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_replace_image = move |_| {
        let Some(target) = selected_image_block.get_untracked() else {
            return;
        };
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        let page = current_source_page.get_untracked();
        wasm_bindgen_futures::spawn_local(async move {
            let Some(img_path) = tauri_api::pick_single_image().await else {
                return;
            };
            set_selected_image_block.set(None);
            set_busy.set(true);
            match tauri_api::create_temp_output("replace-img").await {
                Ok(out) => match tauri_api::replace_pdf_image(
                    &path,
                    page,
                    &target.xobject_name,
                    &img_path,
                    &out,
                )
                .await
                {
                    Ok(()) => on_apply_edit.run((
                        out,
                        format!("Replaced embedded image ({})", target.xobject_name),
                    )),
                    Err(err) => on_status.run((StatusKind::Err, err)),
                },
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_delete_image = move |_| {
        let Some(target) = selected_image_block.get_untracked() else {
            return;
        };
        set_selected_image_block.set(None);
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        let page = current_source_page.get_untracked();
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("delete-img").await {
                Ok(out) => {
                    match tauri_api::delete_pdf_image(&path, page, target.op_index, &out).await {
                        Ok(()) => on_apply_edit.run((
                            out,
                            format!("Deleted embedded image ({})", target.xobject_name),
                        )),
                        Err(err) => on_status.run((StatusKind::Err, err)),
                    }
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_apply_interactive = move |_| {
        let mode = quick_mode.get_untracked();
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        let page = current_source_page.get_untracked();
        let rect = overlay_rect.get_untracked();
        let sig = pending_sig.get_untracked();
        let ins_img = pending_insert_image.get_untracked();
        let txt = text_draft.get_untracked();
        let tpos = text_pos.get_untracked();
        let tsize = text_size.get_untracked();
        let tcolor = edit_block_color.get_untracked().rgb;
        let comment = note_comment.get_untracked();
        let npos = note_pos.get_untracked();
        let strokes = ink_strokes.get_untracked();
        let icolor = ink_color.get_untracked().rgb;
        let preset = STAMP_PRESETS[stamp_index.get_untracked().min(STAMP_PRESETS.len() - 1)];

        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output(mode.label()).await {
                Ok(out) => {
                    let res: Result<(), String> = match mode {
                        QuickMode::Sign => {
                            if let Some(png) = sig {
                                tauri_api::stamp_signature(&path, page, &png, rect, &out).await
                            } else {
                                Err("No signature created yet.".to_string())
                            }
                        }
                        QuickMode::InsertImage => {
                            if let Some(img_path) = ins_img {
                                tauri_api::insert_image_on_page(&path, page, &img_path, rect, &out)
                                    .await
                            } else {
                                Err("No image selected.".to_string())
                            }
                        }
                        QuickMode::Text => {
                            tauri_api::add_text(
                                &path, page, &txt, tpos.x, tpos.y, tsize, tcolor, &out,
                            )
                            .await
                        }
                        QuickMode::Comment => {
                            tauri_api::add_sticky_note(
                                &path,
                                page,
                                &comments_panel::author(),
                                &comment,
                                npos.x,
                                npos.y,
                                &out,
                            )
                            .await
                        }
                        QuickMode::Draw => {
                            tauri_api::add_freehand_ink(&path, page, &strokes, 2.6, icolor, &out)
                                .await
                        }
                        QuickMode::Highlight => {
                            tauri_api::add_highlight(
                                &path,
                                page,
                                rect,
                                RgbColor {
                                    r: 1.0,
                                    g: 0.88,
                                    b: 0.15,
                                },
                                &out,
                            )
                            .await
                        }
                        QuickMode::Redact => tauri_api::add_redact(&path, page, rect, &out).await,
                        QuickMode::Stamp => {
                            tauri_api::add_stamp(
                                &path,
                                page,
                                t(preset.label),
                                rect,
                                preset.color,
                                &out,
                            )
                            .await
                        }
                        QuickMode::Select
                        | QuickMode::Hand
                        | QuickMode::EditContent
                        | QuickMode::DigitalSign
                        | QuickMode::FormField => Ok(()),
                    };
                    match res {
                        Ok(()) => {
                            on_apply_edit.run((out, format!("Applied {}", mode.label())));
                            set_pending_sig.set(None);
                            set_pending_insert_image.set(None);
                            set_ink_strokes.set(Vec::new());
                            set_quick_mode.set(QuickMode::Select);
                        }
                        Err(err) => on_status.run((StatusKind::Err, err)),
                    }
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_sanitize = move || {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("sanitize").await {
                Ok(out) => match tauri_api::sanitize_metadata(&path, &out).await {
                    Ok(_) => on_apply_edit.run((out, "Sanitized hidden metadata".to_string())),
                    Err(err) => on_status.run((StatusKind::Err, err)),
                },
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    Effect::new(move |_| {
        let Some(tool) = tool_to_run.get() else {
            return;
        };
        set_tool_to_run.set(None);
        match tool {
            StudioToolId::Ocr => run_ocr(),
            StudioToolId::InsertImage => handle_start_insert_image(),
            StudioToolId::Compare => handle_compare(),
            StudioToolId::Sanitize => handle_sanitize(),
            StudioToolId::Text => handle_extract_text(),
            StudioToolId::Print => print_document(),
            _ => {}
        }
    });

    // A message about the previous tool does not stay when another one is opened
    Effect::new(move |before: Option<(Option<StudioToolId>, bool)>| {
        let now = (
            active_tool.get(),
            quick_mode.get() == QuickMode::EditContent,
        );
        if let Some((tool, editing)) = before
            && (tool != now.0 || (editing && !now.1))
        {
            on_status.run((StatusKind::Idle, "Ready".to_string()));
        }
        now
    });

    let handle_redact_text = move |_| {
        let query = redact_query.get_untracked().trim().to_string();
        if query.is_empty() {
            return;
        }
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("redact").await {
                Ok(out) => match tauri_api::redact_text(&path, &[query], &out).await {
                    Ok(r) => {
                        let n = r.matches + r.other_copies;
                        let unread = r.pages_without_text.iter().map(u32::to_string);
                        let pages = unread.collect::<Vec<_>>().join(", ");
                        if n == 0 {
                            let text = if pages.is_empty() {
                                "The text was not found in the document".to_string()
                            } else {
                                format!(
                                    "The text was not found. NOT searched, they have no text: page(s) {pages}. Use Recognize Text (OCR)"
                                )
                            };
                            on_status.run((StatusKind::Err, text));
                        } else {
                            let text = if !pages.is_empty() {
                                format!(
                                    "Redacted {n} occurrence(s). NOT searched, they have no text: page(s) {pages}. Use Recognize Text (OCR)"
                                )
                            } else if r.has_attachments {
                                format!(
                                    "Redacted {n} occurrence(s). The attached files were NOT searched"
                                )
                            } else {
                                format!("Redacted {n} occurrence(s) of the text")
                            };
                            set_redact_query.set(String::new());
                            set_quick_mode.set(QuickMode::Select);
                            on_apply_edit.run((out, text));
                        }
                    }
                    Err(err) => on_status.run((StatusKind::Err, err)),
                },
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_crop = move |_| {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        let pct = crop_margin_pct.get_untracked();
        let frac = pct as f32 / 100.0;
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("crop").await {
                Ok(out) => match tauri_api::crop_pages(
                    &path,
                    CropMargins {
                        top: frac,
                        bottom: frac,
                        left: frac,
                        right: frac,
                    },
                    &out,
                )
                .await
                {
                    Ok(_) => on_apply_edit.run((out, format!("Cropped margins by {pct}%"))),
                    Err(err) => on_status.run((StatusKind::Err, err)),
                },
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_bates = move |_| {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        let hdr = header_text.get_untracked();
        let ftr = footer_text.get_untracked();
        let bates = bates_prefix.get_untracked();
        let cfg = HeaderFooterConfig {
            header_text: (!hdr.trim().is_empty()).then(|| hdr.trim().to_string()),
            footer_text: (!ftr.trim().is_empty()).then(|| ftr.trim().to_string()),
            include_page_numbers: include_page_nums.get_untracked(),
            bates_prefix: (!bates.trim().is_empty()).then(|| bates.trim().to_string()),
            bates_start: 1,
            font_size: 9.5,
            page_label: Some(t("Page {page} of {total}").to_string()),
        };
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("bates").await {
                Ok(out) => match tauri_api::add_header_footer_bates(&path, &cfg, &out).await {
                    Ok(_) => on_apply_edit.run((
                        out,
                        "Applied headers, footers & Bates numbering".to_string(),
                    )),
                    Err(err) => on_status.run((StatusKind::Err, err)),
                },
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_watermark = move |_| {
        let path = tab.with_untracked(|t| t.meta.file_path.clone());
        let text = watermark_text.get_untracked();
        let opacity = watermark_opacity.get_untracked();
        set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::create_temp_output("watermark").await {
                Ok(out) => {
                    match tauri_api::add_watermark(&path, &text, opacity, 56.0, &out).await {
                        Ok(_) => {
                            on_apply_edit.run((out, "Added watermark to all pages".to_string()))
                        }
                        Err(err) => on_status.run((StatusKind::Err, err)),
                    }
                }
                Err(err) => on_status.run((StatusKind::Err, err)),
            }
            set_busy.set(false);
        });
    };

    let handle_protect_or_unlock = move |_| {
        let pw = password_input.get_untracked();
        if pw.is_empty() {
            return;
        }
        let is_protect = active_tool.get_untracked() == Some(StudioToolId::Protect);
        let (path, file_name) =
            tab.with_untracked(|t| (t.meta.file_path.clone(), t.meta.file_name.clone()));
        let default_name = if is_protect {
            format!("protected-{file_name}")
        } else {
            format!("unlocked-{file_name}")
        };
        wasm_bindgen_futures::spawn_local(async move {
            let Some(out) = tauri_api::pick_save_pdf(&default_name).await else {
                return;
            };
            set_busy.set(true);
            if is_protect {
                match tauri_api::protect_pdf(&path, &pw, &out).await {
                    Ok(()) => {
                        on_status.run((
                            StatusKind::Ok,
                            format!("Encrypted with PDF 2.0 AES-256 -> {out}"),
                        ));
                        set_password_input.set(String::new());
                    }
                    Err(err) => on_status.run((StatusKind::Err, err)),
                }
            } else {
                match tauri_api::unlock_pdf(&path, &pw, &out).await {
                    Ok(()) => {
                        on_apply_edit.run((out.clone(), format!("Removed password -> {out}")));
                        set_password_input.set(String::new());
                    }
                    Err(err) => on_status.run((StatusKind::Err, err)),
                }
            }
            set_busy.set(false);
        });
    };

    view! {
        <>
            // 1. Secondary Sub-Nav Bar (Document Studio Top Bar + Undo/Redo/Save/Print)
            <div class="studio-subbar">
                <div class="subbar-tabs">
                    <button
                        type="button"
                        class=move || if left_open.get() && active_tool.get().is_none() { "subbar-tab active" } else { "subbar-tab" }
                        on:click=move |_| {
                            set_left_open.set(true);
                            set_active_tool.set(None);
                        }
                    >
                        {tv("All tools")}
                    </button>
                    <button
                        type="button"
                        class=move || {
                            let m = quick_mode.get();
                            if m == QuickMode::EditContent || m == QuickMode::Text || active_tool.get() == Some(StudioToolId::Edit) {
                                "subbar-tab active"
                            } else {
                                "subbar-tab"
                            }
                        }
                        on:click=move |_| {
                            set_left_open.set(true);
                            set_active_tool.set(Some(StudioToolId::Edit));
                            activate_mode(QuickMode::EditContent);
                        }
                    >
                        {tv("Edit")}
                    </button>
                    <button
                        type="button"
                        class=move || if active_tool.get() == Some(StudioToolId::Export) { "subbar-tab active" } else { "subbar-tab" }
                        on:click=move |_| {
                            set_left_open.set(true);
                            set_active_tool.set(Some(StudioToolId::Export));
                        }
                    >
                        {tv("Convert")}
                    </button>
                    <button
                        type="button"
                        class=move || {
                            if quick_mode.get() == QuickMode::Sign || active_tool.get() == Some(StudioToolId::Sign) {
                                "subbar-tab active"
                            } else {
                                "subbar-tab"
                            }
                        }
                        on:click=move |_| {
                            set_left_open.set(true);
                            set_active_tool.set(Some(StudioToolId::Sign));
                            activate_mode(QuickMode::Sign);
                        }
                    >
                        {tv("E-Sign")}
                    </button>
                    <button
                        type="button"
                        class=move || if organize_grid_open.get() { "subbar-tab active" } else { "subbar-tab" }
                        on:click=move |_| set_organize_grid_open.set(true)
                    >
                        {tv("Organize")}
                    </button>
                </div>

                <div class="subbar-right">
                    <form class="find-inline" on:submit=handle_run_search>
                        {svg_icon(IC_SEARCH, 13, "var(--text-muted)")}
                        <input
                            node_ref=search_input_ref
                            prop:value=move || search_query.get()
                            on:input=move |ev| set_search_query.set(event_target_value(&ev))
                            placeholder=tv("Find text (Ctrl+F)")
                        />
                    </form>

                    <button
                        type="button"
                        class="rail-btn"
                        disabled=move || tab.with(|t| t.undo_stack.is_empty()) || busy.get()
                        title=tv("Undo (Ctrl+Z)")
                        on:click=move |_| on_undo.run(())
                    >
                        {svg_icon(IC_UNDO, 15, "currentColor")}
                    </button>
                    <button
                        type="button"
                        class="rail-btn"
                        disabled=move || tab.with(|t| t.redo_stack.is_empty()) || busy.get()
                        title=tv("Redo (Ctrl+Y)")
                        on:click=move |_| on_redo.run(())
                    >
                        {svg_icon(IC_REDO, 15, "currentColor")}
                    </button>

                    <Show when=move || dirty_order.get()>
                        <button
                            type="button"
                            class="btn btn-primary"
                            disabled=move || busy.get()
                            on:click=move |_| handle_save_organized_live()
                        >
                            {svg_icon(IC_CHECK, 13, "currentColor")}
                            {tv(" Apply Page Order")}
                        </button>
                    </Show>

                    <button
                        type="button"
                        class=move || if tab.with(|t| t.dirty) { "btn btn-primary" } else { "btn" }
                        disabled=move || busy.get()
                        on:click=move |_| on_save.run(())
                        title=tv("Save to file (Ctrl+S)")
                    >
                        {svg_icon(IC_SAVE, 13, "currentColor")}
                        {move || if tab.with(|t| t.dirty) { t(" Save*") } else { t(" Save") }}
                    </button>
                    <button
                        type="button"
                        class="rail-btn"
                        disabled=move || busy.get()
                        on:click=move |_| on_save_as.run(())
                        title=tv("Save As… (Ctrl+Shift+S)")
                    >
                        {svg_icon(IC_DOWNLOAD, 15, "currentColor")}
                    </button>
                    <button
                        type="button"
                        class="rail-btn"
                        title=tv("Print (Ctrl+P)")
                        on:click=move |_| print_document()
                    >
                        {svg_icon(IC_PRINT, 15, "currentColor")}
                    </button>
                    <button
                        type="button"
                        class="summary-pill-btn"
                        disabled=move || busy.get()
                        on:click=move |_| set_right_tab.set(Some(RightDrawerTab::Summary))
                    >
                        {svg_icon(IC_SPARKLES, 13, "currentColor")}
                        {tv(" Quick Summary")}
                    </button>
                </div>
            </div>

            // Main 4-Zone Document Studio
            <div class="studio-body">
                // 2. Left All Tools Drawer (resizable)
                <Show when=move || left_open.get()>
                    <aside
                        class="all-tools-drawer"
                        style=move || format!("width:{}px", left_drawer_w.get().round() as i32)
                    >
                        <div class="drawer-header">
                            <span>{tv("All tools")}</span>
                            <button
                                type="button"
                                class="mini-btn"
                                on:click=move |_| set_left_open.set(false)
                            >
                                {svg_icon(IC_X, 15, "currentColor")}
                            </button>
                        </div>

                        <div class="drawer-scroll">
                            // Group A: Summary, Export, Edit, Images, Combine, Organize, Blank, Split
                            <>
                                <button
                                    type="button"
                                    class="tool-row"
                                    on:click=move |_| set_right_tab.set(Some(RightDrawerTab::Summary))
                                >
                                    {svg_icon(IC_SPARKLES, 16, "#c084fc")}
                                    {tv(" Document Summary")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Export) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_active_tool.set(Some(StudioToolId::Export))
                                >
                                    {svg_icon(IC_EXPORT, 16, "#f43f5e")}
                                    {tv(" Export (Word / MD / PNG)")}
                                </button>
                                <button
                                    type="button"
                                    class=move || {
                                        if active_tool.get() == Some(StudioToolId::Edit) || quick_mode.get() == QuickMode::EditContent {
                                            "tool-row active"
                                        } else {
                                            "tool-row"
                                        }
                                    }
                                    on:click=move |_| {
                                        set_active_tool.set(Some(StudioToolId::Edit));
                                        activate_mode(QuickMode::EditContent);
                                    }
                                >
                                    {svg_icon(IC_EDIT, 16, "#38bdf8")}
                                    {tv(" Edit PDF (Text & Images)")}
                                </button>
                                <button
                                    type="button"
                                    class="tool-row"
                                    on:click=move |_| handle_start_insert_image()
                                >
                                    {svg_icon(IC_IMAGE, 16, "#34d399")}
                                    {tv(" Insert Image onto Page")}
                                </button>
                                <button
                                    type="button"
                                    class="tool-row"
                                    on:click=handle_images_to_pdf
                                >
                                    {svg_icon(IC_PLUS, 16, "#fb7185")}
                                    {tv(" Create PDF from Images")}
                                </button>
                                <button
                                    type="button"
                                    class="tool-row"
                                    on:click=handle_merge
                                >
                                    {svg_icon(IC_LAYERS, 16, "#f97316")}
                                    {tv(" Combine files (Merge)")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Organize) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| {
                                        set_active_tool.set(Some(StudioToolId::Organize));
                                        set_organize_grid_open.set(true);
                                    }
                                >
                                    {svg_icon(IC_GRID, 16, "#60a5fa")}
                                    {tv(" Organize Pages Grid")}
                                </button>
                                <button
                                    type="button"
                                    class="tool-row"
                                    on:click=move |_| handle_insert_blank_page(current_source_page.get_untracked())
                                >
                                    {svg_icon(IC_FILE, 16, "#38bdf8")}
                                    {tv(" Insert Blank Page")}
                                </button>
                            </>

                            // Group B: Split/Burst, Comment, Draw, Sign, Forms, Compress, Crop, Bates
                            <>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Burst) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_active_tool.set(Some(StudioToolId::Burst))
                                >
                                    {svg_icon(IC_SCISSORS, 16, "#fb923c")}
                                    {tv(" Split / Burst Chunks")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if quick_mode.get() == QuickMode::Comment { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| activate_mode(QuickMode::Comment)
                                >
                                    {svg_icon(IC_COMMENT, 16, "#facc15")}
                                    {tv(" Add Comment (Sticky Note)")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if quick_mode.get() == QuickMode::Draw { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| activate_mode(QuickMode::Draw)
                                >
                                    {svg_icon(IC_PEN, 16, "#fb7185")}
                                    {tv(" Freehand Draw (Ink)")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Sign) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| {
                                        set_active_tool.set(Some(StudioToolId::Sign));
                                        activate_mode(QuickMode::Sign);
                                    }
                                >
                                    {svg_icon(IC_PEN, 16, "#a78bfa")}
                                    {tv(" Fill & Sign")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if right_tab.get() == Some(RightDrawerTab::Forms) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_right_tab.set(Some(RightDrawerTab::Forms))
                                >
                                    {svg_icon(IC_CLIPBOARD, 16, "#22d3ee")}
                                    {tv(" Fill PDF Forms")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Compress) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_active_tool.set(Some(StudioToolId::Compress))
                                >
                                    {svg_icon(IC_COMPRESS, 16, "#fb923c")}
                                    {tv(" Compress a PDF")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Crop) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_active_tool.set(Some(StudioToolId::Crop))
                                >
                                    {svg_icon(IC_CROP, 16, "#34d399")}
                                    {tv(" Crop pages")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Bates) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_active_tool.set(Some(StudioToolId::Bates))
                                >
                                    {svg_icon(IC_HASH, 16, "#818cf8")}
                                    {tv(" Headers, Footers & Bates")}
                                </button>
                            </>

                            // Group C: Stamp, Watermark, Compare, Preflight, Protect, Unlock, Redact, Sanitize, Extract
                            <>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Stamp) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| {
                                        set_active_tool.set(Some(StudioToolId::Stamp));
                                        activate_mode(QuickMode::Stamp);
                                    }
                                >
                                    {svg_icon(IC_STAMP, 16, "#4ade80")}
                                    {tv(" Add a Stamp")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Watermark) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_active_tool.set(Some(StudioToolId::Watermark))
                                >
                                    {svg_icon(IC_DROPLET, 16, "#2dd4bf")}
                                    {tv(" Add Watermark")}
                                </button>
                                <button
                                    type="button"
                                    class="tool-row"
                                    on:click=move |_| handle_compare()
                                >
                                    {svg_icon(IC_COMPARE, 16, "#f472b6")}
                                    {tv(" Compare files (Visual Diff)")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if right_tab.get() == Some(RightDrawerTab::Signatures) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_right_tab.set(Some(RightDrawerTab::Signatures))
                                >
                                    {svg_icon(IC_BADGE, 16, "#a78bfa")}
                                    {tv(" Digital signatures")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if right_tab.get() == Some(RightDrawerTab::Preflight) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_right_tab.set(Some(RightDrawerTab::Preflight))
                                >
                                    {svg_icon(IC_SHIELD, 16, "#4ade80")}
                                    {tv(" Preflight Print Audit")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Protect) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_active_tool.set(Some(StudioToolId::Protect))
                                >
                                    {svg_icon(IC_LOCK, 16, "#facc15")}
                                    {tv(" Protect a PDF (AES-256)")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Unlock) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| set_active_tool.set(Some(StudioToolId::Unlock))
                                >
                                    {svg_icon(IC_UNLOCK, 16, "#94a3b8")}
                                    {tv(" Unlock a PDF")}
                                </button>
                                <button
                                    type="button"
                                    class=move || if active_tool.get() == Some(StudioToolId::Redact) { "tool-row active" } else { "tool-row" }
                                    on:click=move |_| {
                                        set_active_tool.set(Some(StudioToolId::Redact));
                                        activate_mode(QuickMode::Redact);
                                    }
                                >
                                    {svg_icon(IC_EYE_OFF, 16, "#ef4444")}
                                    {tv(" Redact permanently")}
                                </button>
                                <button
                                    type="button"
                                    class="tool-row"
                                    on:click=move |_| handle_sanitize()
                                >
                                    {svg_icon(IC_SHIELD, 16, "#f87171")}
                                    {tv(" Sanitize Hidden Metadata")}
                                </button>
                                <button
                                    type="button"
                                    class="tool-row"
                                    disabled=move || busy.get()
                                    on:click=move |_| run_ocr()
                                >
                                    {svg_icon(IC_SCAN, 16, "#38bdf8")}
                                    {tv(" Recognize Text (OCR)")}
                                </button>
                                <button
                                    type="button"
                                    class="tool-row"
                                    on:click=move |_| handle_extract_text()
                                >
                                    {svg_icon(IC_FILE, 16, "#c084fc")}
                                    {tv(" Extract All Text")}
                                </button>
                            </>
                        </div>

                        // Contextual inline tool configuration box
                        {move || match active_tool.get() {
                            Some(StudioToolId::Edit) => view! {
                                <div class="tool-config-box">
                                    <div style="font-size:12px;color:var(--blue);font-weight:600">
                                        {tv("In-Place PDF Editor")}
                                    </div>
                                    <p style="font-size:11.5px;color:var(--text-muted);line-height:1.4">
                                        {tv("Click any blue text box or violet image box on the page to edit or delete directly.")}
                                    </p>
                                    <button
                                        type="button"
                                        class="btn btn-square"
                                        on:click=move |_| activate_mode(QuickMode::Text)
                                    >
                                        {svg_icon(IC_TYPE, 13, "currentColor")}
                                        {tv(" Add New Text Box")}
                                    </button>
                                    <div style="border-top:1px solid var(--border);padding-top:8px">
                                        <label>{tv("Find & Replace Across PDF")}</label>
                                        <input
                                            class="input"
                                            prop:value=move || find_text_val.get()
                                            on:input=move |ev| set_find_text_val.set(event_target_value(&ev))
                                            placeholder=tv("Find existing text…")
                                            style="margin-bottom:6px"
                                        />
                                        <input
                                            class="input"
                                            prop:value=move || replace_text_val.get()
                                            on:input=move |ev| set_replace_text_val.set(event_target_value(&ev))
                                            placeholder=tv("Replace with…")
                                        />
                                    </div>
                                    <button
                                        type="button"
                                        class="btn btn-primary"
                                        disabled=move || busy.get() || find_text_val.get().trim().is_empty()
                                        on:click=handle_find_replace
                                    >
                                        {tv("Replace All Live")}
                                    </button>
                                </div>
                            }.into_any(),

                            Some(StudioToolId::Export) => view! {
                                <div class="tool-config-box">
                                    <div>
                                        <label>{tv("Export Format")}</label>
                                        <select
                                            class="select"
                                            prop:value=move || export_format.get()
                                            on:change=move |ev| set_export_format.set(event_target_value(&ev))
                                        >
                                            <option value="docx">{tv("Microsoft Word (.docx)")}</option>
                                            <option value="pptx">{tv("Microsoft PowerPoint (.pptx)")}</option>
                                            <option value="xlsx">{tv("Microsoft Excel (.xlsx, tables)")}</option>
                                            <option value="md">"Markdown (.md)"</option>
                                            <option value="html">{tv("Standalone Web Page (.html)")}</option>
                                            <option value="png">{tv("PNG Images (150 DPI)")}</option>
                                            <option value="jpeg">{tv("JPEG Images (150 DPI)")}</option>
                                        </select>
                                    </div>
                                    <button
                                        type="button"
                                        class="btn btn-primary"
                                        disabled=move || busy.get()
                                        on:click=handle_export
                                    >
                                        {tv("Export Now…")}
                                    </button>
                                </div>
                            }.into_any(),

                            Some(StudioToolId::Compress) => view! {
                                <div class="tool-config-box">
                                    <div>
                                        <label>{tv("Compression Level")}</label>
                                        <select
                                            class="select"
                                            prop:value=move || compress_preset.get()
                                            on:change=move |ev| set_compress_preset.set(event_target_value(&ev))
                                        >
                                            <option value="light">{tv("Light (85% JPEG, 2400px)")}</option>
                                            <option value="balanced">{tv("Balanced (68% JPEG, 1600px)")}</option>
                                            <option value="extreme">{tv("Extreme (45% JPEG, 1100px)")}</option>
                                        </select>
                                    </div>
                                    <button
                                        type="button"
                                        class="btn btn-primary"
                                        disabled=move || busy.get()
                                        on:click=handle_compress
                                    >
                                        {tv("Compress & Save…")}
                                    </button>
                                </div>
                            }.into_any(),

                            Some(StudioToolId::Organize) | Some(StudioToolId::Burst) => view! {
                                <div class="tool-config-box">
                                    <div>
                                        <label>{tv("Extract Page Ranges")}</label>
                                        <input
                                            class="input"
                                            prop:value=move || split_spec.get()
                                            on:input=move |ev| set_split_spec.set(event_target_value(&ev))
                                            placeholder="1-3, 5"
                                        />
                                    </div>
                                    <button
                                        type="button"
                                        class="btn btn-primary"
                                        disabled=move || busy.get()
                                        on:click=handle_split
                                    >
                                        {svg_icon(IC_SCISSORS, 13, "currentColor")}
                                        {tv(" Extract Range…")}
                                    </button>
                                    <div style="border-top:1px solid var(--border);padding-top:8px">
                                        <label>{tv("Burst Into Chunks (Pages per file)")}</label>
                                        <input
                                            type="number"
                                            class="input"
                                            min="1"
                                            max=move || tab.with(|t| t.meta.page_count.to_string())
                                            prop:value=move || burst_size.get().to_string()
                                            on:input=move |ev| {
                                                if let Ok(v) = event_target_value(&ev).parse::<u32>() {
                                                    set_burst_size.set(v.max(1));
                                                }
                                            }
                                        />
                                    </div>
                                    <button
                                        type="button"
                                        class="btn"
                                        disabled=move || busy.get()
                                        on:click=handle_burst
                                    >
                                        {tv("Burst to Folder…")}
                                    </button>
                                </div>
                            }.into_any(),

                            Some(StudioToolId::Crop) => view! {
                                <div class="tool-config-box">
                                    <div>
                                        <label>{move || tp(&format!("Trim All Margins ({}%)", crop_margin_pct.get()))}</label>
                                        <input
                                            type="range"
                                            min="1"
                                            max="25"
                                            prop:value=move || crop_margin_pct.get().to_string()
                                            on:input=move |ev| {
                                                if let Ok(v) = event_target_value(&ev).parse::<u32>() {
                                                    set_crop_margin_pct.set(v.clamp(1, 25));
                                                }
                                            }
                                            style="width:100%"
                                        />
                                    </div>
                                    <button
                                        type="button"
                                        class="btn btn-primary"
                                        disabled=move || busy.get()
                                        on:click=handle_crop
                                    >
                                        {tv("Apply Crop Live")}
                                    </button>
                                </div>
                            }.into_any(),

                            Some(StudioToolId::Bates) => view! {
                                <div class="tool-config-box">
                                    <div>
                                        <label>{tv("Header Text")}</label>
                                        <input
                                            class="input"
                                            prop:value=move || header_text.get()
                                            on:input=move |ev| set_header_text.set(event_target_value(&ev))
                                            placeholder=tv("Company / Case Title")
                                        />
                                    </div>
                                    <div>
                                        <label>{tv("Footer Text")}</label>
                                        <input
                                            class="input"
                                            prop:value=move || footer_text.get()
                                            on:input=move |ev| set_footer_text.set(event_target_value(&ev))
                                            placeholder=tv("Confidential")
                                        />
                                    </div>
                                    <div>
                                        <label>{tv("Bates Prefix")}</label>
                                        <input
                                            class="input"
                                            prop:value=move || bates_prefix.get()
                                            on:input=move |ev| set_bates_prefix.set(event_target_value(&ev))
                                            placeholder="EXH-"
                                        />
                                    </div>
                                    <label style="display:flex;align-items:center;gap:6px;cursor:pointer">
                                        <input
                                            type="checkbox"
                                            prop:checked=move || include_page_nums.get()
                                            on:change=move |ev| set_include_page_nums.set(event_target_checked(&ev))
                                        />
                                        {tv("Include \"Page N of M\"")}
                                    </label>
                                    <button
                                        type="button"
                                        class="btn btn-primary"
                                        disabled=move || busy.get()
                                        on:click=handle_bates
                                    >
                                        {tv("Apply Live")}
                                    </button>
                                </div>
                            }.into_any(),

                            Some(StudioToolId::Watermark) => view! {
                                <div class="tool-config-box">
                                    <div>
                                        <label>{tv("Watermark Text")}</label>
                                        <input
                                            class="input"
                                            prop:value=move || watermark_text.get()
                                            on:input=move |ev| set_watermark_text.set(event_target_value(&ev))
                                        />
                                    </div>
                                    <div>
                                        <label>{move || tp(&format!("Opacity ({}%)", (watermark_opacity.get() * 100.0).round() as u32))}</label>
                                        <input
                                            type="range"
                                            min="0.08"
                                            max="0.6"
                                            step="0.04"
                                            prop:value=move || format!("{:.2}", watermark_opacity.get())
                                            on:input=move |ev| {
                                                if let Ok(v) = event_target_value(&ev).parse::<f32>() {
                                                    set_watermark_opacity.set(v.clamp(0.08, 0.6));
                                                }
                                            }
                                            style="width:100%"
                                        />
                                    </div>
                                    <button
                                        type="button"
                                        class="btn btn-primary"
                                        disabled=move || busy.get()
                                        on:click=handle_watermark
                                    >
                                        {tv("Apply Watermark Live")}
                                    </button>
                                </div>
                            }.into_any(),

                            Some(StudioToolId::Protect) | Some(StudioToolId::Unlock) => view! {
                                <div class="tool-config-box">
                                    <div>
                                        <label>
                                            {move || if active_tool.get() == Some(StudioToolId::Protect) {
                                                t("New AES-256 Password")
                                            } else {
                                                t("Current PDF Password")
                                            }}
                                        </label>
                                        <input
                                            type="password"
                                            class="input"
                                            prop:value=move || password_input.get()
                                            on:input=move |ev| set_password_input.set(event_target_value(&ev))
                                            placeholder=tv("Enter password…")
                                        />
                                    </div>
                                    <button
                                        type="button"
                                        class="btn btn-primary"
                                        disabled=move || busy.get() || password_input.get().is_empty()
                                        on:click=handle_protect_or_unlock
                                    >
                                        {move || if active_tool.get() == Some(StudioToolId::Protect) {
                                            t("Encrypt & Save…")
                                        } else {
                                            t("Unlock & Save…")
                                        }}
                                    </button>
                                </div>
                            }.into_any(),

                            _ => ().into_any(),
                        }}
                    </aside>
                    <div
                        class=move || if resizing_left.get() { "sidebar-resizer dragging" } else { "sidebar-resizer" }
                        title=tv("Drag to resize sidebar · Double-click to reset")
                        on:dblclick=move |_| {
                            set_left_drawer_w.set(252.0);
                            tauri_api::storage_set("quinti.studio.left_w", "252");
                        }
                        on:pointerdown=move |ev: leptos::ev::PointerEvent| {
                            ev.prevent_default();
                            if let Some(el) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                                let _ = el.set_pointer_capture(ev.pointer_id());
                            }
                            set_resizing_left.set(true);
                            resize_anchor.set_value(Some((ev.client_x() as f32, left_drawer_w.get_untracked())));
                        }
                        on:pointermove=move |ev: leptos::ev::PointerEvent| {
                            if !resizing_left.get_untracked() {
                                return;
                            }
                            if let Some((start_x, start_w)) = resize_anchor.get_value() {
                                let next = (start_w + (ev.client_x() as f32 - start_x)).clamp(180.0, 480.0);
                                set_left_drawer_w.set(next);
                            }
                        }
                        on:pointerup=move |_| {
                            if resizing_left.get_untracked() {
                                set_resizing_left.set(false);
                                resize_anchor.set_value(None);
                                tauri_api::storage_set("quinti.studio.left_w", &(left_drawer_w.get_untracked().round() as i32).to_string());
                            }
                        }
                        on:pointercancel=move |_| {
                            set_resizing_left.set(false);
                            resize_anchor.set_value(None);
                        }
                    />
                </Show>

                // 3 & 4. Center Document Canvas + Floating Quick Action Rail
                <section class="canvas-area">
                    <div class="floating-quick-bar">
                        <button
                            type="button"
                            class=move || if quick_mode.get() == QuickMode::Select { "quick-tool-btn active" } else { "quick-tool-btn" }
                            title=tv("Select / View (V or Esc)")
                            on:click=move |_| set_quick_mode.set(QuickMode::Select)
                        >
                            {svg_icon(IC_POINTER, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if quick_mode.get() == QuickMode::Hand { "quick-tool-btn active" } else { "quick-tool-btn" }
                            title=tv("Hand Pan Tool (H) — Drag to scroll")
                            on:click=move |_| set_quick_mode.set(QuickMode::Hand)
                        >
                            {svg_icon(IC_HAND, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if quick_mode.get() == QuickMode::EditContent { "quick-tool-btn active" } else { "quick-tool-btn" }
                            title=tv("Edit Existing Text & Images (E)")
                            on:click=move |_| activate_mode(QuickMode::EditContent)
                        >
                            {svg_icon(IC_EDIT, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if quick_mode.get() == QuickMode::Comment { "quick-tool-btn active" } else { "quick-tool-btn" }
                            title=tv("Sticky Note Comment (S)")
                            on:click=move |_| activate_mode(QuickMode::Comment)
                        >
                            {svg_icon(IC_COMMENT, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if quick_mode.get() == QuickMode::Highlight { "quick-tool-btn active" } else { "quick-tool-btn" }
                            title=tv("Highlight Region (U)")
                            on:click=move |_| activate_mode(QuickMode::Highlight)
                        >
                            {svg_icon(IC_HIGHLIGHT, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if quick_mode.get() == QuickMode::Draw { "quick-tool-btn active" } else { "quick-tool-btn" }
                            title=tv("Freehand Ink Draw (D)")
                            on:click=move |_| activate_mode(QuickMode::Draw)
                        >
                            {svg_icon(IC_PEN, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if quick_mode.get() == QuickMode::Text { "quick-tool-btn active" } else { "quick-tool-btn" }
                            title=tv("Add New Text (T)")
                            on:click=move |_| activate_mode(QuickMode::Text)
                        >
                            {svg_icon(IC_TYPE, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if quick_mode.get() == QuickMode::Sign { "quick-tool-btn active" } else { "quick-tool-btn" }
                            title=tv("Fill & Sign")
                            on:click=move |_| activate_mode(QuickMode::Sign)
                        >
                            {svg_icon(IC_PEN, 16, "#a78bfa")}
                        </button>
                        <button
                            type="button"
                            class=move || if quick_mode.get() == QuickMode::Stamp { "quick-tool-btn active" } else { "quick-tool-btn" }
                            title=tv("Add Stamp")
                            on:click=move |_| activate_mode(QuickMode::Stamp)
                        >
                            {svg_icon(IC_STAMP, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if quick_mode.get() == QuickMode::Redact { "quick-tool-btn active" } else { "quick-tool-btn" }
                            title=tv("Permanent Black Redact")
                            on:click=move |_| activate_mode(QuickMode::Redact)
                        >
                            {svg_icon(IC_EYE_OFF, 16, "currentColor")}
                        </button>
                    </div>

                    // Interactive Tool Action Banner
                    <Show when=move || quick_mode.get() != QuickMode::Select>
                        <div class="active-mode-banner">
                            {move || match quick_mode.get() {
                                QuickMode::EditContent => {
                                    if let Some(img) = selected_image_block.get() {
                                        let xname = img.xobject_name.clone();
                                        view! {
                                            <>
                                                <span style="color:#c084fc;font-weight:600">
                                                    {tp(&format!("Selected Image ({xname}):"))}
                                                </span>
                                                <button
                                                    type="button"
                                                    class="btn btn-primary"
                                                    disabled=move || busy.get()
                                                    on:click=handle_replace_image
                                                >
                                                    {tv("Replace Image…")}
                                                </button>
                                                <button
                                                    type="button"
                                                    class="btn btn-danger"
                                                    disabled=move || busy.get()
                                                    on:click=handle_delete_image
                                                >
                                                    {svg_icon(IC_TRASH, 13, "currentColor")}
                                                    {tv(" Delete Image")}
                                                </button>
                                            </>
                                        }.into_any()
                                    } else {
                                        view! {
                                            <span>
                                                <label class="check-field" style="display:inline-flex;margin-right:10px">
                                                    <input
                                                        type="checkbox"
                                                        prop:checked=move || edit_paragraphs.get()
                                                        on:change=move |ev| {
                                                            set_selected_text_block.set(None);
                                                            set_edit_paragraphs.set(event_target_checked(&ev));
                                                        }
                                                    />
                                                    <span>{tv("Whole paragraphs")}</span>
                                                </label>
                                                <strong>{tv("In-Place Edit Mode:")}</strong>
                                                {tv(" Click any blue text box or violet image box on the page to edit live (edits are instant & undoable with ")}
                                                <kbd>"Ctrl+Z"</kbd>
                                                ")."
                                            </span>
                                        }.into_any()
                                    }
                                }
                                QuickMode::Text => view! {
                                    <>
                                        <span>{tv("Click page to place text:")}</span>
                                        <input
                                            class="input"
                                            style="width:200px"
                                            prop:value=move || text_draft.get()
                                            on:input=move |ev| set_text_draft.set(event_target_value(&ev))
                                        />
                                        <input
                                            type="number"
                                            class="input"
                                            style="width:64px"
                                            min="8"
                                            max="72"
                                            prop:value=move || (text_size.get().round() as i32).to_string()
                                            on:input=move |ev| {
                                                if let Ok(v) = event_target_value(&ev).parse::<f32>() {
                                                    set_text_size.set(v.clamp(6.0, 96.0));
                                                }
                                            }
                                        />
                                    </>
                                }.into_any(),
                                QuickMode::Comment => view! {
                                    <>
                                        <span>{tv("Click page to drop sticky note:")}</span>
                                        <input
                                            class="input"
                                            style="width:240px"
                                            prop:value=move || note_comment.get()
                                            on:input=move |ev| set_note_comment.set(event_target_value(&ev))
                                        />
                                    </>
                                }.into_any(),
                                QuickMode::Draw => view! {
                                    <>
                                        <span>{move || tp(&format!("Draw directly on page ({} strokes):", ink_strokes.with(Vec::len)))}</span>
                                        {TEXT_COLORS.iter().copied().map(|c| {
                                            view! {
                                                <button
                                                    type="button"
                                                    on:click=move |_| set_ink_color.set(c)
                                                    style=move || format!(
                                                        "width:20px;height:20px;border-radius:50%;background:{};border:{};cursor:pointer",
                                                        c.css,
                                                        if ink_color.get().css == c.css { "2px solid var(--blue)" } else { "2px solid transparent" }
                                                    )
                                                />
                                            }
                                        }).collect_view()}
                                        <button
                                            type="button"
                                            class="btn"
                                            on:click=move |_| set_ink_strokes.set(Vec::new())
                                        >
                                            {tv("Clear Ink")}
                                        </button>
                                    </>
                                }.into_any(),
                                QuickMode::Highlight => view! {
                                    <span>{tv("Click, drag or resize the yellow highlight box, then click Apply.")}</span>
                                }.into_any(),
                                QuickMode::Redact => view! {
                                    <span style="color:var(--danger)">
                                        {tv("Click, drag or resize the black redaction box over sensitive info, then click Apply.")}
                                    </span>
                                    <span>{tv("or remove a text everywhere:")}</span>
                                    <input
                                        class="input"
                                        style="width:210px"
                                        prop:value=move || redact_query.get()
                                        on:input=move |ev| set_redact_query.set(event_target_value(&ev))
                                        placeholder=tv("Name, ID number, phone…")
                                    />
                                    <button
                                        type="button"
                                        class="btn"
                                        disabled=move || busy.get() || redact_query.get().trim().chars().count() < 2
                                        on:click=handle_redact_text
                                    >
                                        {svg_icon(IC_EYE_OFF, 13, "currentColor")}
                                        {tv(" Redact Everywhere")}
                                    </button>
                                }.into_any(),
                                QuickMode::InsertImage => view! {
                                    <span>{tv("Drag or resize the image box, then click Apply to embed into the PDF.")}</span>
                                }.into_any(),
                                QuickMode::Stamp => view! {
                                    <>
                                        <span>{tv("Stamp:")}</span>
                                        <select
                                            class="select"
                                            style="width:150px"
                                            prop:value=move || stamp_index.get().to_string()
                                            on:change=move |ev| {
                                                if let Ok(idx) = event_target_value(&ev).parse::<usize>() {
                                                    set_stamp_index.set(idx.min(STAMP_PRESETS.len() - 1));
                                                }
                                            }
                                        >
                                            {STAMP_PRESETS.iter().enumerate().map(|(i, s)| {
                                                view! { <option value=i.to_string()>{tv(s.label)}</option> }
                                            }).collect_view()}
                                        </select>
                                    </>
                                }.into_any(),
                                QuickMode::Sign => view! {
                                    <span>
                                        {move || if pending_sig.with(Option::is_some) {
                                            t("Click, drag or resize your signature, then click Apply.")
                                        } else {
                                            t("Draw or type your signature first.")
                                        }}
                                    </span>
                                }.into_any(),
                                QuickMode::Hand => view! {
                                    <span>
                                        <strong>{tv("Hand Pan Tool (H):")}</strong>
                                        {tv(" Click and drag anywhere on the page to scroll smoothly. Press ")}
                                        <kbd>"V"</kbd>
                                        {tv(" or ")}
                                        <kbd>"Esc"</kbd>
                                        {tv(" to return to Select.")}
                                    </span>
                                }.into_any(),
                                QuickMode::DigitalSign => view! {
                                    <span>{tv("Drag or resize the signature box and finish in the panel on the right.")}</span>
                                }.into_any(),
                                QuickMode::FormField => view! {
                                    <span>{tv("Drag or resize the box of the field and finish in the panel on the right.")}</span>
                                }.into_any(),
                                QuickMode::Select => ().into_any(),
                            }}

                            <Show when=move || {
                                let m = quick_mode.get();
                                m != QuickMode::EditContent
                                    && m != QuickMode::Hand
                                    && m != QuickMode::DigitalSign
                                    && m != QuickMode::FormField
                                    && (m != QuickMode::Sign || pending_sig.with(Option::is_some))
                                    && (m != QuickMode::Draw || !ink_strokes.with(Vec::is_empty))
                            }>
                                <button
                                    type="button"
                                    class="btn btn-primary"
                                    disabled=move || busy.get()
                                    on:click=handle_apply_interactive
                                >
                                    {svg_icon(IC_CHECK, 13, "currentColor")}
                                    {tv(" Apply Live")}
                                </button>
                            </Show>

                            <button
                                type="button"
                                class="btn"
                                on:click=move |_| {
                                    set_quick_mode.set(QuickMode::Select);
                                    set_selected_text_block.set(None);
                                    set_selected_image_block.set(None);
                                    set_pending_sig.set(None);
                                    set_pending_insert_image.set(None);
                                    set_ink_strokes.set(Vec::new());
                                }
                            >
                                {tv("Done")}
                            </button>
                        </div>
                    </Show>

                    // Scrollable PDF Page Viewport (2-finger touch pinch + Hand Pan drag + PowerPoint slide nav)
                    <div
                        node_ref=viewer_ref
                        class="viewer-scroll"
                        on:scroll=on_viewer_scroll
                        on:pointerdown=move |ev: web_sys::PointerEvent| {
                            if quick_mode.get_untracked() == QuickMode::Hand
                                && let Some(el) = viewer_ref.get_untracked()
                            {
                                hand_pan_origin.set_value(Some((
                                    ev.client_x(),
                                    ev.client_y(),
                                    el.scroll_left(),
                                    el.scroll_top(),
                                )));
                            }
                        }
                        on:pointermove=move |ev: web_sys::PointerEvent| {
                            if quick_mode.get_untracked() == QuickMode::Hand
                                && let Some((sx, sy, sl, st)) = hand_pan_origin.get_value()
                                && let Some(el) = viewer_ref.get_untracked()
                            {
                                el.set_scroll_left(sl - (ev.client_x() - sx));
                                el.set_scroll_top(st - (ev.client_y() - sy));
                            }
                        }
                        on:pointerup=move |_: web_sys::PointerEvent| {
                            hand_pan_origin.set_value(None);
                        }
                        on:touchstart=move |ev: web_sys::TouchEvent| {
                            let touches = ev.touches();
                            if touches.length() == 2
                                && let (Some(t0), Some(t1)) = (touches.item(0), touches.item(1))
                            {
                                let dx = (t1.client_x() - t0.client_x()) as f64;
                                let dy = (t1.client_y() - t0.client_y()) as f64;
                                pinch_start_dist.set_value(Some((dx * dx + dy * dy).sqrt().max(1.0)));
                                pinch_start_zoom.set_value(visual_zoom.get_untracked());
                            }
                        }
                        on:touchmove=move |ev: web_sys::TouchEvent| {
                            let touches = ev.touches();
                            if touches.length() == 2
                                && let Some(start_dist) = pinch_start_dist.get_value()
                                && let (Some(t0), Some(t1)) = (touches.item(0), touches.item(1))
                            {
                                ev.prevent_default();
                                let dx = (t1.client_x() - t0.client_x()) as f64;
                                let dy = (t1.client_y() - t0.client_y()) as f64;
                                let dist = (dx * dx + dy * dy).sqrt().max(1.0);
                                let ratio = (dist / start_dist) as f32;
                                schedule_pinch_zoom(pinch_start_zoom.get_value() * ratio);
                            }
                        }
                        on:touchend=move |ev: web_sys::TouchEvent| {
                            if ev.touches().length() < 2 {
                                pinch_start_dist.set_value(None);
                            }
                        }
                    >
                        <div class=move || match page_dims.with(|d| d.columns) {
                            Columns::One => "pages-flow",
                            Columns::Two => "pages-flow two",
                            Columns::Book => "pages-flow two book",
                        }>
                            <ForEnumerate
                                each=move || pages.get()
                                key=|p| p.id.clone()
                                children=move |index, item| {
                                    let source_page = item.source_page;
                                    let is_active = Memo::new(move |_| active_index.get() == index.get());
                                    let is_near = Memo::new(move |_| {
                                        let (first, last) = visible_range.get();
                                        let i = index.get();
                                        i + KEEP_AROUND >= first && i <= last + KEEP_AROUND
                                    });
                                    let rotate_delta = Memo::new(move |_| {
                                        pages.with(|l| l.get(index.get()).map(|p| p.rotate_delta).unwrap_or(0))
                                    });
                                    let size = Memo::new(move |_| {
                                        page_dims.with(|d| d.sizes.get(index.get()).copied().unwrap_or((595.0, 842.0)))
                                    });
                                    let image_stamp = Memo::new(move |_| {
                                        is_near.get().then(|| loader.images.with(|m| m.get(&source_page).map(|l| l.stamp))).flatten()
                                    });
                                    let text_stamp = Memo::new(move |_| {
                                        is_near.get().then(|| loader.texts.with(|m| m.get(&source_page).map(|l| l.stamp))).flatten()
                                    });
                                    view! {
                                    <div
                                        class=move || if is_active.get() { "page-stage active" } else { "page-stage" }
                                        on:pointerdown=move |ev| on_stage_pointer_down(ev, index.get_untracked())
                                        on:pointermove=on_stage_pointer_move
                                        on:click=move |ev| {
                                            // Marks lie under the text layer so that their text can be selected
                                            let selecting = window().get_selection().ok().flatten().is_some_and(|s| !s.is_collapsed());
                                            if quick_mode.get_untracked() != QuickMode::Select || selecting || rotate_delta.get_untracked() != 0 {
                                                return;
                                            }
                                            let Some(area) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()).map(|el| el.get_bounding_client_rect()) else {
                                                return;
                                            };
                                            let x = ((ev.client_x() as f64 - area.left()) / area.width().max(1.0)) as f32;
                                            let y = ((ev.client_y() as f64 - area.top()) / area.height().max(1.0)) as f32;
                                            let hit = comments.with_untracked(|list| {
                                                list.iter().flatten()
                                                    .filter(|c| c.page_number == source_page && (c.x..=c.x + c.width).contains(&x) && (c.y..=c.y + c.height).contains(&y))
                                                    .min_by(|a, b| (a.width * a.height).total_cmp(&(b.width * b.height)))
                                                    .map(|c| c.id.clone())
                                            });
                                            if hit.is_some() {
                                                selected_comment.set(hit);
                                                set_right_tab.set(Some(RightDrawerTab::Comments));
                                            }
                                        }
                                        on:pointerup=on_stage_pointer_up
                                        style=move || {
                                            let cursor = match quick_mode.get() {
                                                QuickMode::Hand => "grab",
                                                QuickMode::Text | QuickMode::Comment | QuickMode::Draw => "crosshair",
                                                _ => "default",
                                            };
                                            let (w, h) = size.get();
                                            let z = visual_zoom.get();
                                            format!("cursor:{cursor};width:{:.2}px;height:{:.2}px;", w * z, h * z)
                                        }
                                    >
                                        {move || image_stamp.get().is_none().then(|| view! {
                                            <div class="page-loading">{tv("Rendering page…")}</div>
                                        })}
                                        <Show when=move || image_stamp.get().is_some()>
                                            <img
                                                class="page-img"
                                                src=move || {
                                                    image_stamp.track();
                                                    loader.images.with_untracked(|m| m.get(&source_page).map(|l| l.value.data_url.clone())).unwrap_or_default()
                                                }
                                                alt=tp(&format!("Page {source_page}"))
                                                draggable="false"
                                                style=move || {
                                                    let rot = rotate_delta.get();
                                                    let mut s = String::new();
                                                    if rot != 0 {
                                                        // A quarter turn swaps the sides of the page box
                                                        let (w, h) = size.get();
                                                        let (iw, ih) = if rot % 180 == 0 { (100.0, 100.0) } else { (h / w * 100.0, w / h * 100.0) };
                                                        s.push_str(&format!("position:absolute;left:50%;top:50%;width:{iw:.3}%;height:{ih:.3}%;transform:translate(-50%,-50%) rotate({rot}deg);"));
                                                    }
                                                    if invert_page_dark.get() {
                                                        s.push_str("filter:invert(0.92) hue-rotate(180deg);");
                                                    }
                                                    s
                                                }
                                            />
                                        </Show>

                                        // Transparent 1:1 Aligned Selectable Text Layer (click-drag, double-click, Ctrl+C / Ctrl+A)
                                        <Show when=move || quick_mode.get() == QuickMode::Select && rotate_delta.get() == 0 && text_stamp.get().is_some()>
                                            {move || {
                                                text_stamp.track();
                                                let Some(content) = loader.texts.with_untracked(|m| m.get(&source_page).map(|l| l.value.clone())) else {
                                                    return ().into_any();
                                                };
                                                let page_w_pt = content.page_width_pt.max(1.0);
                                                let page_h_pt = content.page_height_pt.max(1.0);
                                                let spans = content.text_blocks.iter().map(|tb| {
                                                    let fs_cqh = ((tb.font_size / page_h_pt) * 100.0).clamp(0.4, 25.0);
                                                    let target_w_pt = tb.width * page_w_pt;
                                                    let natural_w_pt = measure_text_width_at_100px(
                                                        &tb.text,
                                                        &tb.font_family,
                                                        tb.is_bold,
                                                        tb.is_italic,
                                                    )
                                                    .map(|w100| w100 * (tb.font_size / 100.0))
                                                    .unwrap_or(target_w_pt);
                                                    let scale_x = if natural_w_pt > 0.5 {
                                                        (target_w_pt / natural_w_pt).clamp(0.45, 2.25)
                                                    } else {
                                                        1.0
                                                    };
                                                    let css_family = css_font_family(&tb.font_family);
                                                    let weight = if tb.is_bold { "700" } else { "400" };
                                                    let font_style = if tb.is_italic { "italic" } else { "normal" };
                                                    let style_str = format!(
                                                        "left:{:.4}%;top:{:.4}%;height:{:.4}%;font-size:{:.4}cqh;font-family:{css_family};font-weight:{weight};font-style:{font_style};transform:scaleX({:.4});",
                                                        tb.x * 100.0,
                                                        tb.y * 100.0,
                                                        tb.height * 100.0,
                                                        fs_cqh,
                                                        scale_x,
                                                    );
                                                    view! {
                                                        <div class="pdf-text-span" style=style_str>{tb.text.clone()}</div>
                                                    }
                                                }).collect_view();
                                                view! {
                                                    <div class="pdf-text-layer">{spans}</div>
                                                }.into_any()
                                            }}
                                        </Show>

                                        // Links and comments of the document
                                        <Show when=move || matches!(quick_mode.get(), QuickMode::Select | QuickMode::Hand) && rotate_delta.get() == 0 && is_near.get()>
                                            {move || links.with(|m| m.get(&source_page).cloned()).unwrap_or_default().into_iter().map(|link| {
                                                let target = match (&link.uri, link.page) {
                                                    (Some(uri), _) => uri.clone(),
                                                    (None, Some(page)) => tp(&format!("Go to page {page}")),
                                                    _ => String::new(),
                                                };
                                                let label = target.clone();
                                                view! {
                                                    <button
                                                        type="button"
                                                        class="page-link"
                                                        style=area_style(link.x, link.y, link.width, link.height)
                                                        title=target
                                                        aria-label=label
                                                        on:pointerdown=move |ev| ev.stop_propagation()
                                                        on:click=move |_| match link.uri.clone() {
                                                            Some(uri) => wasm_bindgen_futures::spawn_local(async move {
                                                                match tauri_api::open_link(&uri).await {
                                                                    Ok(()) => on_status.run((StatusKind::Ok, format!("Opening {uri}"))),
                                                                    Err(err) => on_status.run((StatusKind::Err, err)),
                                                                }
                                                            }),
                                                            None => if let Some(page) = link.page {
                                                                go_to_source_page(page);
                                                            },
                                                        }
                                                    />
                                                }
                                            }).collect_view()}
                                            {move || comments.with(|list| {
                                                list.iter().flatten().filter(|c| c.page_number == source_page && c.width > 0.0).cloned().collect::<Vec<_>>()
                                            }).into_iter().map(|c| {
                                                let id = StoredValue::new(c.id.clone());
                                                let kind = t(kind_label(&c.kind));
                                                let title = match (c.author.is_empty(), c.text.is_empty()) {
                                                    (_, true) => kind.to_string(),
                                                    (true, false) => c.text.clone(),
                                                    (false, false) => format!("{}: {}", c.author, c.text),
                                                };
                                                // Drawings may cover the text below, which must stay selectable
                                                let class = if c.kind == "Text" { "page-comment" } else { "page-comment mark" };
                                                view! {
                                                    <button
                                                        type="button"
                                                        class=move || if selected_comment.with(|s| s.as_deref() == Some(&*id.get_value())) { format!("{class} selected") } else { class.to_string() }
                                                        style=area_style(c.x, c.y, c.width, c.height)
                                                        title=title
                                                        on:pointerdown=move |ev| ev.stop_propagation()
                                                        on:click=move |_| {
                                                            selected_comment.set(Some(id.get_value()));
                                                            set_right_tab.set(Some(RightDrawerTab::Comments));
                                                        }
                                                    />
                                                }
                                            }).collect_view()}
                                        </Show>

                                        // What is being placed or edited lives on the active page only
                                        <Show when=move || is_active.get() && !matches!(quick_mode.get(), QuickMode::Select | QuickMode::Hand)>
                                        <div node_ref=stage_ref class="page-tools">
                                        // Clickable Bounding Boxes + Floating Inline Text Popover in Edit PDF Content mode
                                        <Show when=move || quick_mode.get() == QuickMode::EditContent && editable_content.with(Option::is_some)>
                                            {move || {
                                                let Some(content) = editable_content.get() else {
                                                    return ().into_any();
                                                };
                                                let img_boxes = content.image_blocks.into_iter().map(|img| {
                                                    let op_idx = img.op_index;
                                                    let img_for_click = img.clone();
                                                    let style_str = format!(
                                                        "left:{}%;top:{}%;width:{}%;height:{}%",
                                                        img.x * 100.0,
                                                        img.y * 100.0,
                                                        img.width * 100.0,
                                                        img.height * 100.0
                                                    );
                                                    let title_str = tp(&format!(
                                                        "Click to replace or delete image ({})",
                                                        img.xobject_name
                                                    ));
                                                    view! {
                                                        <div
                                                            class=move || {
                                                                if selected_image_block.with(|s| s.as_ref().map(|b| b.op_index) == Some(op_idx)) {
                                                                    "edit-bbox edit-bbox-image selected"
                                                                } else {
                                                                    "edit-bbox edit-bbox-image"
                                                                }
                                                            }
                                                            style=style_str
                                                            title=title_str
                                                            on:click=move |ev: leptos::ev::MouseEvent| {
                                                                ev.stop_propagation();
                                                                set_selected_text_block.set(None);
                                                                set_selected_image_block.set(Some(img_for_click.clone()));
                                                            }
                                                        />
                                                    }
                                                }).collect_view();

                                                let blocks = if edit_paragraphs.get() {
                                                    content.paragraph_blocks
                                                } else {
                                                    content.text_blocks
                                                };
                                                let txt_boxes = blocks.into_iter().map(|tb| {
                                                    let op_idx = tb.op_index;
                                                    let tb_for_click = tb.clone();
                                                    let style_str = format!(
                                                        "left:{}%;top:{}%;width:{}%;height:{}%",
                                                        tb.x * 100.0,
                                                        tb.y * 100.0,
                                                        tb.width * 100.0,
                                                        tb.height * 100.0
                                                    );
                                                    let title_str = tp(&format!("Click to edit in-place: \"{}\"", tb.text));
                                                    view! {
                                                        <div
                                                            class=move || {
                                                                if selected_text_block.with(|s| s.as_ref().map(|b| b.op_index) == Some(op_idx)) {
                                                                    "edit-bbox edit-bbox-text selected"
                                                                } else {
                                                                    "edit-bbox edit-bbox-text"
                                                                }
                                                            }
                                                            style=style_str
                                                            title=title_str
                                                            on:click=move |ev: leptos::ev::MouseEvent| {
                                                                ev.stop_propagation();
                                                                set_selected_image_block.set(None);
                                                                set_edit_block_value.set(tb_for_click.text.clone());
                                                                set_edit_block_font_size.set(tb_for_click.font_size);
                                                                set_edit_color_picked.set(false);
                                                                set_edit_block_bold.set(
                                                                    tb_for_click.is_bold
                                                                        || tb_for_click.font_name.to_ascii_lowercase().contains("bold")
                                                                );
                                                                set_selected_text_block.set(Some(tb_for_click.clone()));
                                                            }
                                                        />
                                                    }
                                                }).collect_view();

                                                view! {
                                                    <>
                                                        {img_boxes}
                                                        {txt_boxes}
                                                    </>
                                                }.into_any()
                                            }}

                                            // Floating Inline Text Editor Popover directly over the PDF page
                                            {move || selected_text_block.get().map(|tb| {
                                                let left_pct = (tb.x * 100.0).clamp(2.0, 55.0);
                                                let top_pct = ((tb.y + tb.height) * 100.0 + 1.5).clamp(2.0, 72.0);
                                                view! {
                                                    <div
                                                        class="inline-edit-popover"
                                                        style=format!("left:{left_pct}%;top:{top_pct}%")
                                                        on:click=move |ev: leptos::ev::MouseEvent| ev.stop_propagation()
                                                        on:pointerdown=move |ev: leptos::ev::PointerEvent| ev.stop_propagation()
                                                    >
                                                        <div class="inline-edit-popover-header">
                                                            <span>{tv("Edit PDF Text In-Place")}</span>
                                                            <button
                                                                type="button"
                                                                class="mini-btn"
                                                                on:click=move |_| set_selected_text_block.set(None)
                                                            >
                                                                {svg_icon(IC_X, 13, "currentColor")}
                                                            </button>
                                                        </div>
                                                        <div class="inline-edit-popover-body">
                                                            <textarea
                                                                class="inline-edit-textarea"
                                                                rows=move || edit_block_value.with(|t| (t.chars().count() / 38 + 1 + t.matches('\n').count()).clamp(2, 9).to_string())
                                                                node_ref=crate::components::takes_focus()
                                                                aria-label=tv("Text")
                                                                prop:value=move || edit_block_value.get()
                                                                on:input=move |ev| set_edit_block_value.set(event_target_value(&ev))
                                                            />
                                                            <div class="inline-edit-controls">
                                                                <input
                                                                    type="number"
                                                                    class="input"
                                                                    style="width:62px"
                                                                    min="6"
                                                                    max="96"
                                                                    prop:value=move || (edit_block_font_size.get().round() as i32).to_string()
                                                                    on:input=move |ev| {
                                                                        if let Ok(v) = event_target_value(&ev).parse::<f32>() {
                                                                            set_edit_block_font_size.set(v.clamp(6.0, 96.0));
                                                                        }
                                                                    }
                                                                    title=tv("Font size (pt)")
                                                                />
                                                                <button
                                                                    type="button"
                                                                    class=move || if edit_block_bold.get() { "btn btn-square btn-primary" } else { "btn btn-square" }
                                                                    style="padding:5px 9px;font-weight:800"
                                                                    on:click=move |_| set_edit_block_bold.update(|b| *b = !*b)
                                                                    title=tv("Toggle Bold")
                                                                >
                                                                    "B"
                                                                </button>
                                                                <div style="display:flex;gap:4px;align-items:center">
                                                                    {TEXT_COLORS.iter().copied().map(|c| {
                                                                        view! {
                                                                            <button
                                                                                type="button"
                                                                                on:click=move |_| {
                                                                                    set_edit_block_color.set(c);
                                                                                    set_edit_color_picked.set(true);
                                                                                }
                                                                                style=move || format!(
                                                                                    "width:18px;height:18px;border-radius:50%;background:{};border:{};cursor:pointer",
                                                                                    c.css,
                                                                                    if edit_color_picked.get() && edit_block_color.get().css == c.css { "2px solid var(--blue)" } else { "2px solid transparent" }
                                                                                )
                                                                            />
                                                                        }
                                                                    }).collect_view()}
                                                                </div>
                                                            </div>
                                                        </div>
                                                        <div class="inline-edit-popover-footer">
                                                            <button
                                                                type="button"
                                                                class="btn btn-danger"
                                                                disabled=move || busy.get()
                                                                on:click=move |_| handle_save_text_block(true)
                                                            >
                                                                {svg_icon(IC_TRASH, 12, "currentColor")}
                                                                {tv(" Delete")}
                                                            </button>
                                                            <button
                                                                type="button"
                                                                class="btn btn-primary"
                                                                disabled=move || busy.get()
                                                                on:click=move |_| handle_save_text_block(false)
                                                            >
                                                                {svg_icon(IC_CHECK, 12, "currentColor")}
                                                                {tv(" Apply Live")}
                                                            </button>
                                                        </div>
                                                    </div>
                                                }
                                            })}
                                        </Show>

                                        // Freehand vector ink live preview
                                        <Show when=move || quick_mode.get() == QuickMode::Draw && !ink_strokes.with(Vec::is_empty)>
                                            <svg
                                                viewBox="0 0 100 100"
                                                preserveAspectRatio="none"
                                                style="position:absolute;inset:0;width:100%;height:100%;pointer-events:none"
                                            >
                                                {move || {
                                                    let stroke_col = ink_color.get().css;
                                                    ink_strokes
                                                        .get()
                                                        .into_iter()
                                                        .map(|stroke| {
                                                            let pts = stroke
                                                                .into_iter()
                                                                .map(|p| format!("{:.2},{:.2}", p.x * 100.0, p.y * 100.0))
                                                                .collect::<Vec<_>>()
                                                                .join(" ");
                                                            view! {
                                                                <polyline
                                                                    fill="none"
                                                                    stroke=stroke_col
                                                                    stroke-width="0.55"
                                                                    stroke-linecap="round"
                                                                    stroke-linejoin="round"
                                                                    points=pts
                                                                />
                                                            }
                                                        })
                                                        .collect_view()
                                                }}
                                            </svg>
                                        </Show>

                                        // Live Add Text preview
                                        <Show when=move || quick_mode.get() == QuickMode::Text>
                                            <div
                                                style=move || {
                                                    let p = text_pos.get();
                                                    let col = edit_block_color.get().css;
                                                    let sz = text_size.get() * visual_zoom.get();
                                                    format!(
                                                        "position:absolute;left:{}%;top:{}%;color:{};font-size:{:.1}px;font-weight:500;border:1px dashed var(--blue);padding:2px 5px;background:rgba(255,255,255,0.78);pointer-events:none;line-height:1.2",
                                                        p.x * 100.0,
                                                        p.y * 100.0,
                                                        col,
                                                        sz
                                                    )
                                                }
                                            >
                                                {move || text_draft.get()}
                                            </div>
                                        </Show>

                                        // Live Sticky Note pin preview
                                        <Show when=move || quick_mode.get() == QuickMode::Comment>
                                            <div
                                                style=move || {
                                                    let p = note_pos.get();
                                                    format!(
                                                        "position:absolute;left:{}%;top:{}%;width:24px;height:24px;border-radius:4px;background:#facc15;border:2px solid #a16207;color:#422006;display:grid;place-items:center;font-weight:900;pointer-events:none",
                                                        p.x * 100.0,
                                                        p.y * 100.0
                                                    )
                                                }
                                            >
                                                "!"
                                            </div>
                                        </Show>

                                        // Draggable + Corner-Resizable Overlays (Signature, Insert Image, Highlight, Redact, Stamp)
                                        <Show when=move || {
                                            let m = quick_mode.get();
                                            (m == QuickMode::Sign && pending_sig.with(Option::is_some))
                                                || m == QuickMode::Highlight
                                                || m == QuickMode::Redact
                                                || m == QuickMode::Stamp
                                                || m == QuickMode::DigitalSign
                                                || m == QuickMode::FormField
                                                || (m == QuickMode::InsertImage && pending_insert_image.with(Option::is_some))
                                        }>
                                            <div
                                                class=move || match quick_mode.get() {
                                                    QuickMode::Sign | QuickMode::InsertImage | QuickMode::DigitalSign | QuickMode::FormField => "overlay-box selected overlay-sig",
                                                    QuickMode::Highlight => "overlay-box selected overlay-highlight",
                                                    QuickMode::Redact => "overlay-box selected overlay-redact",
                                                    _ => "overlay-box selected overlay-stamp",
                                                }
                                                style=move || {
                                                    let r = overlay_rect.get();
                                                    let mut s = format!(
                                                        "left:{}%;top:{}%;width:{}%;height:{}%;",
                                                        r.x * 100.0,
                                                        r.y * 100.0,
                                                        r.width * 100.0,
                                                        r.height * 100.0
                                                    );
                                                    if quick_mode.get() == QuickMode::Stamp {
                                                        let preset = STAMP_PRESETS[stamp_index.get().min(STAMP_PRESETS.len() - 1)];
                                                        s.push_str(&format!("color:{};border-color:{};", preset.css, preset.css));
                                                    }
                                                    s
                                                }
                                                on:pointerdown=move |ev| start_overlay_drag(ev, DragKind::Move)
                                                on:pointermove=move_overlay_drag
                                                on:pointerup=end_overlay_drag
                                            >
                                                {move || match quick_mode.get() {
                                                    QuickMode::Sign => pending_sig.get().map(|src| {
                                                        view! { <img src=src alt=tv("Signature") /> }
                                                    }).into_any(),
                                                    QuickMode::Stamp => {
                                                        let preset = STAMP_PRESETS[stamp_index.get().min(STAMP_PRESETS.len() - 1)];
                                                        view! { <span>{tv(preset.label)}</span> }.into_any()
                                                    }
                                                    QuickMode::DigitalSign => view! {
                                                        <div class="overlay-label">{tv("Digital signature")}</div>
                                                    }.into_any(),
                                                    QuickMode::FormField => view! {
                                                        <div class="overlay-label">{tv("New field")}</div>
                                                    }.into_any(),
                                                    QuickMode::InsertImage => view! {
                                                        <div style="display:grid;place-items:center;height:100%;font-size:12px;font-weight:600;color:var(--blue)">
                                                            {tv("Image Placement Box")}
                                                        </div>
                                                    }.into_any(),
                                                    _ => ().into_any(),
                                                }}
                                                <div
                                                    class="resize-handle resize-handle-se"
                                                    on:pointerdown=move |ev| start_overlay_drag(ev, DragKind::Resize)
                                                    on:pointermove=move_overlay_drag
                                                    on:pointerup=end_overlay_drag
                                                    title=tv("Drag to resize")
                                                />
                                            </div>
                                        </Show>
                                        </div>
                                        </Show>
                                    </div>
                                    }
                                }
                            />
                        </div>
                    </div>

                    // Bottom Floating Quick Pill
                    <div class="bottom-pill">
                        <button
                            type="button"
                            class="chrome-btn"
                            on:click=move |_| set_right_tab.set(Some(RightDrawerTab::Summary))
                        >
                            {svg_icon(IC_SPARKLES, 14, "#c084fc")}
                            {tv(" Quick summary")}
                        </button>
                        <button
                            type="button"
                            class="chrome-btn"
                            on:click=move |_| {
                                set_left_open.set(true);
                                set_active_tool.set(Some(StudioToolId::Edit));
                                activate_mode(QuickMode::EditContent);
                            }
                        >
                            {svg_icon(IC_EDIT, 14, "#38bdf8")}
                            {tv(" Edit PDF")}
                        </button>
                        <button
                            type="button"
                            class="chrome-btn"
                            on:click=move |_| {
                                set_left_open.set(true);
                                set_active_tool.set(Some(StudioToolId::Stamp));
                                activate_mode(QuickMode::Stamp);
                            }
                        >
                            {svg_icon(IC_STAMP, 14, "#4ade80")}
                            {tv(" Add stamp")}
                        </button>
                        <button
                            type="button"
                            class="chrome-btn"
                            on:click=move |_| set_organize_grid_open.set(true)
                        >
                            {svg_icon(IC_GRID, 14, "#60a5fa")}
                            {tv(" Organize")}
                        </button>
                        <button
                            type="button"
                            class="chrome-btn"
                            on:click=move |_| handle_compare()
                        >
                            {svg_icon(IC_COMPARE, 14, "#f472b6")}
                            {tv(" Compare")}
                        </button>
                    </div>
                </section>

                // 5. Right Expandable Inspector Drawer (resizable)
                <Show when=move || right_tab.with(Option::is_some)>
                    <div
                        class=move || if resizing_right.get() { "sidebar-resizer dragging" } else { "sidebar-resizer" }
                        title=tv("Drag to resize panel · Double-click to reset")
                        on:dblclick=move |_| {
                            set_right_drawer_w.set(288.0);
                            tauri_api::storage_set("quinti.studio.right_w", "288");
                        }
                        on:pointerdown=move |ev: leptos::ev::PointerEvent| {
                            ev.prevent_default();
                            if let Some(el) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                                let _ = el.set_pointer_capture(ev.pointer_id());
                            }
                            set_resizing_right.set(true);
                            resize_anchor.set_value(Some((ev.client_x() as f32, right_drawer_w.get_untracked())));
                        }
                        on:pointermove=move |ev: leptos::ev::PointerEvent| {
                            if !resizing_right.get_untracked() {
                                return;
                            }
                            if let Some((start_x, start_w)) = resize_anchor.get_value() {
                                let next = (start_w + (start_x - ev.client_x() as f32)).clamp(220.0, 680.0);
                                set_right_drawer_w.set(next);
                            }
                        }
                        on:pointerup=move |_| {
                            if resizing_right.get_untracked() {
                                set_resizing_right.set(false);
                                resize_anchor.set_value(None);
                                tauri_api::storage_set("quinti.studio.right_w", &(right_drawer_w.get_untracked().round() as i32).to_string());
                            }
                        }
                        on:pointercancel=move |_| {
                            set_resizing_right.set(false);
                            resize_anchor.set_value(None);
                        }
                    />
                    <aside
                        class="right-drawer"
                        style=move || format!("width:{}px", right_drawer_w.get().round() as i32)
                    >
                        <div class="drawer-header">
                            <span>
                                {move || match right_tab.get() {
                                    Some(RightDrawerTab::Thumbnails) => tp(&format!("Pages ({})", pages.with(Vec::len))),
                                    Some(RightDrawerTab::Comments) => tp(&format!("Comments ({})", comments.with(|c| c.as_ref().map_or(0, Vec::len)))),
                                    Some(RightDrawerTab::Bookmarks) => t("Bookmarks").to_string(),
                                    Some(RightDrawerTab::Signatures) => t("Digital signatures").to_string(),
                                    Some(RightDrawerTab::Forms) => t("PDF Form Fields").to_string(),
                                    Some(RightDrawerTab::Preflight) => t("Printing, archiving and accessibility").to_string(),
                                    Some(RightDrawerTab::Metadata) => t("Document Info").to_string(),
                                    Some(RightDrawerTab::Summary) => t("Summary").to_string(),
                                    Some(RightDrawerTab::Text) => t("Extracted Text").to_string(),
                                    Some(RightDrawerTab::Search) => tp(&format!("Search ({})", search_hits.with(Vec::len))),
                                    None => String::new(),
                                }}
                            </span>
                            <button
                                type="button"
                                class="mini-btn"
                                on:click=move |_| set_right_tab.set(None)
                            >
                                {svg_icon(IC_X, 14, "currentColor")}
                            </button>
                        </div>

                        {move || match right_tab.get() {
                            Some(RightDrawerTab::Thumbnails) => view! {
                                <div class="thumb-list">
                                    {move || {
                                        let list = pages.get();
                                        let total = list.len();
                                        list.into_iter().enumerate().map(|(idx, p)| {
                                            let src_page = p.source_page;
                                            let rot = p.rotate_delta;
                                            view! {
                                                <div
                                                    class=move || if active_index.get() == idx { "thumb-card active" } else { "thumb-card" }
                                                    on:click=move |_| set_active_index.set(idx)
                                                >
                                                    <div class="thumb-preview">
                                                        {move || {
                                                            if let Some(url) = thumbnails.with(|m| m.get(&src_page).cloned()) {
                                                                view! {
                                                                    <img
                                                                        src=url
                                                                        alt=tp(&format!("Page {src_page}"))
                                                                        style=format!("transform:rotate({rot}deg)")
                                                                    />
                                                                }.into_any()
                                                            } else {
                                                                view! {
                                                                    <span style="color:#777;font-size:11px">
                                                                        {tp(&format!("Page {src_page}"))}
                                                                    </span>
                                                                }.into_any()
                                                            }
                                                        }}
                                                    </div>
                                                    <div class="thumb-footer">
                                                        <span>{format!("#{}", idx + 1)}</span>
                                                        <div
                                                            class="thumb-controls"
                                                            on:click=move |ev: leptos::ev::MouseEvent| ev.stop_propagation()
                                                        >
                                                            <button
                                                                type="button"
                                                                class="mini-btn"
                                                                disabled=idx == 0
                                                                on:click=move |_| move_page(idx, -1)
                                                            >
                                                                {svg_icon(IC_CHEVRON_UP, 12, "currentColor")}
                                                            </button>
                                                            <button
                                                                type="button"
                                                                class="mini-btn"
                                                                disabled=idx + 1 >= total
                                                                on:click=move |_| move_page(idx, 1)
                                                            >
                                                                {svg_icon(IC_CHEVRON_DOWN, 12, "currentColor")}
                                                            </button>
                                                            <button
                                                                type="button"
                                                                class="mini-btn"
                                                                on:click=move |_| rotate_page(idx)
                                                            >
                                                                {svg_icon(IC_ROTATE_CW, 12, "currentColor")}
                                                            </button>
                                                            <button
                                                                type="button"
                                                                class="mini-btn"
                                                                disabled=total <= 1
                                                                on:click=move |_| delete_page(idx)
                                                            >
                                                                {svg_icon(IC_TRASH, 12, "currentColor")}
                                                            </button>
                                                        </div>
                                                    </div>
                                                </div>
                                            }
                                        }).collect_view()
                                    }}
                                </div>
                            }.into_any(),

                            Some(RightDrawerTab::Comments) => view! {
                                <CommentsPanel
                                    comments=comments
                                    selected=selected_comment
                                    ctx=ctx
                                    on_go_to=Callback::new(go_to_source_page)
                                />
                            }.into_any(),

                            Some(RightDrawerTab::Bookmarks) => view! {
                                <div style="padding:10px;overflow-y:auto;display:flex;flex-direction:column;gap:4px">
                                    {move || match bookmarks.get() {
                                        None => view! {
                                            <p style="color:var(--text-muted);font-size:12px">{tv("Loading bookmarks…")}</p>
                                        }.into_any(),
                                        Some(list) if list.is_empty() => view! {
                                            <p style="color:var(--text-muted);font-size:12px">
                                                {tv("This PDF has no embedded outline bookmarks.")}
                                            </p>
                                        }.into_any(),
                                        Some(list) => list.into_iter().map(|bm| {
                                            let pad_left = 10 + bm.depth * 14;
                                            let page_opt = bm.page_number;
                                            let title = bm.title;
                                            view! {
                                                <button
                                                    type="button"
                                                    class="tool-row"
                                                    style=format!("padding-left:{pad_left}px;font-size:12px")
                                                    on:click=move |_| {
                                                        if let Some(pnum) = page_opt
                                                            && let Some(idx) = pages.with_untracked(|pl| pl.iter().position(|x| x.source_page == pnum))
                                                        {
                                                            set_active_index.set(idx);
                                                        }
                                                    }
                                                >
                                                    {svg_icon(IC_BOOKMARK, 12, "var(--blue)")}
                                                    <span style="flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">
                                                        {title}
                                                    </span>
                                                    {page_opt.map(|pn| view! {
                                                        <span style="color:var(--text-muted);font-size:11px">{format!("p.{pn}")}</span>
                                                    })}
                                                </button>
                                            }
                                        }).collect_view().into_any(),
                                    }}
                                </div>
                            }.into_any(),

                            Some(RightDrawerTab::Signatures) => view! {
                                <SignaturesPanel
                                    signatures=signatures
                                    ctx=ctx
                                    placing=Signal::derive(move || quick_mode.get() == QuickMode::DigitalSign)
                                    rect=overlay_rect
                                    page=current_source_page
                                    drawn=pending_sig
                                    pages_changed=dirty_order
                                    on_place=Callback::new(move |on| activate_mode(if on { QuickMode::DigitalSign } else { QuickMode::Select }))
                                    on_draw=Callback::new(move |_| set_sig_modal_open.set(true))
                                    on_go_to=Callback::new(go_to_source_page)
                                />
                            }.into_any(),

                            Some(RightDrawerTab::Forms) => view! {
                                <FormsPanel
                                    fields=form_fields
                                    draft=form_draft
                                    set_draft=set_form_draft
                                    ctx=ctx
                                    placing=Signal::derive(move || quick_mode.get() == QuickMode::FormField)
                                    rect=overlay_rect
                                    set_rect=set_overlay_rect
                                    page=current_source_page
                                    pages_changed=dirty_order
                                    on_place=Callback::new(move |on| activate_mode(if on { QuickMode::FormField } else { QuickMode::Select }))
                                    on_go_to=Callback::new(go_to_source_page)
                                />
                            }.into_any(),

                            Some(RightDrawerTab::Preflight) => view! {
                                <div style="padding:12px;overflow-y:auto;display:flex;flex-direction:column;gap:10px;font-size:12px">
                                    {move || match preflight.get() {
                                        None => view! {
                                            <p style="color:var(--text-muted)">{tv("Auditing PDF structure…")}</p>
                                        }.into_any(),
                                        Some(rep) => {
                                            let score_color = if rep.score >= 80 {
                                                "#4ade80"
                                            } else if rep.score >= 50 {
                                                "#f59e0b"
                                            } else {
                                                "#ef4444"
                                            };
                                            let issues = rep.issues;
                                            let has_issues = !issues.is_empty();
                                            view! {
                                                <>
                                                    <div style="padding:12px;border-radius:8px;background:var(--bg-input);border:1px solid var(--border);text-align:center">
                                                        <div style=format!("font-size:28px;font-weight:800;color:{score_color}")>
                                                            {format!("{}/100", rep.score)}
                                                        </div>
                                                        <div style="font-size:11px;color:var(--text-muted)">
                                                            {tv("Print & Archival Readiness")}
                                                        </div>
                                                    </div>
                                                    <div><strong>{tv("Fonts: ")}</strong>{tp(&format!("{} ({} unembedded)", rep.font_count, rep.unembedded_fonts.len()))}</div>
                                                    <div><strong>{tv("Images: ")}</strong>{tp(&format!("{} ({} low-res)", rep.image_count, rep.low_res_images.len()))}</div>
                                                    <div><strong>{tv("Metadata: ")}</strong>{if rep.has_metadata { t("Present") } else { t("Stripped / Clean") }}</div>
                                                    <div><strong>{tv("Encrypted: ")}</strong>{if rep.encrypted { t("Yes") } else { "No" }}</div>
                                                    {has_issues.then(|| view! {
                                                        <ul style="padding-left:16px;display:flex;flex-direction:column;gap:6px;color:#fbbf24">
                                                            {issues.into_iter().map(|issue| view! { <li>{tp(&issue)}</li> }).collect_view()}
                                                        </ul>
                                                    })}
                                                </>
                                            }.into_any()
                                        }
                                    }}
                                    <ArchivePanel ctx=ctx pages_changed=dirty_order on_go_to=Callback::new(go_to_source_page) />
                                </div>
                            }.into_any(),

                            Some(RightDrawerTab::Summary) => view! {
                                <div style="padding:12px;display:flex;flex-direction:column;gap:10px;overflow-y:auto">
                                    {move || match summary.get() {
                                        None => view! {
                                            <p style="color:var(--text-muted);font-size:12px">{tv("Generating summary…")}</p>
                                        }.into_any(),
                                        Some(s) => view! {
                                            <>
                                                <div style="font-size:12px;color:#4ade80;font-weight:600">
                                                    {tp(&format!("{} words · ~{} min read · {} pages", s.word_count, s.estimated_read_minutes, s.page_count))}
                                                </div>
                                                <ul style="padding-left:16px;display:flex;flex-direction:column;gap:8px;font-size:12.5px;line-height:1.45">
                                                    {s.key_points.into_iter().map(|pt| view! { <li>{pt}</li> }).collect_view()}
                                                </ul>
                                            </>
                                        }.into_any(),
                                    }}
                                </div>
                            }.into_any(),

                            Some(RightDrawerTab::Metadata) => view! {
                                <div style="padding:12px;display:flex;flex-direction:column;gap:8px;font-size:12px;overflow-y:auto">
                                    {move || {
                                        let m = tab.get().meta;
                                        view! {
                                            <>
                                                <div><strong>{tv("File: ")}</strong>{m.file_name}</div>
                                                <div><strong>{tv("Size: ")}</strong>{format_bytes(m.file_size_bytes)}</div>
                                                <div><strong>{tv("Pages: ")}</strong>{m.page_count}</div>
                                                <div><strong>{tv("PDF Version: ")}</strong>{m.pdf_version}</div>
                                                <div><strong>{tv("Encrypted: ")}</strong>{if m.encrypted { t("Yes") } else { "No" }}</div>
                                                {m.creator.map(|v| view! { <div><strong>{tv("Creator: ")}</strong>{v}</div> })}
                                            </>
                                        }
                                    }}
                                    <div style="height:1px;background:var(--border);margin:6px 0" />
                                    <div style="font-weight:600;font-size:12px">{tv("Edit Document Properties")}</div>
                                    <label style="font-size:11px;color:var(--text-muted)">{tv("Title")}</label>
                                    <input
                                        class="input"
                                        placeholder=tv("Document title")
                                        prop:value=move || meta_title.get()
                                        on:input=move |ev| set_meta_title.set(event_target_value(&ev))
                                    />
                                    <label style="font-size:11px;color:var(--text-muted)">{tv("Author")}</label>
                                    <input
                                        class="input"
                                        placeholder=tv("Author name")
                                        prop:value=move || meta_author.get()
                                        on:input=move |ev| set_meta_author.set(event_target_value(&ev))
                                    />
                                    <label style="font-size:11px;color:var(--text-muted)">{tv("Subject")}</label>
                                    <input
                                        class="input"
                                        placeholder=tv("Subject / topic")
                                        prop:value=move || meta_subject.get()
                                        on:input=move |ev| set_meta_subject.set(event_target_value(&ev))
                                    />
                                    <label style="font-size:11px;color:var(--text-muted)">{tv("Keywords")}</label>
                                    <input
                                        class="input"
                                        placeholder=tv("comma, separated, tags")
                                        prop:value=move || meta_keywords.get()
                                        on:input=move |ev| set_meta_keywords.set(event_target_value(&ev))
                                    />
                                    <button
                                        type="button"
                                        class="btn btn-primary"
                                        disabled=move || busy.get()
                                        on:click=move |_| {
                                            let path = tab.with_untracked(|t| t.meta.file_path.clone());
                                            let t_val = meta_title.get_untracked();
                                            let a_val = meta_author.get_untracked();
                                            let s_val = meta_subject.get_untracked();
                                            let k_val = meta_keywords.get_untracked();
                                            set_busy.set(true);
                                            wasm_bindgen_futures::spawn_local(async move {
                                                match tauri_api::create_temp_output("meta").await {
                                                    Ok(out) => {
                                                        match tauri_api::update_metadata(
                                                            &path,
                                                            Some(&t_val),
                                                            Some(&a_val),
                                                            Some(&s_val),
                                                            Some(&k_val),
                                                            &out,
                                                        )
                                                        .await
                                                        {
                                                            Ok(()) => on_apply_edit.run((
                                                                out,
                                                                "Updated Document Properties".to_string(),
                                                            )),
                                                            Err(err) => on_status.run((StatusKind::Err, err)),
                                                        }
                                                    }
                                                    Err(err) => on_status.run((StatusKind::Err, err)),
                                                }
                                                set_busy.set(false);
                                            });
                                        }
                                    >
                                        {svg_icon(IC_CHECK, 13, "currentColor")}
                                        {tv(" Save Properties Live")}
                                    </button>
                                </div>
                            }.into_any(),

                            Some(RightDrawerTab::Text) => view! {
                                <div style="padding:10px;display:flex;flex-direction:column;gap:8px;flex:1;min-height:0">
                                    <button
                                        type="button"
                                        class="btn btn-square"
                                        on:click=move |_| {
                                            if let Some(txt) = extracted_text.get_untracked() {
                                                if copy_to_clipboard(&txt) {
                                                    on_status.run((StatusKind::Ok, "Copied extracted text to clipboard.".to_string()));
                                                } else {
                                                    on_status.run((StatusKind::Idle, "Clipboard API unavailable in this view.".to_string()));
                                                }
                                            }
                                        }
                                    >
                                        {svg_icon(IC_COPY, 13, "currentColor")}
                                        {tv(" Copy All Text")}
                                    </button>
                                    <pre class="text-preview">
                                        {move || extracted_text.get().unwrap_or_else(|| t("Click Extract All Text to inspect selectable text.").to_string())}
                                    </pre>
                                </div>
                            }.into_any(),

                            Some(RightDrawerTab::Search) => view! {
                                <div style="padding:10px;display:flex;flex-direction:column;gap:8px;overflow-y:auto">
                                    {move || {
                                        let hits = search_hits.get();
                                        if hits.is_empty() {
                                            view! {
                                                <p style="color:var(--text-muted);font-size:12px">{tv("No search results yet.")}</p>
                                            }.into_any()
                                        } else {
                                            hits.into_iter().map(|h| {
                                                let pnum = h.page_number;
                                                let header = tp(&format!("Page {} ({})", h.page_number, h.match_count));
                                                let snip = format!("…{}…", h.snippet);
                                                view! {
                                                    <button
                                                        type="button"
                                                        class="suggested-tile"
                                                        style="align-items:flex-start;text-align:left"
                                                        on:click=move |_| {
                                                            if let Some(idx) = pages.with_untracked(|pl| pl.iter().position(|p| p.source_page == pnum)) {
                                                                set_active_index.set(idx);
                                                            }
                                                        }
                                                    >
                                                        <strong>{header}</strong>
                                                        <span style="font-size:11px;color:var(--text-muted)">{snip}</span>
                                                    </button>
                                                }
                                            }).collect_view().into_any()
                                        }
                                    }}
                                </div>
                            }.into_any(),

                            None => ().into_any(),
                        }}
                    </aside>
                </Show>

                // Right Narrow Utility Rail
                <aside class="right-rail">
                    <div class="rail-group">
                        <button
                            type="button"
                            class=move || if right_tab.get() == Some(RightDrawerTab::Thumbnails) { "rail-btn active" } else { "rail-btn" }
                            title=tv("Page Thumbnails")
                            on:click=move |_| set_right_tab.update(|t| *t = if *t == Some(RightDrawerTab::Thumbnails) { None } else { Some(RightDrawerTab::Thumbnails) })
                        >
                            {svg_icon(IC_LAYERS, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if right_tab.get() == Some(RightDrawerTab::Comments) { "rail-btn active" } else { "rail-btn" }
                            title=tv("Comments")
                            on:click=move |_| set_right_tab.update(|t| *t = if *t == Some(RightDrawerTab::Comments) { None } else { Some(RightDrawerTab::Comments) })
                        >
                            {svg_icon(IC_COMMENT, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if right_tab.get() == Some(RightDrawerTab::Bookmarks) { "rail-btn active" } else { "rail-btn" }
                            title=tv("Bookmarks / Outline")
                            on:click=move |_| set_right_tab.update(|t| *t = if *t == Some(RightDrawerTab::Bookmarks) { None } else { Some(RightDrawerTab::Bookmarks) })
                        >
                            {svg_icon(IC_BOOKMARK, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if right_tab.get() == Some(RightDrawerTab::Forms) { "rail-btn active" } else { "rail-btn" }
                            title=tv("PDF Form Fields")
                            on:click=move |_| set_right_tab.update(|t| *t = if *t == Some(RightDrawerTab::Forms) { None } else { Some(RightDrawerTab::Forms) })
                        >
                            {svg_icon(IC_CLIPBOARD, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if right_tab.get() == Some(RightDrawerTab::Signatures) { "rail-btn active" } else { "rail-btn" }
                            title=tv("Digital signatures")
                            on:click=move |_| set_right_tab.update(|t| *t = if *t == Some(RightDrawerTab::Signatures) { None } else { Some(RightDrawerTab::Signatures) })
                        >
                            {svg_icon(IC_BADGE, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if right_tab.get() == Some(RightDrawerTab::Preflight) { "rail-btn active" } else { "rail-btn" }
                            title=tv("Preflight Print Audit")
                            on:click=move |_| set_right_tab.update(|t| *t = if *t == Some(RightDrawerTab::Preflight) { None } else { Some(RightDrawerTab::Preflight) })
                        >
                            {svg_icon(IC_SHIELD, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if right_tab.get() == Some(RightDrawerTab::Metadata) { "rail-btn active" } else { "rail-btn" }
                            title=tv("Document Properties")
                            on:click=move |_| set_right_tab.update(|t| *t = if *t == Some(RightDrawerTab::Metadata) { None } else { Some(RightDrawerTab::Metadata) })
                        >
                            {svg_icon(IC_INFO, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if invert_page_dark.get() { "rail-btn active" } else { "rail-btn" }
                            title=tv("Document Dark Mode (Invert Paper Colors)")
                            on:click=move |_| set_invert_page_dark.update(|v| *v = !*v)
                        >
                            {svg_icon(IC_MOON, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if view_columns.get() == Columns::One { "rail-btn" } else { "rail-btn active" }
                            title=move || match view_columns.get() {
                                Columns::One => t("Two pages side by side"),
                                Columns::Two => t("Two pages, with the first one as cover"),
                                Columns::Book => t("One page per row"),
                            }
                            on:click=move |_| set_view_columns.update(|c| *c = c.next())
                        >
                            {svg_icon(IC_BOOK, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class=move || if presentation_mode.get() { "rail-btn active" } else { "rail-btn" }
                            title=tv("Fullscreen Presentation Mode (F11 / Ctrl+L)")
                            on:click=move |_| {
                                let next = !presentation_mode.get_untracked();
                                set_presentation_mode.set(next);
                                if next {
                                    set_left_open.set(false);
                                    set_right_tab.set(None);
                                } else {
                                    set_left_open.set(true);
                                }
                                wasm_bindgen_futures::spawn_local(async {
                                    let _ = tauri_api::toggle_fullscreen().await;
                                });
                            }
                        >
                            {svg_icon(IC_MAXIMIZE, 15, "currentColor")}
                        </button>
                    </div>

                    <div class="rail-group">
                        <input
                            node_ref=page_jump_ref
                            class="page-pill-input"
                            prop:value=move || (active_index.get() + 1).to_string()
                            on:input=move |ev| {
                                if let Ok(n) = event_target_value(&ev).parse::<usize>() {
                                    let len = pages.with_untracked(Vec::len);
                                    if n >= 1 && n <= len {
                                        set_active_index.set(n - 1);
                                    }
                                }
                            }
                            // A page that does not exist is not left written
                            on:change=move |_| {
                                if let Some(input) = page_jump_ref.get_untracked() {
                                    input.set_value(&(active_index.get_untracked() + 1).to_string());
                                }
                            }
                            aria-label=tv("Current page")
                        />
                        <span style="font-size:11px;color:var(--text-muted)">
                            {move || pages.with(Vec::len)}
                        </span>

                        <button
                            type="button"
                            class="rail-btn"
                            disabled=move || active_index.get() == 0
                            on:click=move |_| set_active_index.update(|i| *i = i.saturating_sub(1))
                            title=tv("Previous page (PageUp)")
                        >
                            {svg_icon(IC_CHEVRON_UP, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class="rail-btn"
                            disabled=move || { active_index.get() + 1 >= pages.with(Vec::len) }
                            on:click=move |_| {
                                let len = pages.with_untracked(Vec::len);
                                set_active_index.update(|i| *i = (*i + 1).min(len.saturating_sub(1)));
                            }
                            title=tv("Next page (PageDown)")
                        >
                            {svg_icon(IC_CHEVRON_DOWN, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class="rail-btn"
                            on:click=move |_| rotate_page(active_index.get_untracked())
                            title=tv("Rotate page 90°")
                        >
                            {svg_icon(IC_ROTATE_CW, 15, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class="rail-btn"
                            on:click=move |_| set_zoom.update(|z| {
                                let snapped = (*z * 10.0).round() / 10.0;
                                *z = (snapped + 0.10).clamp(0.3, 4.0);
                            })
                            title=tv("Zoom in +10% (Ctrl+= or Ctrl+Scroll Up)")
                        >
                            {svg_icon(IC_ZOOM_IN, 16, "currentColor")}
                        </button>
                        <button
                            type="button"
                            class="rail-btn"
                            style="font-size:10px;font-weight:600;padding:2px 0"
                            on:click=move |_| set_zoom.set(1.0)
                            title=tv("Reset zoom to 100% (Ctrl+1)")
                        >
                            {move || format!("{}%", (visual_zoom.get() * 100.0).round() as i32)}
                        </button>
                        <button
                            type="button"
                            class="rail-btn"
                            on:click=move |_| set_zoom.update(|z| {
                                let snapped = (*z * 10.0).round() / 10.0;
                                *z = (snapped - 0.10).clamp(0.3, 4.0);
                            })
                            title=tv("Zoom out -10% (Ctrl+- or Ctrl+Scroll Down)")
                        >
                            {svg_icon(IC_ZOOM_OUT, 16, "currentColor")}
                        </button>
                    </div>
                </aside>
            </div>

            // Full-Screen Drag-and-Drop Organize Pages Grid
            <Show when=move || organize_grid_open.get()>
                <OrganizeGridView
                    pages=pages
                    thumbnails=thumbnails
                    busy=busy
                    on_change_pages=Callback::new(move |next: Vec<OrganizeGridItem>| {
                        set_pages.set(next);
                        set_dirty_order.set(true);
                    })
                    on_insert_blank_after=Callback::new(move |after_page: u32| {
                        handle_insert_blank_page(after_page);
                    })
                    on_extract_selected=Callback::new(move |nums: Vec<u32>| {
                        handle_extract_selected(nums);
                    })
                    on_save=Callback::new(move |_| handle_save_organized_live())
                    on_close=Callback::new(move |_| set_organize_grid_open.set(false))
                />
            </Show>

            {move || print_file.get().map(|path| view! {
                <PrintModal
                    path=path
                    title=tab.with_untracked(|t| t.meta.file_name.clone())
                    current=active_index.get_untracked()
                    on_close=Callback::new(move |()| set_print_file.set(None))
                    on_done=Callback::new(move |text: String| {
                        set_print_file.set(None);
                        on_status.run((StatusKind::Ok, text));
                    })
                />
            })}

            // Signature Modal (Draw or Type transparent PNG)
            <Show when=move || sig_modal_open.get()>
                <SignatureModal
                    on_apply=Callback::new(move |png: String| {
                        set_pending_sig.set(Some(png));
                        if quick_mode.get_untracked() != QuickMode::DigitalSign {
                            set_quick_mode.set(QuickMode::Sign);
                        }
                        set_sig_modal_open.set(false);
                    })
                    on_close=Callback::new(move |_| set_sig_modal_open.set(false))
                />
            </Show>

            // Visual Compare Diff Modal
            {move || compare_report.get().map(|rep| {
                let heading = tp(&format!(
                    "Visual Compare — Page {} ({:.2}% pixel diff)",
                    rep.page_number, rep.diff_pixel_percent
                ));
                let sub = tp(&format!(
                    "Magenta pixels highlight visual differences between Document A ({}p) and Document B ({}p).",
                    rep.pages_a, rep.pages_b
                ));
                let added_title = tp(&format!("Added Lines ({})", rep.added_lines.len()));
                let added_body = if rep.added_lines.is_empty() {
                    t("(None)").to_string()
                } else {
                    rep.added_lines.join("\n")
                };
                let removed_title = tp(&format!("Removed Lines ({})", rep.removed_lines.len()));
                let removed_body = if rep.removed_lines.is_empty() {
                    t("(None)").to_string()
                } else {
                    rep.removed_lines.join("\n")
                };
                view! {
                    <div class="modal-backdrop" on:click=move |_| set_compare_report.set(None)>
                        <div
                            class="modal"
                            style="width:780px;max-height:88vh"
                            on:click=move |ev: leptos::ev::MouseEvent| ev.stop_propagation()
                        >
                            <div class="modal-header">
                                <h3>{heading}</h3>
                                <button
                                    type="button"
                                    class="mini-btn"
                                    on:click=move |_| set_compare_report.set(None)
                                >
                                    {svg_icon(IC_X, 16, "currentColor")}
                                </button>
                            </div>
                            <p style="font-size:12px;color:var(--text-muted)">{sub}</p>
                            <div style="display:grid;grid-template-columns:1.3fr 1fr;gap:12px;overflow:auto">
                                <div style="background:#fff;border-radius:6px;overflow:hidden">
                                    <img
                                        src=rep.diff_data_url
                                        alt=tv("Visual diff")
                                        style="width:100%;display:block"
                                    />
                                </div>
                                <div style="display:flex;flex-direction:column;gap:8px;font-size:12px">
                                    <strong style="color:#4ade80">{added_title}</strong>
                                    <pre class="text-preview" style="max-height:160px">{added_body}</pre>
                                    <strong style="color:#f87171">{removed_title}</strong>
                                    <pre class="text-preview" style="max-height:160px">{removed_body}</pre>
                                </div>
                            </div>
                            <div class="modal-actions">
                                <button
                                    type="button"
                                    class="btn btn-primary"
                                    on:click=move |_| set_compare_report.set(None)
                                >
                                    {tv("Close")}
                                </button>
                            </div>
                        </div>
                    </div>
                }
            })}
        </>
    }
}
