use crate::components::edit_ctx::EditCtx;
use crate::i18n::{t, tp, tv};
use crate::icons::*;
use crate::tauri_api::{
    self, CertificateSource, NormalizedRect, SignatureInfo, SignatureOptions, SigningCertificate,
};
use leptos::prelude::*;

/// Value of the certificate list that asks for a file.
const FROM_FILE: &str = "file";

fn shown_date(date: Option<&str>) -> String {
    let Some(date) = date else {
        return String::new();
    };
    let date = js_sys::Date::new(&date.into());
    if date.get_time().is_nan() {
        return String::new();
    }
    String::from(date.to_locale_string(t("en-US"), &wasm_bindgen::JsValue::UNDEFINED))
}

/// What to tell about a signature: whether the document is as signed, and how sure the
/// identity of the signer is.
fn verdict(s: &SignatureInfo) -> (&'static str, &'static str, &'static str) {
    match (s.status.as_str(), s.trust.as_str()) {
        ("valid", "trusted") => (
            "good",
            "Valid signature",
            "What was signed has not changed, and Windows trusts who issued the certificate.",
        ),
        ("valid", "self_signed") => (
            "warn",
            "Unchanged, identity not proven",
            "What was signed has not changed, but the certificate was made by its own owner: nobody else confirms who it is.",
        ),
        ("valid", "expired") => (
            "warn",
            "Unchanged, expired certificate",
            "What was signed has not changed, but the certificate was not valid on the date of the signature.",
        ),
        ("valid", "revoked") => (
            "bad",
            "Revoked certificate",
            "The issuer withdrew this certificate. Do not rely on this signature.",
        ),
        ("valid", _) => (
            "warn",
            "Unchanged, unknown issuer",
            "What was signed has not changed, but Windows does not know who issued the certificate.",
        ),
        ("unsupported", _) => (
            "warn",
            "Could not be checked",
            "This signature uses a format that Quinti does not know.",
        ),
        _ => (
            "bad",
            "Signature not valid",
            "The document was changed after it was signed, or the signature is damaged.",
        ),
    }
}

