//! Printing: printer, paper and size on one side, and the sheets as they will come out on the
//! other. Where each page goes is decided by `quinti-printing`, for the preview and the printer.

use crate::i18n::{t, tp, tv};
use crate::icons::*;
use crate::tauri_api::{
    self, Paper, PrintJob, PrintLayout, PrintSheet, Printer, PrinterSetup, storage_get, storage_set,
};
use leptos::prelude::*;
use std::collections::HashMap;

const LAST_PRINTER: &str = "quinti.print.printer";
/// Detail of the pages in the preview
const PREVIEW_SCALE: f32 = 1.3;

#[derive(Clone, Copy, PartialEq)]
enum Which {
    All,
    Current,
    Range,
}

/// Pages of a text such as "1-5, 8", starting at 0. `None` if it is not understood.
fn parse_range(text: &str, count: usize) -> Option<Vec<usize>> {
    let mut pages = Vec::new();
    for part in text.split([',', ';']).map(str::trim) {
        if part.is_empty() {
            continue;
        }
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let number = |s: &str| s.trim().parse::<usize>().ok();
        let from = number(from)?;
        // "5-" goes to the end
        let to = if to.trim().is_empty() {
            count
        } else {
            number(to)?
        };
        if from == 0 || from > to || to > count {
            return None;
        }
        pages.extend(from - 1..to);
    }
    (!pages.is_empty()).then_some(pages)
}

fn paper_name(papers: &[Paper], (w, h): (f32, f32)) -> String {
    let (short, long) = (w.min(h), w.max(h));
    let near = |a: f32, b: f32| (a - b).abs() < 2.5;
    let same = |p: &&Paper| near(p.width.min(p.height), short) && near(p.width.max(p.height), long);
    let known = papers.iter().find(same).map(|p| p.name.clone());
    known.unwrap_or_else(|| format!("{:.0} × {:.0} mm", w, h))
}

