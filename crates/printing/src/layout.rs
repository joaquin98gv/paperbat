use serde::{Deserialize, Serialize};

/// Room around each page when several share a sheet, in millimeters.
const GAP: f32 = 4.0;
/// The same paper has slightly different sizes in each program: 210 or 209.97 mm.
const SAME_SIZE: f32 = 0.99;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sizing {
    /// Real size, and smaller only when the page does not fit on the paper
    #[default]
    Shrink,
    Actual,
    /// As large as the paper allows
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    /// Each sheet follows its page
    #[default]
    Auto,
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Layout {
    /// Paper in millimeters
    pub width: f32,
    pub height: f32,
    /// Pages to print, starting at 0, in order
    pub pages: Vec<usize>,
    /// 1, 2 or 4
    pub per_sheet: usize,
    pub sizing: Sizing,
    pub orientation: Orientation,
}

/// Where a page goes, in millimeters from the top left corner of the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// 1.0 is the real size
    pub scale: f32,
}

/// One side of a paper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub width: f32,
    pub height: f32,
    pub places: Vec<Place>,
}

impl Sheet {
    pub fn is_landscape(&self) -> bool {
        self.width > self.height
    }
}

/// Lay out the pages on sheets. `sizes` are those of every page of the document, in millimeters.
pub fn plan(sizes: &[(f32, f32)], layout: &Layout) -> Vec<Sheet> {
    let (short, long) = if layout.width <= layout.height {
        (layout.width, layout.height)
    } else {
        (layout.height, layout.width)
    };
    if !(short > 0.0 && long.is_finite()) {
        return Vec::new();
    }
    let usable = |&&page: &&usize| sizes.get(page).is_some_and(|s| s.0 > 0.0 && s.1 > 0.0);
    let pages: Vec<usize> = layout.pages.iter().filter(usable).copied().collect();
    pages
        .chunks(layout.per_sheet.max(1))
        .map(|group| {
            let upright = arrange(group, sizes, (short, long), layout);
            let lying = arrange(group, sizes, (long, short), layout);
            match layout.orientation {
                Orientation::Portrait => upright,
                Orientation::Landscape => lying,
                Orientation::Auto if layout.per_sheet <= 1 => {
                    let (w, h) = sizes[group[0]];
                    if w > h { lying } else { upright }
                }
                // The one that leaves the pages larger
                Orientation::Auto => {
                    let smallest = |s: &Sheet| s.places.iter().map(|p| p.scale).fold(9e9, f32::min);
                    if smallest(&lying) > smallest(&upright) {
                        lying
                    } else {
                        upright
                    }
                }
            }
        })
        .collect()
}

fn arrange(pages: &[usize], sizes: &[(f32, f32)], paper: (f32, f32), layout: &Layout) -> Sheet {
    let lying = paper.0 > paper.1;
    let (columns, rows) = match layout.per_sheet {
        0 | 1 => (1, 1),
        2 if lying => (2, 1),
        2 => (1, 2),
        _ => (2, 2),
    };
    let gap = if columns * rows > 1 { GAP } else { 0.0 };
    let cell = (paper.0 / columns as f32, paper.1 / rows as f32);
    let place = |(i, &page): (usize, &usize)| {
        let (w, h) = sizes[page];
        let fit = ((cell.0 - 2.0 * gap) / w).min((cell.1 - 2.0 * gap) / h);
        let scale = match layout.sizing {
            Sizing::Fill => fit,
            // Real size makes no sense when several pages share the paper
            Sizing::Actual if columns * rows == 1 => 1.0,
            _ if fit >= SAME_SIZE => 1.0,
            _ => fit,
        };
        let (width, height) = (w * scale, h * scale);
        Place {
            page,
            x: cell.0 * (i % columns) as f32 + (cell.0 - width) / 2.0,
            y: cell.1 * (i / columns) as f32 + (cell.1 - height) / 2.0,
            width,
            height,
            scale,
        }
    };
    Sheet {
        width: paper.0,
        height: paper.1,
        places: pages.iter().enumerate().map(place).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A4: (f32, f32) = (210.0, 297.0);
    const LETTER: (f32, f32) = (215.9, 279.4);

    fn layout(paper: (f32, f32), pages: usize) -> Layout {
        Layout {
            width: paper.0,
            height: paper.1,
            pages: (0..pages).collect(),
            per_sheet: 1,
            ..Layout::default()
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.05
    }

    #[test]
    fn same_paper_keeps_the_real_size() {
        let sheets = plan(&[(209.9, 297.1)], &layout(A4, 1));
        let p = sheets[0].places[0];
        assert_eq!(p.scale, 1.0);
        assert!(p.x.abs() < 0.1 && p.y.abs() < 0.1, "{p:?}");
    }

    #[test]
    fn larger_page_shrinks_only_what_is_needed() {
        let p = plan(&[A4], &layout(LETTER, 1))[0].places[0];
        assert!(close(p.scale, 279.4 / 297.0) && close(p.y, 0.0), "{p:?}");
        assert!(close(p.x, (215.9 - 210.0 * p.scale) / 2.0));
        let mut real = layout(LETTER, 1);
        real.sizing = Sizing::Actual;
        let p = plan(&[A4], &real)[0].places[0];
        assert!(p.scale == 1.0 && close(p.y, -8.8), "{p:?}");
    }

    #[test]
    fn small_page_grows_only_when_filling() {
        let small = (100.0, 100.0);
        assert_eq!(plan(&[small], &layout(A4, 1))[0].places[0].scale, 1.0);
        let mut fill = layout(A4, 1);
        fill.sizing = Sizing::Fill;
        assert!(close(plan(&[small], &fill)[0].places[0].scale, 2.1));
    }

    #[test]
    fn sheets_follow_their_pages() {
        let sheets = plan(&[A4, (297.0, 210.0)], &layout(A4, 2));
        assert!(!sheets[0].is_landscape() && sheets[1].is_landscape());
        assert!(sheets.iter().all(|s| s.places[0].scale == 1.0));
    }

    #[test]
    fn several_pages_share_a_sheet_without_touching() {
        let mut two = layout(A4, 5);
        two.per_sheet = 2;
        let sheets = plan(&[A4; 5], &two);
        assert_eq!(sheets.len(), 3);
        assert!(sheets[0].is_landscape());
        let [a, b] = sheets[0].places[..] else {
            panic!()
        };
        assert!(a.x > 0.0 && a.x + a.width < b.x && b.x + b.width < 297.0);
        two.per_sheet = 4;
        let sheets = plan(&[A4; 5], &two);
        assert_eq!((sheets.len(), sheets[1].places.len()), (2, 1));
        assert!(!sheets[0].is_landscape());
    }

    #[test]
    fn pages_that_do_not_exist_are_skipped() {
        let mut l = layout(A4, 0);
        l.pages = vec![7, 0];
        assert_eq!(plan(&[A4], &l).len(), 1);
        l.width = 0.0;
        assert!(plan(&[A4], &l).is_empty());
    }
}