#[component]
pub fn SignaturesPanel(
    signatures: ReadSignal<Option<Vec<SignatureInfo>>>,
    ctx: EditCtx,
    /// Whether the box of the visible signature is being placed
    placing: Signal<bool>,
    rect: ReadSignal<NormalizedRect>,
    page: Signal<u32>,
    /// Signature drawn with the signature tool, if any
    drawn: ReadSignal<Option<String>>,
    pages_changed: ReadSignal<bool>,
    on_place: Callback<bool>,
    on_draw: Callback<()>,
    on_go_to: Callback<u32>,
) -> impl IntoView {
    let certificates = RwSignal::new(None::<Vec<SigningCertificate>>);
    let chosen = RwSignal::new(String::new());
    let file = RwSignal::new(None::<String>);
    let password = RwSignal::new(String::new());
    let reason = RwSignal::new(String::new());
    let location = RwSignal::new(String::new());
    let busy = ctx.busy;

    let load = move || {
        wasm_bindgen_futures::spawn_local(async move {
            let found = tauri_api::list_signing_certificates().await;
            if let Err(err) = &found {
                ctx.fail(err.clone());
            }
            let found = found.unwrap_or_default();
            let first = found.iter().find(|c| !c.expired).map(|c| c.id.clone());
            chosen.try_set(first.unwrap_or_else(|| FROM_FILE.to_string()));
            certificates.try_set(Some(found));
        });
    };
    let start = move |_| {
        on_place.run(true);
        if certificates.with_untracked(Option::is_none) {
            load();
        }
    };
    let pick_file = move |_| {
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(path) = tauri_api::pick_certificate().await {
                file.try_set(Some(path));
            }
        });
    };
    let ready = move || {
        !busy.get()
            && if chosen.with(|c| c == FROM_FILE) {
                file.with(Option::is_some)
            } else {
                chosen.with(|c| !c.is_empty())
            }
    };
    let visible = RwSignal::new(true);
    let sign = move || {
        if !ready() {
            return;
        }
        if pages_changed.get_untracked() {
            ctx.fail("Apply the page changes before signing");
            return;
        }
        let source = match (chosen.get_untracked(), file.get_untracked()) {
            (id, Some(path)) if id == FROM_FILE => CertificateSource::File {
                path,
                password: password.get_untracked(),
            },
            (id, _) => CertificateSource::Installed { id },
        };
        let (why, place) = (reason.get_untracked(), location.get_untracked());
        let now = js_sys::Date::new_0();
        let now = String::from(now.to_locale_string(t("en-US"), &wasm_bindgen::JsValue::UNDEFINED));
        let mut lines = vec![
            t("Digitally signed by").to_string(),
            "{name}".to_string(),
            tp(&format!("Date: {now}")),
        ];
        if !why.trim().is_empty() {
            lines.push(tp(&format!("Reason: {}", why.trim())));
        }
        let options = SignatureOptions {
            reason: why,
            location: place,
            page: Some(page.get_untracked()),
            rect: visible.get_untracked().then(|| rect.get_untracked()),
            lines,
        };
        let drawn = drawn.get_untracked().filter(|_| visible.get_untracked());
        // Not kept in memory longer than needed
        password.set(String::new());
        ctx.run("sign", move |path, out| async move {
            let name =
                tauri_api::sign_pdf(&path, &source, &options, drawn.as_deref(), &out).await?;
            on_place.run(false);
            Ok(format!("Signed by {name}. Save the document to keep it."))
        });
    };

    let card = move |s: SignatureInfo| {
        let (class, title, detail) = verdict(&s);
        let page = s.page_number;
        let valid = s.status == "valid";
        let row = |label: &'static str, value: String| {
            (!value.is_empty()).then(|| {
                view! {
                    <div class="signature-row">
                        <span>{tv(label)}</span>
                        <span>{value}</span>
                    </div>
                }
            })
        };
        let signer = if s.signer.is_empty() {
            t("Unknown signer").to_string()
        } else {
            s.signer
        };
        view! {
            <article class=format!("signature-card {class}")>
                <strong class="signature-name">{signer}</strong>
                <span class="signature-verdict">{tv(title)}</span>
                <p class="comment-text">{tv(detail)}</p>
                {(valid && !s.covers_document).then(|| view! {
                    <p class="comment-text">
                        {tv("Something was added to the file after this signature, such as another signature.")}
                    </p>
                })}
                {row("Date", shown_date(s.date.as_deref()))}
                {row("Issuer", s.issuer)}
                {row("Reason", s.reason)}
                {row("Location", s.location)}
                {page.map(|page| view! {
                    <button type="button" class="link-btn" on:click=move |_| on_go_to.run(page)>
                        {tp(&format!("Go to page {page}"))}
                    </button>
                })}
            </article>
        }
    };

    let form = move || {
        view! {
            <form
                class="signature-form"
                on:submit=move |ev| {
                    ev.prevent_default();
                    sign();
                }
            >
                <label class="field">
                    <span>{tv("Certificate")}</span>
                    <select
                        class="select"
                        prop:value=move || chosen.get()
                        on:change=move |ev| chosen.set(event_target_value(&ev))
                    >
                        {move || certificates.get().unwrap_or_default().into_iter().map(|c| {
                            let id = c.id.clone();
                            let own = c.id.clone();
                            let until = if c.expired {
                                tp(&format!("expired on {}", c.valid_until))
                            } else {
                                tp(&format!("until {}", c.valid_until))
                            };
                            view! {
                                <option value=id disabled=c.expired selected=move || chosen.with(|v| *v == own)>
                                    {format!("{} ({until})", c.name)}
                                </option>
                            }
                        }).collect_view()}
                        <option value=FROM_FILE selected=move || chosen.with(|v| v == FROM_FILE)>
                            {tv("From a file (.pfx, .p12)…")}
                        </option>
                    </select>
                </label>
                <Show when=move || chosen.with(|c| c == FROM_FILE)>
                    <button type="button" class="btn" on:click=pick_file>
                        {svg_icon(IC_FOLDER, 13, "currentColor")}
                        <span class="file-name">
                            {move || file.get().map_or_else(
                                || t("Choose certificate file…").to_string(),
                                |path| path.rsplit(['\\', '/']).next().unwrap_or_default().to_string(),
                            )}
                        </span>
                    </button>
                    <label class="field">
                        <span>{tv("Certificate password")}</span>
                        <input
                            class="input"
                            type="password"
                            autocomplete="off"
                            prop:value=move || password.get()
                            on:input=move |ev| password.set(event_target_value(&ev))
                        />
                    </label>
                </Show>
                <label class="field">
                    <span>{tv("Reason (optional)")}</span>
                    <input
                        class="input"
                        maxlength="120"
                        prop:value=move || reason.get()
                        on:input=move |ev| reason.set(event_target_value(&ev))
                    />
                </label>
                <label class="field">
                    <span>{tv("Location (optional)")}</span>
                    <input
                        class="input"
                        maxlength="120"
                        prop:value=move || location.get()
                        on:input=move |ev| location.set(event_target_value(&ev))
                    />
                </label>
                <label class="check-field">
                    <input
                        type="checkbox"
                        prop:checked=move || visible.get()
                        on:change=move |ev| visible.set(event_target_checked(&ev))
                    />
                    <span>{tv("Show the signature on the page")}</span>
                </label>
                <Show when=move || visible.get()>
                    <p class="panel-hint">
                        {tv("Drag the box on the page to the place of the signature.")}
                    </p>
                    <button type="button" class="link-btn" on:click=move |_| on_draw.run(())>
                        {move || if drawn.with(Option::is_some) {
                            t("Change drawn signature")
                        } else {
                            t("Add drawn signature")
                        }}
                    </button>
                </Show>
                <p class="panel-hint">
                    {tv("Sign last: any later change breaks the signature.")}
                </p>
                <div class="comment-actions">
                    <button type="button" class="btn" on:click=move |_| on_place.run(false)>
                        {tv("Cancel")}
                    </button>
                    <button type="submit" class="btn btn-primary" disabled=move || !ready()>
                        {tv("Sign document")}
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
                    <button type="button" class="btn btn-primary" disabled=move || busy.get() on:click=start>
                        {svg_icon(IC_BADGE, 13, "currentColor")}
                        {tv(" Sign with certificate")}
                    </button>
                }
            >
                {form()}
            </Show>
            {move || match signatures.get() {
                None => view! { <p class="panel-hint">{tv("Checking signatures…")}</p> }.into_any(),
                Some(list) if list.is_empty() => view! {
                    <p class="panel-hint">{tv("This PDF has no digital signatures.")}</p>
                }.into_any(),
                Some(list) => list.into_iter().map(card).collect_view().into_any(),
            }}
        </div>
    }
}