#[component]
pub fn PrintModal(
    /// The document as it is seen, with the changes not saved yet
    path: String,
    title: String,
    /// Page on screen, starting at 0
    current: usize,
    on_close: Callback<()>,
    on_done: Callback<String>,
) -> impl IntoView {
    let path = StoredValue::new(path);
    let printers = RwSignal::new(Vec::<Printer>::new());
    let printer = RwSignal::new(String::new());
    let setup = RwSignal::new(None::<PrinterSetup>);
    let sizes = RwSignal::new(Vec::<(f32, f32)>::new());
    let error = RwSignal::new(String::new());
    let printing = RwSignal::new(false);

    let color = RwSignal::new(true);
    let sides = RwSignal::new("one".to_string());
    let copies = RwSignal::new(1_u32);
    let which = RwSignal::new(Which::All);
    let range = RwSignal::new(String::new());
    let parity = RwSignal::new("all".to_string());
    let sizing = RwSignal::new("shrink".to_string());
    let orientation = RwSignal::new("auto".to_string());
    let per_sheet = RwSignal::new(1_usize);

    let sheets = RwSignal::new(Vec::<PrintSheet>::new());
    let shown = RwSignal::new(0_usize);
    let pictures = RwSignal::new(HashMap::<usize, String>::new());
    // Answers that arrive after another question was asked are ignored
    let setup_turn = StoredValue::new(0_u32);
    let plan_turn = StoredValue::new(0_u32);

    let ask_setup = move |paper: Option<i16>, settings: Vec<u8>, keep: bool| {
        let name = printer.get_untracked();
        if name.is_empty() {
            return;
        }
        setup_turn.update_value(|n| *n += 1);
        let turn = setup_turn.get_value();
        if !keep {
            setup.set(None);
        }
        error.set(String::new());
        wasm_bindgen_futures::spawn_local(async move {
            let answer = tauri_api::printer_setup(&name, paper, &settings).await;
            if setup_turn.try_get_value() != Some(turn) {
                return;
            }
            match answer {
                Ok(s) => {
                    if !keep {
                        color.set(s.has_color && s.color);
                        sides.set(s.sides.clone());
                        copies.set(s.copies);
                    }
                    setup.set(Some(s));
                }
                Err(e) => error.set(e),
            }
        });
    };

    wasm_bindgen_futures::spawn_local(async move {
        match tauri_api::print_sizes(&path.get_value()).await {
            Ok(all) => {
                sizes.try_set(all);
            }
            Err(e) => {
                error.try_set(e);
            }
        }
    });
    wasm_bindgen_futures::spawn_local(async move {
        match tauri_api::printers().await {
            Ok(list) => {
                let last = storage_get(LAST_PRINTER);
                let first = list
                    .iter()
                    .find(|p| Some(&p.name) == last.as_ref())
                    .or(list.iter().find(|p| p.is_default))
                    .or(list.first())
                    .map(|p| p.name.clone());
                if printers.try_set(list).is_some() {
                    return;
                }
                match first {
                    Some(name) => {
                        printer.set(name);
                        ask_setup(None, Vec::new(), false);
                    }
                    None => error.set("There are no printers installed in Windows".to_string()),
                }
            }
            Err(e) => {
                error.try_set(e);
            }
        }
    });

    let paper = Memo::new(move |_| {
        setup.with(|s| {
            let s = s.as_ref()?;
            s.papers.iter().find(|p| p.id == s.paper).cloned()
        })
    });
    // `None` when the range is not understood
    let pages = Memo::new(move |_| {
        let count = sizes.with(Vec::len);
        let chosen = match which.get() {
            Which::All => Some((0..count).collect()),
            Which::Current => Some(vec![current]),
            Which::Range => parse_range(&range.get(), count),
        };
        let parity = parity.get();
        chosen.map(|mut list: Vec<usize>| {
            match parity.as_str() {
                "odd" => list.retain(|p| p % 2 == 0),
                "even" => list.retain(|p| p % 2 == 1),
                _ => {}
            }
            list
        })
    });

    Effect::new(move |_| {
        let all = sizes.get();
        let (Some(paper), Some(pages)) = (paper.get(), pages.get()) else {
            sheets.set(Vec::new());
            return;
        };
        let layout = PrintLayout {
            width: paper.width,
            height: paper.height,
            pages,
            per_sheet: per_sheet.get(),
            sizing: sizing.get(),
            orientation: orientation.get(),
        };
        plan_turn.update_value(|n| *n += 1);
        let turn = plan_turn.get_value();
        wasm_bindgen_futures::spawn_local(async move {
            let answer = tauri_api::print_plan(&all, &layout).await;
            if plan_turn.try_get_value() != Some(turn) {
                return;
            }
            match answer {
                Ok(list) => {
                    shown.update(|n| *n = (*n).min(list.len().saturating_sub(1)));
                    sheets.set(list);
                }
                Err(e) => error.set(e),
            }
        });
    });

    // Draw the pages of the sheet on screen
    Effect::new(move |_| {
        let wanted: Vec<usize> = sheets.with(|list| {
            let sheet = list.get(shown.get());
            sheet.map_or(Vec::new(), |s| s.places.iter().map(|p| p.page).collect())
        });
        for page in wanted {
            if pictures.with_untracked(|p| p.contains_key(&page)) {
                continue;
            }
            // Empty while it is being drawn
            pictures.update_untracked(|p| {
                p.insert(page, String::new());
            });
            wasm_bindgen_futures::spawn_local(async move {
                let file = path.try_get_value().unwrap_or_default();
                let drawn = tauri_api::render_page(&file, page as u32 + 1, PREVIEW_SCALE).await;
                pictures.try_update(|p| match drawn {
                    Ok(image) => {
                        p.insert(page, image.data_url);
                    }
                    Err(_) => {
                        p.remove(&page);
                    }
                });
            });
        }
    });

    let is_last_sheet = move || shown.get() + 1 >= sheets.with(Vec::len);
    let sheets_of_paper = move || {
        let sides_used = if sides.with(|s| s == "one") { 1 } else { 2 };
        sheets.with(Vec::len).div_ceil(sides_used) * copies.get() as usize
    };
    // What happens to the size, in words
    let size_note = move || {
        let (paper, setup) = (paper.get()?, setup.get()?);
        let place = sheets.with(|l| l.get(shown.get())?.places.first().cloned())?;
        let own = sizes.with(|s| s.get(place.page).copied())?;
        let percent = format!("{:.0}", place.scale * 100.0);
        let page = paper_name(&setup.papers, own);
        Some(if page == paper.name && percent == "100" {
            tp(&format!("Real size: the page and the paper are {page}."))
        } else {
            tp(&format!(
                "The page is {page} and the paper is {}: it comes out at {percent}%.",
                paper.name
            ))
        })
    };

    let show_printer_window = move |_| {
        let Some(own) = setup.get_untracked() else {
            return;
        };
        let name = printer.get_untracked();
        wasm_bindgen_futures::spawn_local(async move {
            match tauri_api::printer_dialog(&name, &own.settings).await {
                Ok(Some(settings)) => ask_setup(None, settings, false),
                Ok(None) => {}
                Err(e) => {
                    error.try_set(e);
                }
            }
        });
    };

    let title = StoredValue::new(title);
    let ready =
        move || !printing.get() && setup.with(Option::is_some) && !sheets.with(Vec::is_empty);
    let send = move |_| {
        let Some(own) = setup.get_untracked() else {
            return;
        };
        let name = printer.get_untracked();
        let list = sheets.get_untracked();
        let papers = sheets_of_paper();
        let job = PrintJob {
            printer: name.clone(),
            paper: own.paper,
            color: color.get_untracked(),
            sides: sides.get_untracked(),
            copies: copies.get_untracked(),
            settings: own.settings,
            title: title.get_value(),
        };
        printing.set(true);
        error.set(String::new());
        wasm_bindgen_futures::spawn_local(async move {
            let done = tauri_api::print(&path.get_value(), &list, &job).await;
            match done {
                Ok(()) => {
                    storage_set(LAST_PRINTER, &name);
                    on_done.run(format!("Sent to {name}: {papers} sheet(s) of paper"));
                }
                Err(e) => {
                    printing.try_set(false);
                    error.try_set(e);
                }
            }
        });
    };

    let radio = move |value: Which, label: &'static str| {
        view! {
            <label class="check-field">
                <input
                    type="radio"
                    name="print-pages"
                    prop:checked=move || which.get() == value
                    on:change=move |_| which.set(value)
                />
                <span>{tv(label)}</span>
            </label>
        }
    };

    view! {
        <div class="modal-backdrop">
            <div class="modal print-modal" role="dialog" aria-modal="true" aria-label=tv("Print")>
                <div class="print-options">
                    <h3>{tv("Print")}</h3>
                    <div class="print-fields">
                        <label class="print-field">
                            <span>{tv("Printer")}</span>
                            <select
                                class="select"
                                node_ref=crate::components::takes_focus()
                                on:change=move |ev| {
                                    printer.set(event_target_value(&ev));
                                    ask_setup(None, Vec::new(), false);
                                }
                            >
                                {move || printers.get().into_iter().map(|p| {
                                    let name = p.name.clone();
                                    view! {
                                        <option value=p.name.clone() selected=move || printer.get() == name>{p.name.clone()}</option>
                                    }
                                }).collect_view()}
                            </select>
                        </label>
                        <Show when=move || setup.with(Option::is_none) && error.with(String::is_empty)>
                            <p class="panel-hint">{tv("Asking the printer…")}</p>
                        </Show>

                        <div class="print-row">
                            <label class="print-field">
                                <span>{tv("Copies")}</span>
                                <input
                                    class="input"
                                    type="number"
                                    min="1"
                                    max="999"
                                    prop:value=move || copies.get()
                                    on:change=move |ev| {
                                        let n = event_target_value(&ev).parse().unwrap_or(1);
                                        copies.set(n);
                                        copies.set(n.clamp(1, 999));
                                    }
                                />
                            </label>
                            <label class="print-field">
                                <span>{tv("Paper")}</span>
                                <select
                                    class="select"
                                    disabled=move || setup.with(Option::is_none)
                                    on:change=move |ev| {
                                        let settings = setup.with_untracked(|s| s.as_ref().map(|s| s.settings.clone()));
                                        ask_setup(event_target_value(&ev).parse().ok(), settings.unwrap_or_default(), true);
                                    }
                                >
                                    {move || setup.get().map(|s| s.papers.into_iter().map(|p| view! {
                                        <option value=p.id.to_string() selected=p.id == s.paper>{p.name}</option>
                                    }).collect_view())}
                                </select>
                            </label>
                        </div>

                        <fieldset class="print-field">
                            <legend>{tv("Pages")}</legend>
                            {radio(Which::All, "All")}
                            {radio(Which::Current, "The one on screen")}
                            <div class="print-range">
                                {radio(Which::Range, "Some")}
                                <input
                                    class="input"
                                    type="text"
                                    placeholder=tv("For example: 1-5, 8")
                                    aria-label=tv("Pages to print")
                                    prop:value=move || range.get()
                                    on:focus=move |_| which.set(Which::Range)
                                    on:input=move |ev| range.set(event_target_value(&ev))
                                />
                            </div>
                            <Show when=move || pages.with(Option::is_none) && !range.with(String::is_empty)>
                                <p class="print-error">
                                    {move || tp(&format!("Write pages from 1 to {}, such as 1-5, 8", sizes.with(Vec::len)))}
                                </p>
                            </Show>
                            <select class="select" aria-label=tv("Odd or even") on:change=move |ev| parity.set(event_target_value(&ev))>
                                <option value="all">{tv("Odd and even")}</option>
                                <option value="odd">{tv("Only odd pages")}</option>
                                <option value="even">{tv("Only even pages")}</option>
                            </select>
                        </fieldset>

                        <label class="print-field">
                            <span>{tv("Size")}</span>
                            <select class="select" on:change=move |ev| sizing.set(event_target_value(&ev))>
                                <option value="shrink">{tv("Real, smaller only if it does not fit")}</option>
                                <option value="actual">{tv("Real (100%), even if it is cut")}</option>
                                <option value="fill">{tv("Fill the paper")}</option>
                            </select>
                        </label>
                        <div class="print-row">
                            <label class="print-field">
                                <span>{tv("Direction")}</span>
                                <select class="select" on:change=move |ev| orientation.set(event_target_value(&ev))>
                                    <option value="auto">{tv("Automatic")}</option>
                                    <option value="portrait">{tv("Upright")}</option>
                                    <option value="landscape">{tv("Sideways")}</option>
                                </select>
                            </label>
                            <label class="print-field">
                                <span>{tv("Pages per side")}</span>
                                <select class="select" on:change=move |ev| per_sheet.set(event_target_value(&ev).parse().unwrap_or(1))>
                                    <option value="1">"1"</option>
                                    <option value="2">"2"</option>
                                    <option value="4">"4"</option>
                                </select>
                            </label>
                        </div>
                        <div class="print-row">
                            <label class="print-field">
                                <span>{tv("Color")}</span>
                                <select
                                    class="select"
                                    disabled=move || !setup.with(|s| s.as_ref().is_some_and(|s| s.has_color))
                                    prop:value=move || if color.get() { "yes" } else { "no" }
                                    on:change=move |ev| color.set(event_target_value(&ev) == "yes")
                                >
                                    <option value="yes">{tv("Color")}</option>
                                    <option value="no">{tv("Black and white")}</option>
                                </select>
                            </label>
                            <label class="print-field">
                                <span>{tv("Sides")}</span>
                                <select
                                    class="select"
                                    disabled=move || !setup.with(|s| s.as_ref().is_some_and(|s| s.has_two_sides))
                                    prop:value=move || sides.get()
                                    on:change=move |ev| sides.set(event_target_value(&ev))
                                >
                                    <option value="one">{tv("One side")}</option>
                                    <option value="long_edge">{tv("Both, long edge")}</option>
                                    <option value="short_edge">{tv("Both, short edge")}</option>
                                </select>
                            </label>
                        </div>
                        <button
                            type="button"
                            class="link-btn print-more"
                            disabled=move || setup.with(Option::is_none)
                            on:click=show_printer_window
                        >
                            {tv("More options of the printer…")}
                        </button>
                    </div>
                    <Show when=move || !error.with(String::is_empty)>
                        <p class="print-error" role="alert">{move || tp(&error.get())}</p>
                    </Show>
                    <div class="modal-actions">
                        <button type="button" class="btn" on:click=move |_| on_close.run(())>{tv("Cancel")}</button>
                        <button type="button" class="btn btn-primary" disabled=move || !ready() on:click=send>
                            {move || if printing.get() { t("Sending…") } else { t("Print") }}
                        </button>
                    </div>
                </div>
                <div class="print-preview">
                    <div class="print-stage">
                        {move || {
                            let sheet = sheets.with(|l| l.get(shown.get()).cloned());
                            let Some(sheet) = sheet else {
                                return view! { <p class="panel-hint">{tv("The sheets will be shown here")}</p> }.into_any();
                            };
                            let (w, h) = (sheet.width, sheet.height);
                            let percent = |v: f32, of: f32| v / of * 100.0;
                            let lying = w > h;
                            let [l, top, r, b] = setup.with(|s| s.as_ref().map_or([0.0; 4], |s| s.margins));
                            // The margins of the printer turn with the paper
                            let [l, top, r, b] = if lying { [top, r, b, l] } else { [l, top, r, b] };
                            let limits = format!(
                                "left:{}%;top:{}%;right:{}%;bottom:{}%",
                                percent(l, w), percent(top, h), percent(r, w), percent(b, h),
                            );
                            let gray = move || !color.get();
                            view! {
                                <div
                                    class="print-sheet"
                                    class:gray=gray
                                    style=format!("aspect-ratio:{w}/{h};--ratio:{}", w / h)
                                >
                                    {sheet.places.into_iter().map(|p| {
                                        let page = p.page;
                                        let style = format!(
                                            "left:{}%;top:{}%;width:{}%;height:{}%",
                                            percent(p.x, w), percent(p.y, h), percent(p.width, w), percent(p.height, h),
                                        );
                                        view! {
                                            <div class="print-page" style=style>
                                                {move || pictures.with(|all| all.get(&page).filter(|url| !url.is_empty()).cloned()).map(|url| view! {
                                                    <img src=url alt=tp(&format!("Page {}", page + 1)) />
                                                })}
                                            </div>
                                        }
                                    }).collect_view()}
                                    <div class="print-limits" style=limits title=tv("The printer cannot print outside this line") />
                                </div>
                            }.into_any()
                        }}
                    </div>
                    <p class="panel-hint print-note">{move || size_note().unwrap_or_default()}</p>
                    <div class="print-nav">
                        <button
                            type="button"
                            class="rail-btn"
                            aria-label=tv("Previous sheet")
                            disabled=move || shown.get() == 0
                            on:click=move |_| shown.update(|n| *n = n.saturating_sub(1))
                        >
                            <span class="turned">{svg_icon(IC_CHEVRON_UP, 15, "currentColor")}</span>
                        </button>
                        <span>
                            {move || {
                                let count = sheets.with(Vec::len);
                                let now = if count == 0 { 0 } else { shown.get() + 1 };
                                tp(&format!("Side {now} of {count} · {} sheet(s) of paper", sheets_of_paper()))
                            }}
                        </span>
                        <button
                            type="button"
                            class="rail-btn"
                            aria-label=tv("Next sheet")
                            disabled=move || is_last_sheet()
                            on:click=move |_| shown.update(|n| *n += 1)
                        >
                            <span class="turned">{svg_icon(IC_CHEVRON_DOWN, 15, "currentColor")}</span>
                        </button>
                    </div>
                </div>
            </div>
        </div>
    }
}
