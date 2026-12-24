//! Loads the pages around the visible ones for the continuous viewer.
//!
//! Only a couple of requests run at a time and the next one is chosen when a slot frees up, so
//! flinging through a long document never queues work for pages that are already out of sight.

use crate::tauri_api::{self, PageEditableContent, RenderedPage};
use crate::types::StatusKind;
use leptos::prelude::*;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

const MAX_IN_FLIGHT: usize = 2;
/// Pages kept in memory on each side of the visible ones.
pub const KEEP_AROUND: usize = 4;
pub const PAGE_GAP: f32 = 16.0;
pub const PAGES_TOP: f32 = 24.0;

/// How the pages are laid out on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Columns {
    #[default]
    One,
    /// Pages 1 and 2 side by side, then 3 and 4
    Two,
    /// The first page alone, as the cover of a book
    Book,
}

impl Columns {
    pub fn next(self) -> Self {
        match self {
            Self::One => Self::Two,
            Self::Two => Self::Book,
            Self::Book => Self::One,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::One => "one",
            Self::Two => "two",
            Self::Book => "book",
        }
    }

    pub fn from_name(name: &str) -> Self {
        [Self::Two, Self::Book]
            .into_iter()
            .find(|c| c.name() == name)
            .unwrap_or_default()
    }
}

/// Sizes of the pages at 100 %, in the order shown, and how many go on each row.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PageFlow {
    pub sizes: Vec<(f32, f32)>,
    pub columns: Columns,
}

impl PageFlow {
    pub fn row_of(&self, index: usize) -> usize {
        match self.columns {
            Columns::One => index,
            Columns::Two => index / 2,
            Columns::Book => index.div_ceil(2),
        }
    }

    /// Pages of a row
    pub fn row(&self, row: usize) -> Range<usize> {
        let (start, end) = match self.columns {
            Columns::One => (row, row + 1),
            Columns::Two => (row * 2, row * 2 + 2),
            Columns::Book => ((row * 2).saturating_sub(1), row * 2 + 1),
        };
        let count = self.sizes.len();
        start.min(count)..end.min(count)
    }

    pub fn row_height(&self, row: usize) -> f32 {
        self.sizes[self.row(row)]
            .iter()
            .fold(0.0, |max, size| size.1.max(max))
    }

    /// Room for the row of a page: both columns are as wide as the widest page of the document.
    pub fn row_size(&self, index: usize) -> (f32, f32) {
        let height = self.row_height(self.row_of(index));
        let own = self.sizes.get(index).map_or(595.0, |s| s.0);
        let width = match self.columns {
            Columns::One => own,
            _ => self.sizes.iter().fold(0.0_f32, |max, s| s.0.max(max)) * 2.0,
        };
        (width.max(1.0), height.max(1.0))
    }
}

/// Something loaded for a page. `stamp` changes on every load, so views can react to one page
/// without comparing its contents.
#[derive(Clone)]
pub struct Loaded<T> {
    pub stamp: u64,
    path: String,
    zoom_bits: u32,
    pub value: Arc<T>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Job {
    path: String,
    page: u32,
    /// `None` asks for the text layer.
    zoom_bits: Option<u32>,
}

/// What the viewer needs right now.
#[derive(Clone, Default, PartialEq)]
pub struct Wanted {
    pub path: String,
    pub zoom: f32,
    /// Source pages, most urgent first.
    pub pages: Vec<u32>,
    /// Source pages allowed to stay in memory.
    pub keep: Vec<u32>,
}

#[derive(Clone, Copy)]
pub struct PageLoader {
    pub images: RwSignal<HashMap<u32, Loaded<RenderedPage>>>,
    pub texts: RwSignal<HashMap<u32, Loaded<PageEditableContent>>>,
    /// Page sizes at 100 %, as actually drawn (the crop box can differ from the media box).
    pub sizes: RwSignal<HashMap<u32, (f32, f32)>>,
    wanted: StoredValue<Wanted>,
    in_flight: StoredValue<HashSet<Job>>,
    failed: StoredValue<HashSet<Job>>,
    next_stamp: StoredValue<u64>,
    on_status: Callback<(StatusKind, String)>,
}

impl PageLoader {
    pub fn new(on_status: Callback<(StatusKind, String)>) -> Self {
        Self {
            images: RwSignal::new(HashMap::new()),
            texts: RwSignal::new(HashMap::new()),
            sizes: RwSignal::new(HashMap::new()),
            wanted: StoredValue::new(Wanted::default()),
            in_flight: StoredValue::new(HashSet::new()),
            failed: StoredValue::new(HashSet::new()),
            next_stamp: StoredValue::new(0),
            on_status,
        }
    }

    /// Forget everything: page numbers no longer mean the same pages.
    pub fn clear(self) {
        self.images.set(HashMap::new());
        self.texts.set(HashMap::new());
        self.sizes.set(HashMap::new());
    }

    pub fn request(self, wanted: Wanted) {
        self.wanted.set_value(wanted);
        self.pump();
    }

