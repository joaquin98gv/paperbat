use crate::components::edit_ctx::EditCtx;
use crate::i18n::{t, tp, tv};
use crate::icons::*;
use crate::tauri_api::{self, CommentInfo};
use leptos::prelude::*;

const AUTHOR_KEY: &str = "quinti.author";

/// Name that signs the comments.
pub fn author() -> String {
    tauri_api::storage_get(AUTHOR_KEY)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| t("Quinti User").to_string())
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "Text" => "Note",
        "FreeText" => "Text box",
        "Highlight" => "Highlighted text",
        "Underline" | "Squiggly" => "Underlined text",
        "StrikeOut" => "Struck out text",
        "Ink" => "Drawing",
        "Stamp" => "Stamp",
        "Caret" => "Insertion",
        "FileAttachment" => "Attached file",
        _ => "Shape",
    }
}

fn shown_date(date: Option<&str>) -> String {
    let Some(date) = date else {
        return String::new();
    };
    let date = js_sys::Date::new(&date.into());
    if date.get_time().is_nan() {
        return String::new();
    }
    let options = js_sys::Object::new();
    for (key, value) in [("dateStyle", "medium"), ("timeStyle", "short")] {
        let _ = js_sys::Reflect::set(&options, &key.into(), &value.into());
    }
    date.to_locale_string(t("en-US"), &options).into()
}

/// What is being written, and where.
#[derive(Clone, PartialEq)]
enum Draft {
    Reply(String),
    Edit(String),
}

