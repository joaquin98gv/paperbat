//! Tables and paragraphs from the position of the letters and lines of a page.

use crate::layout::{extent, is_apart, lines};
use crate::redact::{Glyph, Layout, Rect};

/// Part of a page, in reading order.
#[derive(Debug, Clone)]
pub(crate) enum Block {
    Line { text: String, bold: bool, size: f32 },
    Table(Table),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Table {
    /// Every row has the same number of cells
    pub(crate) rows: Vec<Row>,
    /// Horizontal range of the text of each column, on the page
    pub(crate) columns: Vec<(f32, f32)>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Row {
    pub(crate) cells: Vec<String>,
    pub(crate) bold: bool,
}

#[derive(Debug, Clone)]
struct Word {
    text: String,
    x0: f32,
    x1: f32,
    bold: bool,
}

#[derive(Debug, Clone)]
struct TextLine {
    words: Vec<Word>,
    y: f32,
    size: f32,
    level: bool,
}

impl TextLine {
    /// Join the words that are closer than `gap` times the font size.
    fn chunks(&self, gap: f32) -> Vec<Word> {
        let mut out: Vec<Word> = Vec::new();
        for word in &self.words {
            match out.last_mut() {
                Some(last) if word.x0 - last.x1 < gap * self.size => {
                    last.text.push(' ');
                    last.text.push_str(&word.text);
                    last.x1 = last.x1.max(word.x1);
                }
                _ => out.push(word.clone()),
            }
        }
        out
    }

    fn bold(&self) -> bool {
        self.words.iter().all(|w| w.bold)
    }

    fn block(&self) -> Block {
        let text: Vec<&str> = self.words.iter().map(|w| w.text.as_str()).collect();
        Block::Line {
            text: text.join(" "),
            bold: self.bold(),
            size: self.size,
        }
    }
}

fn text_lines(glyphs: &[Glyph]) -> Vec<TextLine> {
    let mut out = Vec::new();
    for line in lines(glyphs) {
        let mut words: Vec<Word> = Vec::new();
        let mut previous: Option<&Glyph> = None;
        for glyph in line.iter().map(|i| &glyphs[*i]) {
            if glyph.text.trim().is_empty() {
                previous = None;
                continue;
            }
            let (x0, x1) = extent(glyph);
            match words.last_mut() {
                Some(word) if previous.is_some_and(|p| !is_apart(p, glyph)) => {
                    word.text.push_str(&glyph.text);
                    word.x1 = word.x1.max(x1);
                    word.bold &= glyph.bold;
                }
                _ => words.push(Word {
                    text: glyph.text.clone(),
                    x0,
                    x1,
                    bold: glyph.bold,
                }),
            }
            previous = Some(glyph);
        }
        if let (false, Some(first)) = (words.is_empty(), line.first().map(|i| &glyphs[*i])) {
            out.push(TextLine {
                words,
                y: first.origin.1,
                size: line.iter().map(|i| glyphs[*i].size).fold(1.0, f32::max),
                level: first.angle.abs() < 2.0,
            });
        }
    }
    out
}

/// Sorted values without the ones closer than `gap` to the previous.
fn distinct(mut values: Vec<f32>, gap: f32) -> Vec<f32> {
    values.sort_by(f32::total_cmp);
    values.dedup_by(|b, a| *b - *a < gap);
    values
}

/// Gaps between columns: positions that (almost) no row crosses.
fn gaps_between_columns(rows: &[&TextLine]) -> Vec<f32> {
    // With many rows, the spaces between words do not line up, so narrower gaps are reliable.
    let gap = if rows.len() >= 6 { 0.45 } else { 0.9 };
    let mut events: Vec<(f32, i32)> = Vec::new();
    for row in rows {
        for chunk in row.chunks(gap) {
            events.push((chunk.x0, 1));
            events.push((chunk.x1, -1));
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    let allowed = (rows.len() / 12) as i32;
    let size = rows.iter().map(|r| r.size).sum::<f32>() / rows.len().max(1) as f32;
    let mut out = Vec::new();
    let mut open = 0;
    let mut start: Option<f32> = None;
    for (x, change) in events {
        if open <= allowed
            && open + change > allowed
            && let Some(from) = start.take()
            && x - from >= size * 0.4
        {
            out.push((from + x) / 2.0);
        }
        if open > allowed && open + change <= allowed {
            start = Some(x);
        }
        open += change;
    }
    out
}

fn build_table(rows: &[&TextLine], rules: &[Rect]) -> Option<Table> {
    let size = rows.iter().map(|r| r.size).sum::<f32>() / rows.len().max(1) as f32;
    let (bottom, top) = (rows.last()?.y - size * 0.4, rows.first()?.y + size);
    let left = rows
        .iter()
        .filter_map(|r| r.words.first())
        .map(|w| w.x0)
        .fold(f32::MAX, f32::min);
    let right = rows
        .iter()
        .filter_map(|r| r.words.last())
        .map(|w| w.x1)
        .fold(0.0, f32::max);

    // Drawn borders are the best evidence, as long as together they run most of the height.
    let vertical: Vec<&Rect> = rules
        .iter()
        .filter(|r| r[2] - r[0] < 1.0 && r[3] - r[1] > size * 0.8 && r[3] > bottom && r[1] < top)
        .collect();
    let borders: Vec<f32> = distinct(vertical.iter().map(|r| r[0]).collect(), 3.0)
        .into_iter()
        .filter(|x| {
            let drawn: f32 = distinct_length(
                vertical
                    .iter()
                    .filter(|r| (r[0] - x).abs() < 3.0)
                    .map(|r| (r[1], r[3]))
                    .collect(),
                (bottom, top),
            );
            *x > left && *x < right && drawn > (top - bottom) * 0.6
        })
        .collect();
    let ruled = !borders.is_empty();
    let edges = if ruled {
        borders
    } else {
        gaps_between_columns(rows)
    };
    if edges.is_empty() {
        return None;
    }

    let columns = edges.len() + 1;
    let across: Vec<f32> = distinct(
        rules
            .iter()
            .filter(|r| r[3] - r[1] < 1.0 && r[2] - r[0] > size && r[1] > bottom && r[1] < top)
            .map(|r| r[1])
            .collect(),
        size * 0.5,
    );
    let row_lines = across.len() + 1 >= rows.len() / 4 && across.len() >= 2;

    let mut table: Vec<Row> = Vec::new();
    let mut ranges = vec![(f32::MAX, f32::MIN); columns];
    let mut previous: Option<&TextLine> = None;
    for line in rows {
        let mut cells = vec![String::new(); columns];
        let pieces = if ruled {
            line.words.clone()
        } else {
            line.chunks(0.45)
        };
        for piece in pieces {
            let common = |c: usize| {
                let from = if c == 0 { f32::MIN } else { edges[c - 1] };
                let to = edges.get(c).copied().unwrap_or(f32::MAX);
                piece.x1.min(to) - piece.x0.max(from)
            };
            let best = (0..columns).max_by(|a, b| common(*a).total_cmp(&common(*b)))?;
            if !cells[best].is_empty() {
                cells[best].push(' ');
            }
            cells[best].push_str(&piece.text);
            let range = &mut ranges[best];
            *range = (range.0.min(piece.x0), range.1.max(piece.x1));
        }
        // A wrapped cell continues on the next line.
        let continues = previous.is_some_and(|p| {
            if row_lines && ruled {
                !across
                    .iter()
                    .any(|y| *y < p.y + size * 0.3 && *y > line.y + size * 0.3)
            } else {
                let filled: Vec<usize> = (0..columns).filter(|c| !cells[*c].is_empty()).collect();
                let above = table.last().map(|r: &Row| &r.cells);
                matches!(filled[..], [c] if c > 0 && above.is_some_and(|a| !a[c].is_empty()))
                    && p.y - line.y < size * 1.35
            }
        });
        if let (true, Some(row)) = (continues, table.last_mut()) {
            for (cell, more) in row.cells.iter_mut().zip(cells) {
                if !cell.is_empty() && !more.is_empty() {
                    cell.push(' ');
                }
                cell.push_str(&more);
            }
        } else {
            let bold = line.bold();
            table.push(Row { cells, bold });
        }
        previous = Some(line);
    }

    let used: Vec<bool> = ranges.iter().map(|r| r.0 <= r.1).collect();
    for row in &mut table {
        let mut keep = used.iter();
        row.cells.retain(|_| *keep.next().unwrap_or(&true));
    }
    ranges.retain(|r| r.0 <= r.1);
    if !ruled {
        join_titles_with_values(&mut table, &mut ranges);
    }
    (ranges.len() > 1 && table.len() > 1).then_some(Table {
        rows: table,
        columns: ranges,
    })
}

/// A centred title may not overlap the values under it, which looks like two columns: one with only
/// the title and one with everything but the title.
fn join_titles_with_values(table: &mut [Row], ranges: &mut Vec<(f32, f32)>) {
    let mut c = 0;
    while c + 1 < ranges.len() {
        let only_title = |c: usize| {
            !table[0].cells[c].is_empty() && table[1..].iter().all(|r| r.cells[c].is_empty())
        };
        let no_title = |c: usize| table[0].cells[c].is_empty();
        if table.len() > 2
            && ((only_title(c) && no_title(c + 1)) || (no_title(c) && only_title(c + 1)))
        {
            for row in table.iter_mut() {
                let right = row.cells.remove(c + 1);
                row.cells[c].push_str(&right);
            }
            let right = ranges.remove(c + 1);
            ranges[c] = (ranges[c].0.min(right.0), ranges[c].1.max(right.1));
        } else {
            c += 1;
        }
    }
}

/// Length covered by the segments inside the limits, without counting overlaps twice.
fn distinct_length(mut segments: Vec<(f32, f32)>, (from, to): (f32, f32)) -> f32 {
    segments.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut reached = from;
    let mut total = 0.0;
    for (a, b) in segments {
        let (a, b) = (a.max(reached), b.min(to));
        if b > a {
            total += b - a;
            reached = b;
        }
    }
    total
}

/// Split a page into tables and lines of text, top to bottom.
pub(crate) fn page_blocks(layout: &Layout) -> Vec<Block> {
    let (level, tilted): (Vec<TextLine>, Vec<TextLine>) = text_lines(&layout.glyphs)
        .into_iter()
        .partition(|l| l.level);
    let several = |line: &TextLine| line.chunks(0.9).len() > 1;
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < level.len() {
        // A table is a run of lines with several chunks; a wrapped cell or a subtitle may leave
        // up to two single ones in between.
        let mut end = i;
        if several(&level[i]) {
            let mut j = i + 1;
            while j < level.len() && j - end <= 3 {
                if level[j - 1].y - level[j].y > level[j].size * 4.0 {
                    break;
                }
                if several(&level[j]) {
                    end = j;
                }
                j += 1;
            }
            // The last row may have a wrapped cell too.
            let second = level[i..=end]
                .iter()
                .filter_map(|l| l.chunks(0.9).get(1).map(|c| c.x0))
                .fold(f32::MAX, f32::min);
            while let Some(next) = level.get(end + 1)
                && level[end].y - next.y < next.size * 1.35
                && next.words[0].x0 > second - 2.0
            {
                end += 1;
            }
        }
        let rows: Vec<&TextLine> = level[i..=end].iter().collect();
        let table = if rows.iter().filter(|r| several(r)).count() >= 3 {
            build_table(&rows, &layout.rules)
        } else {
            None
        };
        match table {
            Some(table) => {
                blocks.push(Block::Table(table));
                i = end + 1;
            }
            None => {
                blocks.push(level[i].block());
                i += 1;
            }
        }
    }
    blocks.extend(tilted.iter().map(TextLine::block));
    blocks
}

/// Which character separates decimals in a set of texts, if there is any clear evidence.
pub(crate) fn decimal_separator<'a>(texts: impl Iterator<Item = &'a str>) -> Option<char> {
    let (mut dot, mut comma) = (0, 0);
    for text in texts {
        let text = text.trim().trim_start_matches('-');
        if text.is_empty()
            || !text
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
        {
            continue;
        }
        let dots = text.matches('.').count();
        let commas = text.matches(',').count();
        let after = |c| text.rsplit(c).next().map_or(0, str::len);
        match (dots, commas) {
            (0, 0) => {}
            (_, 0) if dots > 1 => comma += 1,
            (0, _) if commas > 1 => dot += 1,
            (1, 0) if after('.') != 3 || text.starts_with("0.") => dot += 1,
            (0, 1) if after(',') != 3 || text.starts_with("0,") => comma += 1,
            (1, 0) | (0, 1) => {}
            _ if text.rfind('.') > text.rfind(',') => dot += 1,
            _ => comma += 1,
        }
    }
    match dot.cmp(&comma) {
        std::cmp::Ordering::Greater => Some('.'),
        std::cmp::Ordering::Less => Some(','),
        std::cmp::Ordering::Equal => None,
    }
}

/// A number as written in a table.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Number {
    /// Plain form: `-1234.50`
    pub(crate) plain: String,
    pub(crate) decimals: usize,
    pub(crate) grouped: bool,
}

/// Read a number, or `None` when it is something else or could be read in two ways. Codes (with
/// leading zeros or very long) are not numbers: a spreadsheet would damage them.
pub(crate) fn parse_number(text: &str, decimal: Option<char>) -> Option<Number> {
    let text = text.trim();
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text),
    };
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let (whole, fraction) = match decimal {
        Some(point) => match digits.split_once(point) {
            Some((whole, fraction)) => (whole, fraction),
            None => (digits, ""),
        },
        None => (digits, ""),
    };
    let all_digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    let thousands = match decimal {
        Some('.') => ',',
        Some(_) => '.',
        None => '\0',
    };
    let groups: Vec<&str> = whole.split(thousands).collect();
    let grouped = groups.len() > 1;
    let valid = groups.iter().all(|g| !g.is_empty() && all_digits(g))
        && (!grouped || (groups[0].len() <= 3 && groups[1..].iter().all(|g| g.len() == 3)));
    let whole = groups.concat();
    if !valid
        || !all_digits(fraction)
        || digits.ends_with(|c: char| !c.is_ascii_digit())
        || whole.len() > 11
        || (whole.len() > 1 && whole.starts_with('0'))
    {
        return None;
    }
    let point = if fraction.is_empty() { "" } else { "." };
    Some(Number {
        plain: format!("{sign}{whole}{point}{fraction}"),
        decimals: fraction.len(),
        grouped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centred_titles_join_their_values() {
        let row = |cells: [&str; 4]| Row {
            cells: cells.map(String::from).to_vec(),
            bold: false,
        };
        let mut table = vec![
            row(["Producto", "", "Cantidad", "Debe"]),
            row(["Cable", "12", "", ""]),
            row(["Teclado", "3", "", "5"]),
        ];
        let mut ranges = vec![(0.0, 9.0), (10.0, 12.0), (14.0, 20.0), (30.0, 40.0)];
        join_titles_with_values(&mut table, &mut ranges);
        assert_eq!(table[0].cells, ["Producto", "Cantidad", "Debe"]);
        assert_eq!(table[1].cells, ["Cable", "12", ""]);
        assert_eq!(ranges[1], (10.0, 20.0));
    }

    #[test]
    fn numbers_are_read_with_the_separators_of_the_document() {
        let sep = |texts: &[&str]| decimal_separator(texts.iter().copied());
        assert_eq!(sep(&["1.234,50", "3,5", "Ref. 1.5"]), Some(','));
        assert_eq!(sep(&["1,234.50", "12"]), Some('.'));
        assert_eq!(sep(&["1.234", "2.500"]), None);
        let plain = |t: &str, d| parse_number(t, d).map(|n| n.plain);
        assert_eq!(plain("1.234,50", Some(',')).as_deref(), Some("1234.50"));
        assert_eq!(plain("-1,234", Some('.')).as_deref(), Some("-1234"));
        assert_eq!(plain("15", None).as_deref(), Some("15"));
        for text in [
            "1.234",
            "007",
            "7750182000123",
            "1.2.3",
            "12-05",
            "5%",
            "",
            "-",
            "1,",
        ] {
            assert_eq!(plain(text, None), None, "{text}");
        }
        assert_eq!(plain("12.34.567", Some(',')), None);
    }
}