    fn next_job(self) -> Option<Job> {
        self.wanted.with_value(|w| {
            let bits = w.zoom.to_bits();
            let is_free = |job: &Job| {
                !self.in_flight.with_value(|s| s.contains(job))
                    && !self.failed.with_value(|s| s.contains(job))
            };
            let images = w.pages.iter().filter_map(|&page| {
                let ready = self.images.with_untracked(|m| {
                    m.get(&page)
                        .is_some_and(|l| l.path == w.path && l.zoom_bits == bits)
                });
                (!ready).then(|| Job {
                    path: w.path.clone(),
                    page,
                    zoom_bits: Some(bits),
                })
            });
            let texts = w.pages.iter().filter_map(|&page| {
                let ready = self
                    .texts
                    .with_untracked(|m| m.get(&page).is_some_and(|l| l.path == w.path));
                (!ready).then(|| Job {
                    path: w.path.clone(),
                    page,
                    zoom_bits: None,
                })
            });
            images.chain(texts).find(is_free)
        })
    }

    fn stamp(self) -> u64 {
        self.next_stamp.update_value(|n| *n += 1);
        self.next_stamp.get_value()
    }

    fn pump(self) {
        // The document view may have been closed while a page was loading
        while self
            .in_flight
            .try_with_value(|s| s.len() < MAX_IN_FLIGHT)
            .unwrap_or(false)
        {
            let Some(job) = self.next_job() else {
                return;
            };
            self.in_flight.update_value(|s| {
                s.insert(job.clone());
            });
            wasm_bindgen_futures::spawn_local(async move {
                let result = match job.zoom_bits {
                    Some(bits) => tauri_api::render_page(&job.path, job.page, f32::from_bits(bits))
                        .await
                        .map(|img| self.store_image(&job, bits, img)),
                    None => tauri_api::inspect_page_elements(&job.path, job.page)
                        .await
                        .map(|text| self.store_text(&job, text)),
                };
                if self.in_flight.try_with_value(|_| ()).is_none() {
                    return;
                }
                self.in_flight.update_value(|s| {
                    s.remove(&job);
                });
                if let Err(err) = result {
                    let current = self.wanted.with_value(|w| w.path == job.path);
                    if current && job.zoom_bits.is_some() {
                        self.on_status
                            .run((StatusKind::Err, format!("Render failed: {err}")));
                    }
                    self.failed.update_value(|s| {
                        s.insert(job);
                    });
                }
                self.pump();
            });
        }
    }

    /// Whether a finished job still belongs to the open document and to a nearby page.
    fn is_current(self, job: &Job) -> bool {
        self.wanted
            .try_with_value(|w| w.path == job.path && w.keep.contains(&job.page))
            .unwrap_or(false)
    }

    fn store_image(self, job: &Job, zoom_bits: u32, img: RenderedPage) {
        if !self.is_current(job) {
            return;
        }
        let zoom = f32::from_bits(zoom_bits);
        let size = (img.width as f32 / zoom, img.height as f32 / zoom);
        let known = self
            .sizes
            .with_untracked(|m| m.get(&job.page).copied())
            .unwrap_or_default();
        // Rounding to whole pixels moves the size a little at every zoom: ignore that
        if (known.0 - size.0).abs() > 4.0 || (known.1 - size.1).abs() > 4.0 {
            self.sizes.update(|m| {
                m.insert(job.page, size);
            });
        }
        let loaded = Loaded {
            stamp: self.stamp(),
            path: job.path.clone(),
            zoom_bits,
            value: Arc::new(img),
        };
        let keep = self.wanted.with_value(|w| w.keep.clone());
        self.images.update(|m| {
            m.insert(job.page, loaded);
            m.retain(|page, _| keep.contains(page));
        });
    }

    fn store_text(self, job: &Job, text: PageEditableContent) {
        if !self.is_current(job) {
            return;
        }
        let loaded = Loaded {
            stamp: self.stamp(),
            path: job.path.clone(),
            zoom_bits: 0,
            value: Arc::new(text),
        };
        let keep = self.wanted.with_value(|w| w.keep.clone());
        self.texts.update(|m| {
            m.insert(job.page, loaded);
            m.retain(|page, _| keep.contains(page));
        });
    }
}

/// Distance from the top of the scrolled content to the top of page `index`.
pub fn page_top(flow: &PageFlow, zoom: f32, index: usize) -> f32 {
    PAGES_TOP
        + (0..flow.row_of(index))
            .map(|row| flow.row_height(row) * zoom + PAGE_GAP)
            .sum::<f32>()
}

/// First page of the row at height `y` of the scrolled content, and how far into the row it falls
/// (0 to 1).
pub fn page_at(flow: &PageFlow, zoom: f32, y: f32) -> (usize, f32) {
    let mut top = PAGES_TOP;
    let count = flow.sizes.len();
    let rows = count.checked_sub(1).map_or(0, |last| flow.row_of(last) + 1);
    for row in 0..rows {
        let h = (flow.row_height(row) * zoom).max(1.0);
        if y < top + h + PAGE_GAP || row + 1 == rows {
            return (flow.row(row).start, ((y - top) / h).clamp(0.0, 1.0));
        }
        top += h + PAGE_GAP;
    }
    (0, 0.0)
}
