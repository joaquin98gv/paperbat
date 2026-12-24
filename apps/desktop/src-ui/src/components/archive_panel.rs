use crate::components::edit_ctx::EditCtx;
use crate::i18n::{t, tp, tv};
use crate::tauri_api::{self, AccessibilityOptions, AccessibilityReport};
use leptos::prelude::*;

const LANGUAGES: &[(&str, &str)] = &[
    ("es", "Spanish"),
    ("en", "English"),
    ("pt", "Portuguese"),
    ("fr", "French"),
    ("de", "German"),
    ("it", "Italian"),
];

/// Prepare the document for screen readers and for long-term archiving.
#[component]
pub fn ArchivePanel(
    ctx: EditCtx,
    pages_changed: ReadSignal<bool>,
    on_go_to: Callback<u32>,
) -> impl IntoView {
    let busy = ctx.busy;
    let report = RwSignal::new(None::<Result<AccessibilityReport, String>>);
    let title = RwSignal::new(String::new());
    let language = RwSignal::new("es".to_string());
    let descriptions = RwSignal::new(Vec::<String>::new());

    let shown_path = Memo::new(move |_| ctx.tab.with(|t| t.meta.file_path.clone()));
    Effect::new(move |_| {
        let path = shown_path.get();
        report.set(None);
        wasm_bindgen_futures::spawn_local(async move {
            let found = tauri_api::check_accessibility(&path).await;
            // Another version may have been opened meanwhile
            if shown_path.try_get_untracked().as_ref() != Some(&path) {
                return;
            }
            if let Ok(found) = &found {
                title.set(found.title.clone());
                let code = found.language.split('-').next().unwrap_or_default();
                if LANGUAGES.iter().any(|(own, _)| *own == code) {
                    language.set(code.to_string());
                }
                let own = found.pictures.iter().map(|p| p.description.clone());
                descriptions.set(own.collect());
            }
            report.set(Some(found));
        });
    });

    let is_ready = move || {
        if pages_changed.get_untracked() {
            ctx.fail("Apply the page changes first");
            return false;
        }
        !busy.get_untracked()
    };
    let prepare = move |_| {
        if !is_ready() {
            return;
        }
        let options = AccessibilityOptions {
            title: title.get_untracked().trim().to_string(),
            language: language.get_untracked(),
            descriptions: descriptions.get_untracked(),
        };
        if options.title.is_empty() {
            ctx.fail("Write a title for the document");
            return;
        }
        ctx.run("accessible", move |path, out| async move {
            tauri_api::make_accessible(&path, &options, &out).await?;
            Ok("Document prepared for screen readers".to_string())
        });
    };
    let archive = move |_| {
        if !is_ready() {
            return;
        }
        ctx.run("pdfa", |path, out| async move {
            let done = tauri_api::convert_to_pdfa(&path, &out).await?;
            Ok(if !done.drawn_pages.is_empty() {
                let pages: Vec<String> = done.drawn_pages.iter().map(u32::to_string).collect();
                format!(
                    "Converted to PDF/A. Pages kept as an image: {}",
                    pages.join(", ")
                )
            } else if !done.removed.is_empty() {
                let removed: Vec<String> = done.removed.iter().map(|r| tp(r)).collect();
                format!("Converted to PDF/A without: {}", removed.join(", "))
            } else {
                "Converted to PDF/A for long-term archiving".to_string()
            })
        });
    };

    let check = |good: bool, text: String| {
        let (mark, color) = if good {
            ("✓", "#4ade80")
        } else {
            ("!", "#fbbf24")
        };
        view! {
            <li style="display:flex;gap:8px">
                <strong style=format!("color:{color}") aria-hidden="true">{mark}</strong>
                <span>{text}</span>
            </li>
        }
    };
    let state = move |r: AccessibilityReport| {
        let undescribed = r
            .pictures
            .iter()
            .filter(|p| p.description.trim().is_empty())
            .count();
        let images = r.pages_without_text.len();
        view! {
            <ul style="list-style:none;padding:0;margin:0;display:flex;flex-direction:column;gap:6px">
                {check(r.tagged, t(if r.tagged { "It says what each part is and in which order to read it" } else { "It does not say what each part is nor in which order to read it" }).to_string())}
                {check(!r.title.is_empty(), t(if r.title.is_empty() { "It has no title" } else { "It has a title" }).to_string())}
                {check(!r.language.is_empty(), t(if r.language.is_empty() { "It does not say its language" } else { "It says its language" }).to_string())}
                {(!r.pictures.is_empty()).then(|| check(undescribed == 0, if undescribed == 0 { t("Every picture has a description").to_string() } else { tp(&format!("{undescribed} picture(s) without a description")) }))}
                {(images > 0).then(|| check(false, tp(&format!("{images} page(s) are only an image: recognize their text first (OCR)"))))}
            </ul>
            {r.pictures.into_iter().enumerate().map(|(i, picture)| view! {
                <label class="field">
                    <span>{match picture.page {
                        Some(page) => view! {
                            <button type="button" class="link-btn" on:click=move |_| on_go_to.run(page)>
                                {tp(&format!("Picture {} · Page {page}", i + 1))}
                            </button>
                        }.into_any(),
                        None => tp(&format!("Picture {}", i + 1)).into_any(),
                    }}</span>
                    <input
                        type="text"
                        class="input"
                        placeholder=tv("What does it show?")
                        prop:value=move || descriptions.with(|d| d.get(i).cloned().unwrap_or_default())
                        on:input=move |ev| descriptions.update(|d| if let Some(own) = d.get_mut(i) { *own = event_target_value(&ev) })
                    />
                </label>
            }).collect_view()}
        }
    };

    view! {
        <section class="archive-panel">
            <h4>{tv("Accessibility")}</h4>
            {move || match report.get() {
                None => view! { <p class="panel-hint">{tv("Checking…")}</p> }.into_any(),
                Some(Err(err)) => view! { <p class="panel-hint">{tp(&err)}</p> }.into_any(),
                Some(Ok(found)) => state(found).into_any(),
            }}
            <label class="field">
                <span>{tv("Title of the document")}</span>
                <input
                    type="text"
                    class="input"
                    prop:value=move || title.get()
                    on:input=move |ev| title.set(event_target_value(&ev))
                />
            </label>
            <label class="field">
                <span>{tv("Language of the document")}</span>
                <select
                    class="input"
                    prop:value=move || language.get()
                    on:change=move |ev| language.set(event_target_value(&ev))
                >
                    {LANGUAGES.iter().map(|(code, name)| view! {
                        <option value=*code selected=move || language.get() == *code>{tv(name)}</option>
                    }).collect_view()}
                </select>
            </label>
            <button type="button" class="btn btn-primary" disabled=move || busy.get() on:click=prepare>
                {tv("Prepare for screen readers")}
            </button>

            <h4>{tv("Archive for years (PDF/A)")}</h4>
            <p class="panel-hint">
                {tv("Keeps the fonts and colors inside the file, so it looks the same on any computer in the future. Archives, courts and public offices often ask for it.")}
            </p>
            <p class="panel-hint">
                {tv("Do it last: later changes may break the format. Digital signatures are lost.")}
            </p>
            <button type="button" class="btn" disabled=move || busy.get() on:click=archive>
                {tv("Convert to PDF/A")}
            </button>
        </section>
    }
}
