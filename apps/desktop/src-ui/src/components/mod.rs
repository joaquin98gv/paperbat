pub mod about_modal;
pub mod all_tools_view;
pub mod archive_panel;
pub mod comments_panel;
pub mod document_studio;
pub mod edit_ctx;
pub mod forms_panel;
pub mod home_view;
pub mod organize_grid_view;
pub mod page_loader;
pub mod pdf_spaces_view;
pub mod print_modal;
pub mod signature_modal;
pub mod signatures_panel;

use leptos::{html::ElementType, prelude::*};
use web_sys::HtmlElement;

/// For a field that takes the cursor each time it appears. `autofocus` only works once in the
/// life of the window.
pub fn takes_focus<E>() -> NodeRef<E>
where
    E: ElementType + 'static,
    E::Output: AsRef<HtmlElement> + wasm_bindgen::JsCast + Clone + 'static,
{
    let field = NodeRef::<E>::new();
    Effect::new(move |_| {
        if let Some(field) = field.get() {
            let _ = AsRef::<HtmlElement>::as_ref(&field).focus();
        }
    });
    field
}
