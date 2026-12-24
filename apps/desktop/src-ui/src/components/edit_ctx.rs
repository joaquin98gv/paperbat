use crate::tauri_api;
use crate::types::{OpenTab, StatusKind};
use leptos::prelude::*;

/// What a panel needs to change the open document.
#[derive(Clone, Copy)]
pub struct EditCtx {
    pub tab: Signal<OpenTab>,
    pub busy: ReadSignal<bool>,
    pub set_busy: WriteSignal<bool>,
    pub on_apply_edit: Callback<(String, String)>,
    pub on_status: Callback<(StatusKind, String)>,
}

impl EditCtx {
    pub fn path(&self) -> String {
        self.tab.with_untracked(|t| t.meta.file_path.clone())
    }

    pub fn fail(&self, err: impl Into<String>) {
        self.on_status.run((StatusKind::Err, err.into()));
    }

    /// Write a new version of the document with `work(input, output)`, which returns the message
    /// to show, and make it the current one.
    pub fn run<F, Fut>(self, name: &'static str, work: F)
    where
        F: FnOnce(String, String) -> Fut + 'static,
        Fut: Future<Output = Result<String, String>> + 'static,
    {
        let path = self.path();
        self.set_busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            let done = match tauri_api::create_temp_output(name).await {
                Ok(out) => work(path, out.clone()).await.map(|text| (out, text)),
                Err(err) => Err(err),
            };
            match done {
                Ok(edit) => self.on_apply_edit.run(edit),
                Err(err) => self.fail(err),
            }
            // The document may have been closed meanwhile
            self.set_busy.try_set(false);
        });
    }
}
