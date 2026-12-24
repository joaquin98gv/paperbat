use crate::i18n::{t, tp, tv};
use crate::tauri_api;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const PREFERENCE: &str = "quinti.updates.at_start";
/// The only address the app can connect to: see `connect-src` in `tauri.conf.json`.
const LATEST: &str = "https://api.github.com/repos/joaquin98gv/quinti/releases/latest";
const DOWNLOADS: &str = "https://github.com/joaquin98gv/quinti/releases/latest";

#[derive(Clone, PartialEq)]
pub enum NewVersion {
    Unknown,
    Checking,
    Latest,
    /// Version that can be downloaded
    Newer(String),
    Failed(&'static str),
}

pub fn checks_at_start() -> bool {
    let storage = web_sys::window().and_then(|w| w.local_storage().ok().flatten());
    storage.and_then(|s| s.get_item(PREFERENCE).ok().flatten()) == Some("yes".to_string())
}

fn set_checks_at_start(on: bool) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(PREFERENCE, if on { "yes" } else { "no" });
    }
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let clean = version.trim().trim_start_matches('v');
    let mut parts = clean.split(['-', '+']).next()?.split('.');
    let mut next = || parts.next()?.parse().ok();
    Some([next()?, next()?, next()?])
}

/// Ask GitHub which is the latest version. Nothing about the user or the documents is sent.
pub async fn check_for_updates() -> NewVersion {
    let ask = async {
        let window = web_sys::window()?;
        let answer = JsFuture::from(window.fetch_with_str(LATEST)).await.ok()?;
        let answer: web_sys::Response = answer.dyn_into().ok()?;
        if answer.status() == 404 {
            // Nothing has been published yet
            return Some(NewVersion::Latest);
        }
        if !answer.ok() {
            return None;
        }
        let body = JsFuture::from(answer.json().ok()?).await.ok()?;
        let tag = js_sys::Reflect::get(&body, &"tag_name".into()).ok()?;
        let latest = numbers(&tag.as_string()?)?;
        Some(if latest > numbers(VERSION)? {
            NewVersion::Newer(latest.map(|n| n.to_string()).join("."))
        } else {
            NewVersion::Latest
        })
    };
    ask.await.unwrap_or(NewVersion::Failed(
        "Could not ask GitHub. Check your internet connection.",
    ))
}

#[component]
pub fn AboutModal(update: RwSignal<NewVersion>, on_close: Callback<()>) -> impl IntoView {
    let at_start = RwSignal::new(checks_at_start());
    let check = move |_| {
        update.set(NewVersion::Checking);
        wasm_bindgen_futures::spawn_local(async move { update.set(check_for_updates().await) });
    };
    let open = |uri: &'static str| {
        move |_| {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = tauri_api::open_link(uri).await;
            })
        }
    };
    view! {
        <div class="modal-backdrop" on:click=move |_| on_close.run(())>
            <div class="modal about-modal" role="dialog" aria-modal="true" aria-label=tv("About Quinti") on:click=move |e| e.stop_propagation()>
                <h3>{format!("Quinti {VERSION}")}</h3>
                <p class="panel-hint">
                    {tv("Your documents never leave this computer. Looking for a new version only asks GitHub for its number, and only if you want it.")}
                </p>
                <p class="about-state" aria-live="polite">
                    {move || match update.get() {
                        NewVersion::Unknown => String::new(),
                        NewVersion::Checking => t("Checking…").to_string(),
                        NewVersion::Latest => t("You have the latest version.").to_string(),
                        NewVersion::Newer(version) => tp(&format!("Version {version} is available.")),
                        NewVersion::Failed(err) => t(err).to_string(),
                    }}
                </p>
                <Show when=move || matches!(update.get(), NewVersion::Newer(_))>
                    <p class="panel-hint">
                        {tv("Download the installer and open it: it closes Quinti, updates it and opens it again.")}
                    </p>
                </Show>
                <label class="check-field">
                    <input
                        type="checkbox"
                        prop:checked=move || at_start.get()
                        on:change=move |ev| {
                            at_start.set(event_target_checked(&ev));
                            set_checks_at_start(at_start.get_untracked());
                        }
                    />
                    <span>{tv("Look for a new version when Quinti starts")}</span>
                </label>
                <div class="about-actions">
                    <button type="button" class="btn" on:click=move |_| on_close.run(())>{tv("Close")}</button>
                    <Show
                        when=move || matches!(update.get(), NewVersion::Newer(_))
                        fallback=move || view! {
                            <button type="button" class="btn btn-primary" disabled=move || update.get() == NewVersion::Checking on:click=check>
                                {tv("Look for a new version")}
                            </button>
                        }
                    >
                        <button type="button" class="btn btn-primary" on:click=open(DOWNLOADS)>{tv("Go to the download")}</button>
                    </Show>
                </div>
            </div>
        </div>
    }
}
