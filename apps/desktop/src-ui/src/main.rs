#![forbid(unsafe_code)]

mod app;
mod components;
mod es;
mod i18n;
mod icons;
mod tauri_api;
mod types;

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
}
