//! Reading order: from loose letters to lines.

use crate::redact::Glyph;

/// Position along the baseline and across it, for text at any angle.
fn along(glyph: &Glyph, (x, y): (f32, f32)) -> (f32, f32) {
    let (sin, cos) = glyph.angle.to_radians().sin_cos();
    (x * cos + y * sin, y * cos - x * sin)
}

/// Where the letter starts and ends along its baseline.
pub(crate) fn extent(glyph: &Glyph) -> (f32, f32) {
    let start = along(glyph, glyph.origin).0;
    let [x0, y0, x1, y1] = glyph.bbox;
    let (sin, cos) = glyph.angle.to_radians().sin_cos();
    let end = if sin.abs() < 0.1 || cos.abs() < 0.1 {
        let a = along(glyph, (x0, y0)).0;
        a.max(along(glyph, (x1, y1)).0)
    } else {
        start + glyph.size * 0.5
    };
    (start, end)
}

fn same_direction(a: &Glyph, b: &Glyph) -> bool {
    let difference = (a.angle - b.angle).rem_euclid(360.0);
    !(2.0..=358.0).contains(&difference)
}

/// Whether two consecutive letters belong to different words.
pub(crate) fn is_apart(a: &Glyph, b: &Glyph) -> bool {
    let size = a.size.max(b.size);
    let (start, line) = along(a, b.origin);
    let (_, end) = extent(a);
    !same_direction(a, b)
        || (line - along(a, a.origin).1).abs() > size * 0.35
        || start - end > size * 0.2
        || start < extent(a).0 - size * 0.5
}

/// Group letters into lines, top to bottom, each one ordered along its baseline. Letters drawn
/// twice in the same place (a common way to fake bold) appear once.
pub(crate) fn lines(glyphs: &[Glyph]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..glyphs.len()).collect();
    let direction = |g: &Glyph| (g.angle.rem_euclid(360.0) / 4.0).round() as i32 % 90;
    let across = |g: &Glyph| along(g, g.origin).1;
    order.sort_by(|a, b| {
        let (a, b) = (&glyphs[*a], &glyphs[*b]);
        (direction(a).cmp(&direction(b))).then(across(b).total_cmp(&across(a)))
    });
    let mut lines: Vec<Vec<usize>> = Vec::new();
    for index in order {
        let glyph = &glyphs[index];
        let joins = lines.last().and_then(|l| l.first()).is_some_and(|first| {
            let first = &glyphs[*first];
            direction(first) == direction(glyph)
                && (across(first) - across(glyph)).abs() < first.size.max(glyph.size) * 0.3
        });
        if joins && let Some(line) = lines.last_mut() {
            line.push(index);
        } else {
            lines.push(vec![index]);
        }
    }
    for line in &mut lines {
        line.sort_by(|a, b| extent(&glyphs[*a]).0.total_cmp(&extent(&glyphs[*b]).0));
        line.dedup_by(|b, a| {
            let (a, b) = (&glyphs[*a], &glyphs[*b]);
            a.text == b.text && (extent(a).0 - extent(b).0).abs() < a.size * 0.12
        });
    }
    lines
}
