use crate::components::edit_ctx::EditCtx;
use crate::i18n::{t, tp, tv};
use crate::icons::*;
use crate::tauri_api::{self, FormFieldInfo, FormFieldSpec, NormalizedRect};
use leptos::prelude::*;
use std::collections::HashMap;

/// Kind, its name, and size of its box when it is chosen
const KINDS: &[(&str, &str, (f32, f32))] = &[
    ("text", "Text, one line", (0.40, 0.03)),
    ("paragraph", "Text, several lines", (0.60, 0.12)),
    ("checkbox", "Checkbox", (0.026, 0.018)),
    ("radio", "Options, only one can be chosen", (0.30, 0.09)),
    ("dropdown", "Drop-down list", (0.30, 0.03)),
];

#[component]
pub fn FormsPanel(
    fields: ReadSignal<Option<Vec<FormFieldInfo>>>,
    /// Values typed so far, by field name
    draft: ReadSignal<HashMap<String, String>>,
    set_draft: WriteSignal<HashMap<String, String>>,
    ctx: EditCtx,
    /// Whether the box of a new field is being placed
    placing: Signal<bool>,
    rect: ReadSignal<NormalizedRect>,
    set_rect: WriteSignal<NormalizedRect>,
    page: Signal<u32>,
    pages_changed: ReadSignal<bool>,
    on_place: Callback<bool>,
    on_go_to: Callback<u32>,
) -> impl IntoView {
    let busy = ctx.busy;
    let kind = RwSignal::new("text");
    let name = RwSignal::new(String::new());
    let options = RwSignal::new(String::new());
    let required = RwSignal::new(false);
    let has_options = move || matches!(kind.get(), "radio" | "dropdown");

    let is_filled = move || {
        fields.with_untracked(|list| {
            draft.with_untracked(|d| {
                list.iter()
                    .flatten()
                    .any(|f| d.get(&f.name).is_some_and(|v| *v != f.value))
            })
        })
    };
    // Adding or removing a field reads the form again: what was typed must be in the file by then
    let change = move |label: &'static str, work: Change| {
        if pages_changed.get_untracked() {
            ctx.fail("Apply the page changes before changing the form");
            return;
        }
        let typed = is_filled().then(|| draft.get_untracked());
        let spec_page = page.get_untracked();
        ctx.run("form", move |path, out| async move {
            let path = match typed {
                Some(values) => {
                    let filled = tauri_api::create_temp_output("filled").await?;
                    tauri_api::fill_form_fields(&path, &values, &filled).await?;
                    filled
                }
                None => path,
            };
            match work {
                Change::Fill => tauri_api::copy_file(&path, &out).await?,
                Change::Delete(name) => tauri_api::delete_form_field(&path, &name, &out).await?,
                Change::Add(mut spec) => {
                    spec.page = spec_page;
                    tauri_api::add_form_field(&path, &spec, &out).await?;
                    name.try_set(String::new());
                    options.try_set(String::new());
                }
            }
            Ok(label.to_string())
        });
    };
    let add = move || {
        if busy.get_untracked() || name.with_untracked(|n| n.trim().is_empty()) {
            return;
        }
        let spec = FormFieldSpec {
            kind: kind.get_untracked().to_string(),
            name: name.get_untracked(),
            page: page.get_untracked(),
            rect: rect.get_untracked(),
            options: options.with_untracked(|o| o.lines().map(str::to_string).collect()),
            required: required.get_untracked(),
        };
        change("Field added to the form", Change::Add(spec));
    };

    let control = move |f: &FormFieldInfo| {
        let key = f.name.clone();
        let shown = f.name.clone();
        let value = move || draft.with(|d| d.get(&shown).cloned().unwrap_or_default());
        let set = move |value: String| {
            set_draft.update(|d| {
                d.insert(key.clone(), value);
            });
        };
        let (label, disabled) = (f.name.clone(), f.read_only);
        match (f.field_type.as_str(), f.options.len()) {
            ("button", 1) => {
                let on = f.options[0].value.clone();
                let state = on.clone();
                view! {
                    <label class="check-field">
                        <input
                            type="checkbox"
                            disabled=disabled
                            prop:checked=move || value() == state
                            on:change=move |ev| set(if event_target_checked(&ev) { on.clone() } else { "Off".into() })
                        />
                        <span>{label}</span>
                    </label>
                }
                .into_any()
            }
            ("button", n) if n > 1 => {
                let choices = f.options.clone();
                view! {
                    <fieldset class="field-group" disabled=disabled>
                        <legend>{label.clone()}</legend>
                        {choices.into_iter().map(|o| {
                            let (value, set, state) = (value.clone(), set.clone(), o.value.clone());
                            view! {
                                <label class="check-field">
                                    <input
                                        type="radio"
                                        name=format!("form-{label}")
                                        prop:checked=move || value() == state
                                        on:change=move |_| set(o.value.clone())
                                    />
                                    <span>{o.label}</span>
                                </label>
                            }
                        }).collect_view()}
                    </fieldset>
                }
                .into_any()
            }
            ("choice", n) if n > 0 => {
                let choices = f.options.clone();
                view! {
                    <label class="field">
                        <span>{label}</span>
                        <select class="select" disabled=disabled on:change=move |ev| set(event_target_value(&ev))>
                            <option value="" selected={ let value = value.clone(); move || value().is_empty() }>"—"</option>
                            {choices.into_iter().map(|o| {
                                let (value, state) = (value.clone(), o.value.clone());
                                view! { <option value=o.value selected=move || value() == state>{o.label}</option> }
                            }).collect_view()}
                        </select>
                    </label>
                }
                .into_any()
            }
            ("signature", _) => {
                view! { <p class="panel-hint">{label}" · "{tv("signature")}</p> }.into_any()
            }
            _ if f.multiline => view! {
                <label class="field">
                    <span>{label}</span>
                    <textarea
                        class="input"
                        rows="3"
                        disabled=disabled
                        prop:value=value
                        on:input=move |ev| set(event_target_value(&ev))
                    />
                </label>
            }
            .into_any(),
            _ => view! {
                <label class="field">
                    <span>{label}</span>
                    <input
                        class="input"
                        disabled=disabled
                        prop:value=value
                        on:input=move |ev| set(event_target_value(&ev))
                    />
                </label>
            }
            .into_any(),
        }
    };

    let row = move |f: FormFieldInfo| {
        let input = control(&f);
        let page = f.page_number;
        let removable = f.field_type != "signature";
        view! {
            <div class="form-row">
                {input}
                <div class="comment-actions">
                    {page.map(|page| view! {
                        <button type="button" class="link-btn" on:click=move |_| on_go_to.run(page)>
                            {tp(&format!("Go to page {page}"))}
                        </button>
                    })}
                    {removable.then(|| {
                        let label = tp(&format!("Delete the field {}", f.name));
                        view! {
                            <button
                                type="button"
                                class="mini-btn"
                                title=label.clone()
                                aria-label=label
                                disabled=move || busy.get()
                                on:click=move |_| change("Field removed from the form", Change::Delete(f.name.clone()))
                            >
                                {svg_icon(IC_TRASH, 12, "currentColor")}
                            </button>
                        }
                    })}
                </div>
            </div>
        }
    };

    let new_field = move || {
        view! {
            <form
                class="signature-form"
                on:submit=move |ev| {
                    ev.prevent_default();
                    add();
                }
            >
                <label class="field">
                    <span>{tv("Kind of field")}</span>
                    <select
                        class="select"
                        on:change=move |ev| {
                            let value = event_target_value(&ev);
                            if let Some((id, _, (w, h))) = KINDS.iter().find(|k| k.0 == value) {
                                kind.set(id);
                                set_rect.update(|r| {
                                    (r.width, r.height) = (*w, *h);
                                    r.x = r.x.min(1.0 - w);
                                    r.y = r.y.min(1.0 - h);
                                });
                            }
                        }
                    >
                        {KINDS.iter().map(|(id, label, _)| view! {
                            <option value=*id selected=move || kind.get() == *id>{tv(label)}</option>
                        }).collect_view()}
                    </select>
                </label>
                <label class="field">
                    <span>{tv("Name of the field")}</span>
                    <input
                        class="input"
                        maxlength="80"
                        prop:value=move || name.get()
                        on:input=move |ev| name.set(event_target_value(&ev))
                    />
                </label>
                <Show when=has_options>
                    <label class="field">
                        <span>{tv("Options, one per line")}</span>
                        <textarea
                            class="input"
                            rows="4"
                            prop:value=move || options.get()
                            on:input=move |ev| options.set(event_target_value(&ev))
                        />
                    </label>
                </Show>
                <label class="check-field">
                    <input
                        type="checkbox"
                        prop:checked=move || required.get()
                        on:change=move |ev| required.set(event_target_checked(&ev))
                    />
                    <span>{tv("Must be filled in")}</span>
                </label>
                <p class="panel-hint">{tv("Drag the box on the page to the place of the field.")}</p>
                <div class="comment-actions">
                    <button type="button" class="btn" on:click=move |_| on_place.run(false)>
                        {tv("Done")}
                    </button>
                    <button
                        type="submit"
                        class="btn btn-primary"
                        disabled=move || busy.get() || name.with(|n| n.trim().is_empty())
                    >
                        {tv("Add field")}
                    </button>
                </div>
            </form>
        }
    };

    view! {
        <div class="comments-panel">
            <Show
                when=move || placing.get()
                fallback=move || view! {
                    <button type="button" class="btn" disabled=move || busy.get() on:click=move |_| {
                        kind.set("text");
                        on_place.run(true);
                    }>
                        {svg_icon(IC_PLUS, 13, "currentColor")}
                        {tv(" New field")}
                    </button>
                }
            >
                {new_field()}
            </Show>
            {move || match fields.get() {
                None => view! { <p class="panel-hint">{tv("Scanning AcroForm fields…")}</p> }.into_any(),
                Some(list) if list.is_empty() => view! {
                    <p class="panel-hint">
                        {tv("This PDF has no fields to fill in. Add them here, or write over the page with Add Text.")}
                    </p>
                }.into_any(),
                Some(list) => view! {
                    {list.into_iter().map(row).collect_view()}
                    <button
                        type="button"
                        class="btn btn-primary"
                        disabled=move || busy.get()
                        on:click=move |_| change(t("Filled PDF form fields"), Change::Fill)
                    >
                        {svg_icon(IC_CHECK, 13, "currentColor")}
                        {tv(" Fill Form Live")}
                    </button>
                }.into_any(),
            }}
        </div>
    }
}

enum Change {
    Fill,
    Add(FormFieldSpec),
    Delete(String),
}