#[component]
pub fn CommentsPanel(
    comments: ReadSignal<Option<Vec<CommentInfo>>>,
    selected: RwSignal<Option<String>>,
    ctx: EditCtx,
    on_go_to: Callback<u32>,
) -> impl IntoView {
    let name = RwSignal::new(tauri_api::storage_get(AUTHOR_KEY).unwrap_or_default());
    let draft = RwSignal::new(None::<Draft>);
    let text = RwSignal::new(String::new());
    let busy = ctx.busy;

    let send = move || {
        let written = text.get_untracked();
        let Some(what) = draft.get_untracked() else {
            return;
        };
        if written.trim().is_empty() || busy.get_untracked() {
            return;
        }
        draft.set(None);
        ctx.run("comment", move |path, out| async move {
            match what {
                Draft::Reply(id) => {
                    tauri_api::reply_comment(&path, &id, &author(), &written, &out).await?;
                    Ok("Reply added".to_string())
                }
                Draft::Edit(id) => {
                    tauri_api::edit_comment(&path, &id, &written, &out).await?;
                    Ok("Comment changed".to_string())
                }
            }
        });
    };
    let remove = move |id: String| {
        ctx.run("comment", move |path, out| async move {
            tauri_api::delete_comment(&path, &id, &out).await?;
            Ok("Comment deleted".to_string())
        });
    };
    let editor = move || {
        view! {
            <div class="comment-editor">
                <textarea
                    class="input"
                    rows="3"
                    node_ref=crate::components::takes_focus()
                    placeholder=tv("Write here…")
                    prop:value=move || text.get()
                    on:input=move |ev| text.set(event_target_value(&ev))
                    on:keydown=move |ev| {
                        ev.stop_propagation();
                        if ev.key() == "Enter" && ev.ctrl_key() {
                            ev.prevent_default();
                            send();
                        } else if ev.key() == "Escape" {
                            draft.set(None);
                        }
                    }
                />
                <div class="comment-actions">
                    <button type="button" class="btn" on:click=move |_| draft.set(None)>
                        {tv("Cancel")}
                    </button>
                    <button
                        type="button"
                        class="btn btn-primary"
                        disabled=move || busy.get() || text.with(|t| t.trim().is_empty())
                        on:click=move |_| send()
                    >
                        {tv("Save")}
                    </button>
                </div>
            </div>
        }
    };
    let buttons = move |id: String, answer_to: Option<String>, current: String| {
        let (edit_id, delete_id) = (id.clone(), id);
        view! {
            <div class="comment-actions">
                {answer_to.map(|root| view! {
                    <button
                        type="button"
                        class="link-btn"
                        disabled=move || busy.get()
                        on:click=move |_| {
                            text.set(String::new());
                            draft.set(Some(Draft::Reply(root.clone())));
                        }
                    >
                        {tv("Reply")}
                    </button>
                })}
                <button
                    type="button"
                    class="mini-btn"
                    title=tv("Edit comment")
                    disabled=move || busy.get()
                    on:click=move |_| {
                        text.set(current.clone());
                        draft.set(Some(Draft::Edit(edit_id.clone())));
                    }
                >
                    {svg_icon(IC_EDIT, 13, "currentColor")}
                </button>
                <button
                    type="button"
                    class="mini-btn danger"
                    title=tv("Delete comment")
                    disabled=move || busy.get()
                    on:click=move |_| remove(delete_id.clone())
                >
                    {svg_icon(IC_TRASH, 13, "currentColor")}
                </button>
            </div>
        }
    };
    let card = move |c: CommentInfo| {
        let id = StoredValue::new(c.id.clone());
        let page = c.page_number;
        let author = if c.author.is_empty() {
            t(kind_label(&c.kind)).to_string()
        } else {
            c.author.clone()
        };
        let is_selected = move || selected.with(|s| s.as_deref() == Some(&*id.get_value()));
        let replies = c.replies.into_iter().map(|r| {
            let rid = StoredValue::new(r.id.clone());
            let editing = move || draft.with(|d| *d == Some(Draft::Edit(rid.get_value())));
            let body = r.text.clone();
            view! {
                <div class="comment-reply">
                    <div class="comment-head">
                        <strong>{r.author.clone()}</strong>
                        <span>{shown_date(r.date.as_deref())}</span>
                    </div>
                    {move || if editing() {
                        editor().into_any()
                    } else {
                        view! { <p class="comment-text">{body.clone()}</p> }.into_any()
                    }}
                    {buttons(r.id, None, r.text)}
                </div>
            }
        });
        let replies = replies.collect_view();
        let editing = move || draft.with(|d| *d == Some(Draft::Edit(id.get_value())));
        let replying = move || draft.with(|d| *d == Some(Draft::Reply(id.get_value())));
        let body = c.text.clone();
        view! {
            <article
                class=move || if is_selected() { "comment-card selected" } else { "comment-card" }
                id=format!("comment-{}", c.id.replace(':', "-"))
            >
                <button
                    type="button"
                    class="comment-open"
                    on:click=move |_| {
                        selected.set(Some(id.get_value()));
                        on_go_to.run(page);
                    }
                >
                    <span class="comment-head">
                        <strong>{author}</strong>
                        <span>{shown_date(c.date.as_deref())}</span>
                    </span>
                    <span class="comment-kind">
                        {tp(&format!("Page {page}"))} " · " {tv(kind_label(&c.kind))}
                    </span>
                </button>
                {move || if editing() {
                    editor().into_any()
                } else {
                    view! { <p class="comment-text">{body.clone()}</p> }.into_any()
                }}
                {buttons(id.get_value(), Some(id.get_value()), c.text)}
                {replies}
                <Show when=replying>{editor()}</Show>
            </article>
        }
    };

    // Bring the comment chosen on the page into view
    Effect::new(move |_| {
        let Some(id) = selected.get() else {
            return;
        };
        comments.track();
        request_animation_frame(move || {
            let card = document().get_element_by_id(&format!("comment-{}", id.replace(':', "-")));
            if let Some(card) = card {
                let options = web_sys::ScrollIntoViewOptions::new();
                options.set_block(web_sys::ScrollLogicalPosition::Nearest);
                card.scroll_into_view_with_scroll_into_view_options(&options);
            }
        });
    });

    view! {
        <div class="comments-panel">
            <label class="comment-author">
                <span>{tv("Your name in the comments")}</span>
                <input
                    class="input"
                    maxlength="80"
                    placeholder=tv("Quinti User")
                    prop:value=move || name.get()
                    on:input=move |ev| {
                        let value = event_target_value(&ev);
                        tauri_api::storage_set(AUTHOR_KEY, value.trim());
                        name.set(value);
                    }
                />
            </label>
            {move || match comments.get() {
                None => view! { <p class="panel-hint">{tv("Loading comments…")}</p> }.into_any(),
                Some(list) if list.is_empty() => view! {
                    <p class="panel-hint">
                        {tv("This PDF has no comments. Add one with the Comment tool (S).")}
                    </p>
                }.into_any(),
                Some(list) => list.into_iter().map(card).collect_view().into_any(),
            }}
        </div>
    }
}
