//! Just enough of TrueType to put a font of the system inside a PDF, with only some letters.

use std::collections::{BTreeMap, BTreeSet};

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn i16_at(data: &[u8], at: usize) -> Option<i16> {
    u16_at(data, at).map(|v| v as i16)
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

pub(crate) struct Font {
    data: Vec<u8>,
    tables: BTreeMap<[u8; 4], (usize, usize)>,
    pub(crate) units: f32,
    glyphs: u16,
    long_loca: bool,
    metrics: u16,
}

impl Font {
    pub(crate) fn parse(data: Vec<u8>) -> Option<Self> {
        // Collections and fonts with PostScript outlines are left out
        if !matches!(u32_at(&data, 0)?, 0x0001_0000 | 0x7472_7565) {
            return None;
        }
        let mut tables = BTreeMap::new();
        for i in 0..usize::from(u16_at(&data, 4)?) {
            let at = 12 + i * 16;
            let tag: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
            let start = u32_at(&data, at + 8)? as usize;
            let len = u32_at(&data, at + 12)? as usize;
            data.get(start..start.checked_add(len)?)?;
            tables.insert(tag, (start, len));
        }
        let start = |tag: &[u8; 4]| tables.get(tag).map(|t| t.0);
        let head = start(b"head")?;
        start(b"glyf")?;
        start(b"loca")?;
        let units = f32::from(u16_at(&data, head + 18)?);
        let long_loca = i16_at(&data, head + 50)? != 0;
        let glyphs = u16_at(&data, start(b"maxp")? + 4)?;
        let metrics = u16_at(&data, start(b"hhea")? + 34)?;
        if units < 16.0 || metrics == 0 {
            return None;
        }
        Some(Self {
            units,
            glyphs,
            long_loca,
            metrics,
            tables,
            data,
        })
    }

    fn table(&self, tag: &[u8; 4]) -> Option<&[u8]> {
        let (start, len) = *self.tables.get(tag)?;
        self.data.get(start..start + len)
    }

    /// Whether the maker of the font allows putting it inside documents.
    pub(crate) fn can_embed(&self) -> bool {
        self.table(b"OS/2")
            .and_then(|t| u16_at(t, 8))
            .is_none_or(|kind| kind & 0x000F != 2 && kind & 0x0200 == 0)
    }

    pub(crate) fn glyph(&self, c: char) -> Option<u16> {
        let cmap = self.table(b"cmap")?;
        let code = u16::try_from(c as u32).ok()?;
        let sub = (0..usize::from(u16_at(cmap, 2)?)).find_map(|i| {
            let at = 4 + i * 8;
            let place = (u16_at(cmap, at)?, u16_at(cmap, at + 2)?);
            let start = u32_at(cmap, at + 4)? as usize;
            (place == (3, 1) && u16_at(cmap, start)? == 4).then_some(start)
        })?;
        let table = cmap.get(sub..)?;
        let segments = usize::from(u16_at(table, 6)? / 2);
        let (ends, starts) = (14, 16 + segments * 2);
        let (deltas, offsets) = (starts + segments * 2, starts + segments * 4);
        let i = (0..segments).find(|i| u16_at(table, ends + i * 2).is_some_and(|e| e >= code))?;
        let first = u16_at(table, starts + i * 2)?;
        if code < first {
            return None;
        }
        let delta = u16_at(table, deltas + i * 2)?;
        let glyph = match u16_at(table, offsets + i * 2)? {
            0 => code.wrapping_add(delta),
            offset => {
                let at = offsets + i * 2 + usize::from(offset) + usize::from(code - first) * 2;
                match u16_at(table, at)? {
                    0 => 0,
                    glyph => glyph.wrapping_add(delta),
                }
            }
        };
        (glyph != 0 && glyph < self.glyphs).then_some(glyph)
    }

    /// Width of a glyph, in thousandths of the font size.
    pub(crate) fn width(&self, glyph: u16) -> f32 {
        let at = usize::from(glyph.min(self.metrics - 1)) * 4;
        let units = self.table(b"hmtx").and_then(|t| u16_at(t, at));
        f32::from(units.unwrap_or(0)) * 1000.0 / self.units
    }

    /// Box of the font, ascent, descent and slant, in thousandths of the font size.
    pub(crate) fn shape(&self) -> Option<([f32; 4], f32, f32, f32)> {
        let scale = 1000.0 / self.units;
        let head = self.table(b"head")?;
        let hhea = self.table(b"hhea")?;
        let mut bbox = [0.0; 4];
        for (i, side) in bbox.iter_mut().enumerate() {
            *side = f32::from(i16_at(head, 36 + i * 2)?) * scale;
        }
        let slant = self
            .table(b"post")
            .and_then(|t| u32_at(t, 4))
            .map_or(0.0, |v| v as i32 as f32 / 65_536.0);
        Some((
            bbox,
            f32::from(i16_at(hhea, 4)?) * scale,
            f32::from(i16_at(hhea, 6)?) * scale,
            slant,
        ))
    }

    fn outline(&self, glyph: u16) -> Option<&[u8]> {
        let loca = self.table(b"loca")?;
        let at = |i: usize| -> Option<usize> {
            if self.long_loca {
                u32_at(loca, i * 4).map(|v| v as usize)
            } else {
                u16_at(loca, i * 2).map(|v| usize::from(v) * 2)
            }
        };
        let i = usize::from(glyph);
        self.table(b"glyf")?.get(at(i)?..at(i + 1)?)
    }

    /// Glyphs an accented letter is made of.
    fn parts(&self, glyph: u16) -> Vec<u16> {
        let mut out = Vec::new();
        let Some(data) = self.outline(glyph) else {
            return out;
        };
        if i16_at(data, 0).is_none_or(|contours| contours >= 0) {
            return out;
        }
        let mut at = 10;
        while let (Some(flags), Some(part)) = (u16_at(data, at), u16_at(data, at + 2)) {
            out.push(part);
            at += 4 + if flags & 1 != 0 { 4 } else { 2 };
            at += match flags {
                f if f & 0x08 != 0 => 2,
                f if f & 0x40 != 0 => 4,
                f if f & 0x80 != 0 => 8,
                _ => 0,
            };
            if flags & 0x20 == 0 {
                break;
            }
        }
        out
    }

    /// The font with the outlines of these letters only.
    pub(crate) fn subset(&self, letters: &BTreeSet<char>) -> Option<Vec<u8>> {
        let map: BTreeMap<u16, u16> = letters
            .iter()
            .filter_map(|c| Some((*c as u32 as u16, self.glyph(*c)?)))
            .collect();
        let mut keep: BTreeSet<u16> = BTreeSet::from([0]);
        let mut pending: Vec<u16> = map.values().copied().collect();
        while let Some(glyph) = pending.pop() {
            if keep.insert(glyph) {
                pending.extend(self.parts(glyph));
            }
        }

        let (mut glyf, mut loca) = (Vec::new(), Vec::new());
        for glyph in 0..self.glyphs {
            loca.extend((glyf.len() as u32).to_be_bytes());
            if keep.contains(&glyph) {
                glyf.extend(self.outline(glyph)?);
                glyf.resize(glyf.len().next_multiple_of(4), 0);
            }
        }
        loca.extend((glyf.len() as u32).to_be_bytes());

        let mut head = self.table(b"head")?.to_vec();
        head.get_mut(8..12)?.fill(0);
        head.get_mut(50..52)?.copy_from_slice(&[0, 1]);

        let mut tables: BTreeMap<[u8; 4], Vec<u8>> = BTreeMap::from([
            (*b"cmap", character_map(&map)),
            (*b"glyf", glyf),
            (*b"head", head),
            (*b"loca", loca),
        ]);
        for tag in [b"cvt ", b"fpgm", b"hhea", b"hmtx", b"maxp", b"prep"] {
            if let Some(table) = self.table(tag) {
                tables.insert(*tag, table.to_vec());
            }
        }
        Some(assemble(&tables))
    }
}

/// Character map with one segment per letter.
fn character_map(map: &BTreeMap<u16, u16>) -> Vec<u8> {
    let segments: Vec<(u16, u16)> = map
        .iter()
        .map(|(code, glyph)| (*code, glyph.wrapping_sub(*code)))
        .chain([(0xFFFF, 1)])
        .collect();
    let count = segments.len() as u16;
    let power = 15 - count.leading_zeros() as u16;
    let mut out: Vec<u16> = vec![0, 1, 3, 1, 0, 12, 4, 16 + count * 8, 0];
    out.extend([count * 2, 2 << power, power, count * 2 - (2 << power)]);
    out.extend(segments.iter().map(|s| s.0));
    out.push(0);
    out.extend(segments.iter().map(|s| s.0));
    out.extend(segments.iter().map(|s| s.1));
    out.extend(segments.iter().map(|_| 0));
    out.into_iter().flat_map(u16::to_be_bytes).collect()
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

fn assemble(tables: &BTreeMap<[u8; 4], Vec<u8>>) -> Vec<u8> {
    let count = tables.len() as u16;
    let power = 15 - count.leading_zeros() as u16;
    let mut out: Vec<u8> = 0x0001_0000u32.to_be_bytes().to_vec();
    for v in [count, 16 << power, power, count * 16 - (16 << power)] {
        out.extend(v.to_be_bytes());
    }
    let mut start = 12 + tables.len() * 16;
    let mut head = 0;
    for (tag, table) in tables {
        if tag == b"head" {
            head = start;
        }
        out.extend(tag);
        for v in [checksum(table), start as u32, table.len() as u32] {
            out.extend(v.to_be_bytes());
        }
        start += table.len().next_multiple_of(4);
    }
    for table in tables.values() {
        out.extend(table);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let total = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
    out[head + 8..head + 12].copy_from_slice(&total.to_be_bytes());
    out
}
