//! Paragraphs of a page: lines that continue one another.

use crate::layout::{extent, is_apart, lines};
use crate::redact::{Glyph, Rect};

/// A piece of text on one baseline.
#[derive(Debug, Clone)]
pub(crate) struct Line {
    pub(crate) text: String,
    /// Displayed page space, bottom-left origin
    pub(crate) bbox: Rect,
    /// Start of the baseline
    pub(crate) origin: (f32, f32),
    pub(crate) size: f32,
    pub(crate) angle: f32,
    pub(crate) bold: bool,
    /// Position in the list it came from
    pub(crate) index: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct Paragraph {
    pub(crate) lines: Vec<Line>,
    pub(crate) bbox: Rect,
}

fn join(a: Rect, b: Rect) -> Rect {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// Visible lines, cut where there is a wide gap: columns are different lines.
pub(crate) fn split_lines(glyphs: &[Glyph]) -> Vec<Line> {
    let mut out = Vec::new();
    for indices in lines(glyphs) {
        let mut current: Option<(Line, f32)> = None;
        let mut previous: Option<&Glyph> = None;
        for glyph in indices.iter().map(|i| &glyphs[*i]) {
            if glyph.text.trim().is_empty() || glyph.invisible {
                continue;
            }
            let (start, end) = extent(glyph);
            let gap = current.as_ref().map_or(0.0, |(_, last)| start - last);
            if gap > glyph.size * 1.4
                && let Some((line, _)) = current.take()
            {
                out.push(line);
            }
            match &mut current {
                Some((line, last)) => {
                    if previous.is_some_and(|p| is_apart(p, glyph)) {
                        line.text.push(' ');
                    }
                    line.text.push_str(&glyph.text);
                    line.bbox = join(line.bbox, glyph.bbox);
                    line.size = line.size.max(glyph.size);
                    line.bold &= glyph.bold;
                    *last = last.max(end);
                }
                None => {
                    let line = Line {
                        text: glyph.text.clone(),
                        bbox: glyph.bbox,
                        origin: glyph.origin,
                        size: glyph.size,
                        angle: glyph.angle,
                        bold: glyph.bold,
                        index: 0,
                    };
                    current = Some((line, end));
                }
            }
            previous = Some(glyph);
        }
        out.extend(current.map(|(line, _)| line));
    }
    out
}

/// Whether the text starts like an item of a list.
fn is_item(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if matches!(
        first,
        '•' | '●' | '▪' | '◦' | '·' | '–' | '—' | '-' | '*' | '○' | '■'
    ) {
        return true;
    }
    let mark: String = text.chars().take_while(|c| !c.is_whitespace()).collect();
    let inner = mark.trim_end_matches([')', '.']);
    inner.len() < mark.len()
        && inner.len() <= 3
        && (inner.chars().all(|c| c.is_ascii_digit()) || inner.chars().count() == 1)
}

/// Paragraphs of a page, in reading order.
pub(crate) fn paragraphs(glyphs: &[Glyph]) -> Vec<Paragraph> {
    group(split_lines(glyphs))
}

/// Group lines, given from top to bottom, into paragraphs.
pub(crate) fn group(lines: Vec<Line>) -> Vec<Paragraph> {
    let mut out: Vec<Paragraph> = Vec::new();
    for line in lines {
        let level = line.angle.abs() < 2.0;
        // The paragraph just above, among those of every column
        let above = out.iter().rposition(|p| {
            let Some(last) = p.lines.last() else {
                return false;
            };
            let step = last.origin.1 - line.origin.1;
            let same_look = (last.size - line.size).abs() < line.size * 0.08
                && last.bold == line.bold
                && last.angle.abs() < 2.0;
            // Lines of a paragraph are evenly spaced
            let even = match p.lines.len() {
                0 | 1 => step < line.size * 1.75,
                n => {
                    let usual = p.lines[n - 2].origin.1 - last.origin.1;
                    (step - usual).abs() < line.size * 0.25
                }
            };
            let overlap = p.bbox[2].min(line.bbox[2]) - p.bbox[0].max(line.bbox[0]);
            let narrow = (p.bbox[2] - p.bbox[0]).min(line.bbox[2] - line.bbox[0]);
            let left = (p.bbox[0] - line.bbox[0]).abs() < line.size * 1.5;
            let center = ((p.bbox[0] + p.bbox[2]) - (line.bbox[0] + line.bbox[2])).abs() / 2.0
                < line.size * 0.6;
            let first = &p.lines[0];
            let indented = p.lines.len() == 1
                && line.bbox[0] < first.bbox[0]
                && first.bbox[0] - line.bbox[0] < line.size * 5.0;
            let hanging = is_item(&first.text)
                && line.bbox[0] > first.bbox[0]
                && line.bbox[0] - first.bbox[0] < line.size * 4.0;
            step > line.size * 0.5
                && same_look
                && even
                && overlap > narrow * 0.6
                && (left || center || indented || hanging)
        });
        let above = above.filter(|at| {
            let p = &out[*at];
            // A line that ends well before the margin was the last one of its paragraph
            let ends = p.lines.last().map_or(0.0, |l| l.bbox[2]);
            let widest = p.bbox[2].max(line.bbox[2]);
            let word: f32 = line.text.chars().take_while(|c| *c != ' ').count() as f32;
            let centred = (ends - p.bbox[2]).abs() > 0.1
                && ((p.bbox[0] + p.bbox[2]) - (line.bbox[0] + line.bbox[2])).abs()
                    < line.size * 0.6;
            let fits = ends + (word + 1.0) * line.size * 0.5 < widest - line.size * 1.5;
            level && !is_item(&line.text) && (!fits || centred)
        });
        match above {
            Some(at) => {
                let p = &mut out[at];
                p.bbox = join(p.bbox, line.bbox);
                p.lines.push(line);
            }
            None => out.push(Paragraph {
                bbox: line.bbox,
                lines: vec![line],
            }),
        }
    }
    out
}

impl Paragraph {
    /// The text without the line breaks that only came from the width of the page.
    pub(crate) fn text(&self) -> String {
        let mut out = String::new();
        for line in &self.lines {
            if out.is_empty() {
                out.push_str(&line.text);
                continue;
            }
            // A word cut at the end of the line
            let cut = out.ends_with('-')
                && out.chars().rev().nth(1).is_some_and(char::is_lowercase)
                && line.text.starts_with(char::is_lowercase);
            if cut {
                out.pop();
            } else {
                out.push(' ');
            }
            out.push_str(&line.text);
        }
        out
    }

    /// Distance between baselines, in font sizes.
    pub(crate) fn leading(&self) -> f32 {
        let (Some(first), Some(last)) = (self.lines.first(), self.lines.last()) else {
            return 1.2;
        };
        if self.lines.len() < 2 {
            return 1.2;
        }
        let step = (first.origin.1 - last.origin.1) / (self.lines.len() - 1) as f32;
        (step / first.size.max(0.1)).clamp(0.8, 3.0)
    }

    /// Every line but the last reaches both margins.
    pub(crate) fn is_justified(&self) -> bool {
        let Some((_, full)) = self.lines.split_last() else {
            return false;
        };
        full.len() > 1
            && full
                .iter()
                .all(|l| (self.bbox[2] - l.bbox[2]).abs() < l.size * 0.15)
    }

    pub(crate) fn is_centred(&self) -> bool {
        let first = &self.lines[0];
        let middle = |l: &Line| (l.bbox[0] + l.bbox[2]) / 2.0;
        self.lines.len() > 1
            && self
                .lines
                .iter()
                .all(|l| (middle(l) - middle(first)).abs() < l.size * 0.5)
            && self
                .lines
                .iter()
                .any(|l| (l.bbox[0] - first.bbox[0]).abs() > l.size * 0.7)
    }
}
