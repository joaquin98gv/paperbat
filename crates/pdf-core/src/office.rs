//! Excel workbooks and PowerPoint presentations to PDF.
//!
//! Both are read directly from the file, without Office: what is drawn is the text, the tables,
//! the colours and the pictures. Charts and effects are left out.

use crate::paint::{Canvas, Color, Painter, TextStyle, wrap};
use crate::{PdfError, Result};
use roxmltree::{Document as Xml, Node};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

/// Larger parts are taken for an attack: a small file can hold a huge one.
const MAX_PART: u64 = 64 * 1024 * 1024;

struct Package(zip::ZipArchive<std::fs::File>);

impl Package {
    fn open(path: &Path) -> Result<Self> {
        let not_office =
            |_| PdfError::InvalidInput("The file is damaged or protected with a password".into());
        Ok(Self(
            zip::ZipArchive::new(std::fs::File::open(path)?).map_err(not_office)?,
        ))
    }

    fn bytes(&mut self, name: &str) -> Option<Vec<u8>> {
        let part = self.0.by_name(name.trim_start_matches('/')).ok()?;
        let mut bytes = Vec::new();
        part.take(MAX_PART + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= MAX_PART).then_some(bytes)
    }

    fn text(&mut self, name: &str) -> Option<String> {
        String::from_utf8(self.bytes(name)?).ok()
    }

    /// Targets of the relationships of a part, by id, with their type.
    fn relations(&mut self, part: &str) -> HashMap<String, (String, String)> {
        let (folder, file) = part.rsplit_once('/').unwrap_or(("", part));
        let Some(xml) = self.text(&format!("{folder}/_rels/{file}.rels")) else {
            return HashMap::new();
        };
        let Ok(xml) = Xml::parse(&xml) else {
            return HashMap::new();
        };
        xml.descendants()
            .filter(|n| n.has_tag_name_local("Relationship"))
            .filter(|n| n.attribute("TargetMode") != Some("External"))
            .filter_map(|n| {
                let kind = n.attribute("Type")?.rsplit('/').next()?.to_string();
                let target = resolve(folder, n.attribute("Target")?);
                Some((n.attribute("Id")?.to_string(), (kind, target)))
            })
            .collect()
    }

    fn related(&mut self, part: &str, kind: &str) -> Option<String> {
        self.relations(part)
            .into_values()
            .find(|(k, _)| k == kind)
            .map(|(_, target)| target)
    }
}

/// Path of `target` as seen from `folder`.
fn resolve(folder: &str, target: &str) -> String {
    if let Some(absolute) = target.strip_prefix('/') {
        return absolute.to_string();
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    for part in target.split('/') {
        match part {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            name => parts.push(name),
        }
    }
    parts.join("/")
}

/// Convert a Word, Excel or PowerPoint document, told apart by its extension.
pub fn office_to_pdf(input: &Path, output: &Path) -> Result<u32> {
    let extension = input.extension().unwrap_or_default().to_string_lossy();
    match extension.to_lowercase().as_str() {
        "docx" => crate::docx_to_pdf(input, output),
        "xlsx" | "xlsm" => xlsx_to_pdf(input, output),
        "pptx" | "ppsx" => pptx_to_pdf(input, output),
        "doc" | "xls" | "ppt" => Err(PdfError::InvalidInput(
            "Old Office files cannot be read: save it as .docx, .xlsx or .pptx".into(),
        )),
        _ => Err(PdfError::InvalidInput(
            "Only .docx, .xlsx and .pptx files can be converted".into(),
        )),
    }
}

/// Names are compared without their namespace, which differs between editions of the format.
trait Local<'a, 'i> {
    fn has_tag_name_local(&self, name: &str) -> bool;
    fn child(&self, name: &str) -> Option<Node<'a, 'i>>;
    fn all(&self, name: &str) -> Vec<Node<'a, 'i>>;
    /// Follow a chain of children.
    fn at(&self, path: &[&str]) -> Option<Node<'a, 'i>>;
    fn attr(&self, name: &str) -> Option<&'a str>;
    fn number(&self, name: &str) -> Option<f32>;
    fn flag(&self, name: &str) -> Option<bool>;
}

impl<'a, 'i> Local<'a, 'i> for Node<'a, 'i> {
    fn has_tag_name_local(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }

    fn child(&self, name: &str) -> Option<Node<'a, 'i>> {
        self.children().find(|n| n.has_tag_name_local(name))
    }

    fn all(&self, name: &str) -> Vec<Node<'a, 'i>> {
        self.children()
            .filter(|n| n.has_tag_name_local(name))
            .collect()
    }

    fn at(&self, path: &[&str]) -> Option<Node<'a, 'i>> {
        path.iter().try_fold(*self, |node, name| node.child(name))
    }

    fn attr(&self, name: &str) -> Option<&'a str> {
        self.attributes()
            .find(|a| a.name() == name)
            .map(|a| a.value())
    }

    fn number(&self, name: &str) -> Option<f32> {
        self.attr(name)?.parse().ok()
    }

    fn flag(&self, name: &str) -> Option<bool> {
        self.attr(name).map(|v| matches!(v, "1" | "true" | "on"))
    }
}

fn title_of(input: &Path) -> String {
    input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn hex_color(text: &str) -> Option<Color> {
    // Eight digits start with the transparency
    let hex = text.get(text.len().checked_sub(6)?..)?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some([value >> 16, value >> 8, value].map(|v| (v & 0xFF) as f32 / 255.0))
}

fn mix(color: Color, with: f32, amount: f32) -> Color {
    color.map(|c| c + (with - c) * amount.clamp(0.0, 1.0))
}

/// Colours of the theme by name: `dk1`, `lt1`, `accent1`…
fn theme_colors(package: &mut Package, part: Option<String>) -> HashMap<String, Color> {
    let Some(xml) = part.and_then(|p| package.text(&p)) else {
        return HashMap::new();
    };
    let Ok(xml) = Xml::parse(&xml) else {
        return HashMap::new();
    };
    let scheme = xml
        .descendants()
        .find(|n| n.has_tag_name_local("clrScheme"));
    scheme
        .iter()
        .flat_map(|s| s.children().filter(Node::is_element))
        .filter_map(|n| {
            let color = n.first_element_child()?;
            let hex = color.attr("lastClr").or_else(|| color.attr("val"))?;
            Some((n.tag_name().name().to_string(), hex_color(hex)?))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Excel
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default, PartialEq)]
enum Align {
    /// Numbers at the right, text at the left
    #[default]
    General,
    Left,
    Center,
    Right,
}

#[derive(Clone, Default)]
struct CellStyle {
    text: TextStyle,
    fill: Option<Color>,
    /// Left, right, top and bottom: width and colour
    borders: [Option<(f32, Color)>; 4],
    align: Align,
    /// 0 top, 0.5 middle, 1 bottom
    vertical: f32,
    wrap: bool,
    indent: f32,
    format: String,
}

struct Cell {
    text: String,
    is_number: bool,
    style: usize,
}

struct Sheet {
    name: String,
    cells: HashMap<(u32, u32), Cell>,
    widths: HashMap<u32, f32>,
    default_width: f32,
    heights: HashMap<u32, f32>,
    default_height: f32,
    /// First row, first column, last row, last column
    merges: Vec<[u32; 4]>,
    pictures: Vec<(Vec<u8>, Anchor)>,
    landscape: Option<bool>,
    paper: (f32, f32),
    margins: [f32; 4],
    grid: bool,
}

/// Place of a picture: column, offset, row, offset; and its other corner or its size.
struct Anchor {
    from: (u32, f32, u32, f32),
    to: Option<(u32, f32, u32, f32)>,
    size: (f32, f32),
}

/// Column and row of a reference such as `AB12`, counting from 0.
fn cell_position(reference: &str) -> Option<(u32, u32)> {
    let clean = reference.replace('$', "");
    let letters = clean.chars().take_while(char::is_ascii_alphabetic).count();
    let (letters, digits) = clean.split_at(letters);
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let col = letters.bytes().fold(0, |n, b| {
        n * 26 + u32::from(b.to_ascii_uppercase() - b'A' + 1)
    });
    let row: u32 = digits.parse().ok()?;
    Some((row.checked_sub(1)?, col - 1))
}

fn rich_text(node: &Node) -> String {
    let own = |n: &Node| n.child("t").and_then(|t| t.text().map(str::to_string));
    let mut text = own(node).unwrap_or_default();
    for run in node.all("r") {
        text.push_str(&own(&run).unwrap_or_default());
    }
    text
}

fn sheet_color(node: Option<Node>, theme: &HashMap<String, Color>) -> Option<Color> {
    const ORDER: [&str; 12] = [
        "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5",
        "accent6", "hlink", "folHlink",
    ];
    let node = node?;
    let base = if let Some(rgb) = node.attr("rgb") {
        hex_color(rgb)?
    } else if let Some(at) = node.number("theme") {
        *theme.get(*ORDER.get(at as usize)?)?
    } else {
        indexed_color(node.number("indexed")? as usize)?
    };
    Some(match node.number("tint").unwrap_or(0.0) {
        tint if tint > 0.0 => mix(base, 1.0, tint),
        tint => mix(base, 0.0, -tint),
    })
}

/// Colours of old workbooks, which are numbered.
fn indexed_color(index: usize) -> Option<Color> {
    const PALETTE: [u32; 56] = [
        0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000,
        0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366,
        0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00,
        0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99,
        0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900,
        0xFF6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366,
        0x333399, 0x333333,
    ];
    let at = if index >= 8 { index - 8 } else { index };
    hex_color(&format!("{:06X}", PALETTE.get(at)?))
}

fn read_styles(package: &mut Package, theme: &HashMap<String, Color>) -> Vec<CellStyle> {
    let xml = package.text("xl/styles.xml").unwrap_or_default();
    let Ok(xml) = Xml::parse(&xml) else {
        return vec![CellStyle::default()];
    };
    let root = xml.root_element();
    let list = |group: &str, item: &str| root.child(group).map(|g| g.all(item)).unwrap_or_default();

    let formats: HashMap<u32, String> = list("numFmts", "numFmt")
        .iter()
        .filter_map(|n| {
            Some((
                n.number("numFmtId")? as u32,
                n.attr("formatCode")?.to_string(),
            ))
        })
        .collect();
    let on = |n: &Node, name: &str| n.child(name).is_some_and(|c| c.flag("val").unwrap_or(true));
    let fonts: Vec<TextStyle> = list("fonts", "font")
        .iter()
        .map(|f| TextStyle {
            size: f.child("sz").and_then(|s| s.number("val")).unwrap_or(11.0),
            bold: on(f, "b"),
            italic: on(f, "i"),
            color: sheet_color(f.child("color"), theme).unwrap_or([0.0; 3]),
        })
        .collect();
    let fills: Vec<Option<Color>> = list("fills", "fill")
        .iter()
        .map(|f| {
            let pattern = f.child("patternFill")?;
            match pattern.attr("patternType") {
                Some("solid") => sheet_color(pattern.child("fgColor"), theme),
                Some("none") | None => None,
                // Dotted patterns look like a light tone of their colour
                Some(_) => sheet_color(pattern.child("fgColor"), theme)
                    .or(Some([0.5; 3]))
                    .map(|c| mix(c, 1.0, 0.75)),
            }
        })
        .collect();
    let borders: Vec<[Option<(f32, Color)>; 4]> = list("borders", "border")
        .iter()
        .map(|b| {
            ["left", "right", "top", "bottom"].map(|side| {
                let side = b.child(side)?;
                let width = match side.attr("style")? {
                    "none" => return None,
                    "hair" => 0.25,
                    "medium" | "mediumDashed" | "mediumDashDot" | "double" => 1.2,
                    "thick" => 2.0,
                    _ => 0.6,
                };
                Some((
                    width,
                    sheet_color(side.child("color"), theme).unwrap_or([0.0; 3]),
                ))
            })
        })
        .collect();
    let pick = |n: &Node, name: &str| n.number(name).map_or(0, |v| v as usize);
    let mut styles: Vec<CellStyle> = list("cellXfs", "xf")
        .iter()
        .map(|xf| {
            let id = pick(xf, "numFmtId") as u32;
            let align = xf.child("alignment");
            let of = |name: &str| align.and_then(|a| a.attr(name));
            CellStyle {
                text: fonts.get(pick(xf, "fontId")).copied().unwrap_or_default(),
                fill: fills.get(pick(xf, "fillId")).copied().flatten(),
                borders: borders
                    .get(pick(xf, "borderId"))
                    .copied()
                    .unwrap_or_default(),
                align: match of("horizontal") {
                    Some("left" | "justify" | "fill") => Align::Left,
                    Some("center" | "centerContinuous" | "distributed") => Align::Center,
                    Some("right") => Align::Right,
                    _ => Align::General,
                },
                vertical: match of("vertical") {
                    Some("top") => 0.0,
                    Some("center" | "distributed" | "justify") => 0.5,
                    _ => 1.0,
                },
                wrap: align.and_then(|a| a.flag("wrapText")).unwrap_or(false),
                indent: align.and_then(|a| a.number("indent")).unwrap_or(0.0) * 7.0,
                format: formats
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| builtin_format(id).to_string()),
            }
        })
        .collect();
    if styles.is_empty() {
        styles.push(CellStyle::default());
    }
    styles
}

fn builtin_format(id: u32) -> &'static str {
    match id {
        1 => "0",
        2 => "0.00",
        3 | 37 | 38 => "#,##0",
        4 | 39 | 40 => "#,##0.00",
        5..=8 => "$#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 | 48 => "0.00E+00",
        14 => "dd/mm/yyyy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "dd/mm/yyyy h:mm",
        41 | 42 => "#,##0",
        43 | 44 => "#,##0.00",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        _ => "General",
    }
}

/// A number as Excel shows it, with the separators used in Spanish.
fn format_number(value: f64, format: &str, date1904: bool) -> String {
    let sections = split_sections(format);
    let (section, value, negative) = match sections.len() {
        1 => (&sections[0], value.abs(), value < 0.0),
        _ if value < 0.0 => (&sections[1], value.abs(), false),
        3.. if value == 0.0 => (&sections[2], 0.0, false),
        _ => (&sections[0], value, false),
    };
    let sign = if negative { "-" } else { "" };
    if section.trim().is_empty() && sections.len() > 1 {
        return String::new();
    }
    if section.eq_ignore_ascii_case("general") || section.trim().is_empty() || section == "@" {
        return format!("{sign}{}", general_number(value));
    }
    let tokens = format_tokens(section);
    if tokens
        .iter()
        .any(|t| matches!(t, Token::Code(c) if "ymdhs".contains(c.to_ascii_lowercase())))
    {
        return format_date(if negative { -value } else { value }, &tokens, date1904);
    }
    format!("{sign}{}", format_quantity(value, &tokens))
}

fn general_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{value:.0}");
    }
    if value != 0.0 && !(1e-9..1e15).contains(&value.abs()) {
        return format!("{value:.5E}").replace('.', ",");
    }
    // Excel shows up to eleven characters
    let whole = value.abs().log10().max(0.0) as usize + 1;
    let text = format!("{value:.*}", 10usize.saturating_sub(whole).max(1));
    text.trim_end_matches('0')
        .trim_end_matches('.')
        .replace('.', ",")
}

fn split_sections(format: &str) -> Vec<String> {
    let mut sections = vec![String::new()];
    let (mut quoted, mut escaped) = (false, false);
    for c in format.chars() {
        if c == '"' && !escaped {
            quoted = !quoted;
        }
        if c == ';' && !quoted && !escaped {
            sections.push(String::new());
        } else if let Some(last) = sections.last_mut() {
            last.push(c);
        }
        escaped = c == '\\' && !escaped;
    }
    sections
}

#[derive(Debug, PartialEq)]
enum Token {
    /// Shown as it is
    Text(String),
    /// A letter or digit with a meaning
    Code(char),
    /// Hours, minutes or seconds in total, such as `[h]`
    Elapsed(char),
    AmPm,
}

fn format_tokens(section: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = section.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '"' => {
                let end = chars[i + 1..].iter().position(|c| *c == '"');
                let end = end.map_or(chars.len(), |e| i + 1 + e);
                tokens.push(Token::Text(chars[i + 1..end].iter().collect()));
                i = end;
            }
            '\\' => {
                i += 1;
                if let Some(c) = chars.get(i) {
                    tokens.push(Token::Text(c.to_string()));
                }
            }
            // Space as wide as a letter
            '_' => {
                tokens.push(Token::Text(" ".into()));
                i += 1;
            }
            // Letter repeated to fill the cell
            '*' => i += 1,
            '[' => {
                let end = chars[i..].iter().position(|c| *c == ']');
                let end = end.map_or(chars.len() - 1, |e| i + e);
                let inside: String = chars[i + 1..end].iter().collect();
                let first = inside.chars().next().unwrap_or(' ').to_ascii_lowercase();
                if "hms".contains(first) && inside.chars().all(|c| c.to_ascii_lowercase() == first)
                {
                    tokens.push(Token::Elapsed(first));
                } else if let Some(currency) = inside.strip_prefix('$') {
                    let symbol = currency.split('-').next().unwrap_or_default();
                    tokens.push(Token::Text(symbol.to_string()));
                }
                i = end;
            }
            'A' | 'a'
                if chars[i..]
                    .iter()
                    .take(5)
                    .collect::<String>()
                    .eq_ignore_ascii_case("am/pm") =>
            {
                tokens.push(Token::AmPm);
                i += 4;
            }
            c @ ('0' | '#' | '?' | '.' | ',' | '%' | 'E' | 'e' | 'y' | 'Y' | 'm' | 'M' | 'd'
            | 'D' | 'h' | 'H' | 's' | 'S') => tokens.push(Token::Code(c)),
            c => tokens.push(Token::Text(c.to_string())),
        }
        i += 1;
    }
    tokens
}

fn format_quantity(mut value: f64, tokens: &[Token]) -> String {
    let is_digit = |t: &Token| matches!(t, Token::Code('0' | '#' | '?'));
    let first = tokens.iter().position(is_digit);
    let last = tokens.iter().rposition(is_digit);
    let (Some(first), Some(last)) = (first, last) else {
        let text = |t: &Token| match t {
            Token::Text(t) => t.clone(),
            _ => String::new(),
        };
        return tokens.iter().map(text).collect();
    };
    let percent = tokens.iter().filter(|t| **t == Token::Code('%')).count();
    value *= 100f64.powi(percent as i32);
    let scientific = tokens
        .iter()
        .position(|t| matches!(t, Token::Code('E' | 'e')));
    let mantissa_end = scientific.map_or(last, |e| e.saturating_sub(1).max(first));
    let point = tokens[first..=mantissa_end]
        .iter()
        .position(|t| *t == Token::Code('.'))
        .map(|p| p + first);
    let whole = &tokens[first..point.unwrap_or(mantissa_end + 1)];
    let part = point.map_or(&[][..], |p| &tokens[p + 1..=mantissa_end]);
    let count =
        |list: &[Token], wanted: char| list.iter().filter(|t| **t == Token::Code(wanted)).count();
    let decimals = part.iter().filter(|t| is_digit(t)).count();
    let fixed = count(part, '0');
    // Commas after the last digit divide by a thousand each
    let trailing = tokens[last + 1..]
        .iter()
        .take_while(|t| **t == Token::Code(','))
        .count();
    value /= 1000f64.powi(trailing as i32);
    let mut exponent = 0;
    if scientific.is_some() && value != 0.0 {
        exponent = value.abs().log10().floor() as i32;
        value /= 10f64.powi(exponent);
    }
    let grouped = whole.contains(&Token::Code(','));

    let digits = format!("{value:.decimals$}");
    let (int, dec) = digits.split_once('.').unwrap_or((&digits, ""));
    let mut int = int.to_string();
    let minimum = count(whole, '0');
    if int == "0" && minimum == 0 && decimals > 0 {
        int.clear();
    }
    while int.len() < minimum {
        int.insert(0, '0');
    }
    if grouped {
        let mut out = String::new();
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i).is_multiple_of(3) {
                out.push('.');
            }
            out.push(c);
        }
        int = out;
    }
    let mut dec = dec.to_string();
    while dec.len() > fixed && dec.ends_with('0') {
        dec.pop();
    }
    let mut number = int;
    if point.is_some() && (!dec.is_empty() || fixed > 0) {
        number.push(',');
        number.push_str(&dec);
    }
    if scientific.is_some() {
        let sign = if exponent < 0 { '-' } else { '+' };
        number.push_str(&format!("E{sign}{:02}", exponent.abs()));
    }

    let mut out = String::new();
    let around = |t: &Token| match t {
        Token::Text(t) => t.clone(),
        Token::Code('%') => "%".to_string(),
        _ => String::new(),
    };
    out.extend(tokens[..first].iter().map(around));
    out.push_str(&number);
    out.extend(tokens[last + 1..].iter().map(around));
    out
}

const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];
const DAYS: [&str; 7] = [
    "domingo",
    "lunes",
    "martes",
    "miércoles",
    "jueves",
    "viernes",
    "sábado",
];

fn format_date(value: f64, tokens: &[Token], date1904: bool) -> String {
    if value < 0.0 {
        return "#".repeat(8);
    }
    // To the second, so that 11:59:59.9999 is midday
    let total = (value * 86_400.0).round() as i64;
    let (mut day, secs) = (total / 86_400, total % 86_400);
    if date1904 {
        day += 1462;
    }
    // Excel believes that 1900 was a leap year
    let since_1970 = if day < 61 { day - 25_568 } else { day - 25_569 };
    let (y, mo, d) = crate::annots::civil_date(since_1970);
    let weekday = (since_1970 + 4).rem_euclid(7) as usize;
    let (h, mi, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    let half_day = tokens.contains(&Token::AmPm);

    let mut out = String::new();
    let mut i = 0;
    let mut after_hour = false;
    while i < tokens.len() {
        let code = match &tokens[i] {
            Token::Text(text) => {
                out.push_str(text);
                i += 1;
                continue;
            }
            Token::AmPm => {
                out.push_str(if h < 12 { "a. m." } else { "p. m." });
                i += 1;
                continue;
            }
            Token::Elapsed(unit) => {
                let amount = match unit {
                    'h' => total / 3600,
                    'm' => total / 60,
                    _ => total,
                };
                out.push_str(&amount.to_string());
                after_hour = *unit == 'h';
                i += 1;
                continue;
            }
            Token::Code(c) => c.to_ascii_lowercase(),
        };
        let same = |t: &Token| matches!(t, Token::Code(c) if c.to_ascii_lowercase() == code);
        let count = tokens[i..].iter().take_while(|t| same(t)).count();
        i += count;
        let two = |v: i64| {
            if count == 1 {
                v.to_string()
            } else {
                format!("{v:02}")
            }
        };
        match code {
            'y' if count <= 2 => out.push_str(&format!("{:02}", y % 100)),
            'y' => out.push_str(&y.to_string()),
            'm' => {
                let before_seconds = tokens[i..]
                    .iter()
                    .find_map(|t| match t {
                        Token::Code(c) if c.is_ascii_alphabetic() => {
                            Some(c.eq_ignore_ascii_case(&'s'))
                        }
                        Token::Elapsed(c) => Some(*c == 's'),
                        _ => None,
                    })
                    .unwrap_or(false);
                let month = MONTHS[(mo as usize - 1).min(11)];
                match count {
                    1 | 2 if after_hour || before_seconds => out.push_str(&two(mi)),
                    1 | 2 => out.push_str(&two(i64::from(mo))),
                    3 => out.push_str(&month[..3]),
                    4 => out.push_str(month),
                    _ => out.push_str(&month[..1].to_uppercase()),
                }
            }
            'd' => match count {
                1 | 2 => out.push_str(&two(i64::from(d))),
                3 => out.extend(DAYS[weekday].chars().take(3)),
                _ => out.push_str(DAYS[weekday]),
            },
            'h' => {
                let shown = if half_day { (h + 11) % 12 + 1 } else { h };
                out.push_str(&two(shown));
            }
            's' => out.push_str(&two(s)),
            '.' | ',' | '%' => out.push(code),
            _ => {}
        }
        if code.is_ascii_alphabetic() {
            after_hour = code == 'h';
        }
    }
    out
}

fn paper_size(id: u32) -> (f32, f32) {
    match id {
        1 | 2 => (612.0, 792.0), // Letter
        5 => (612.0, 1008.0),    // Legal
        8 => (841.9, 1190.6),    // A3
        11 => (419.5, 595.3),    // A5
        13 => (515.9, 728.5),    // B5
        _ => (595.3, 841.9),     // A4
    }
}

fn read_workbook(package: &mut Package) -> Result<(Vec<Sheet>, Vec<CellStyle>)> {
    let wrong = || PdfError::InvalidInput("This is not an Excel workbook (.xlsx)".into());
    let book = package.text("xl/workbook.xml").ok_or_else(wrong)?;
    let book = Xml::parse(&book).map_err(|_| wrong())?;
    let root = book.root_element();
    let date1904 = root
        .child("workbookPr")
        .and_then(|p| p.flag("date1904"))
        .unwrap_or(false);
    let relations = package.relations("xl/workbook.xml");
    let theme_part = package.related("xl/workbook.xml", "theme");
    let theme = theme_colors(package, theme_part);
    let styles = read_styles(package, &theme);
    let shared: Vec<String> = package
        .text("xl/sharedStrings.xml")
        .and_then(|xml| {
            let xml = Xml::parse(&xml).ok()?;
            Some(xml.root_element().all("si").iter().map(rich_text).collect())
        })
        .unwrap_or_default();

    let mut sheets = Vec::new();
    for node in root
        .child("sheets")
        .map(|s| s.all("sheet"))
        .unwrap_or_default()
    {
        if matches!(node.attr("state"), Some("hidden" | "veryHidden")) {
            continue;
        }
        let Some((_, part)) = node.attr("id").and_then(|id| relations.get(id)) else {
            continue;
        };
        let name = node.attr("name").unwrap_or_default().to_string();
        // Sheets that only hold a chart have another kind of part
        if let Some(sheet) = read_sheet(package, part, name, &shared, &styles, date1904) {
            sheets.push(sheet);
        }
    }
    Ok((sheets, styles))
}

fn read_sheet(
    package: &mut Package,
    part: &str,
    name: String,
    shared: &[String],
    styles: &[CellStyle],
    date1904: bool,
) -> Option<Sheet> {
    let text = package.text(part)?;
    let xml = Xml::parse(&text).ok()?;
    let root = xml.root_element();
    let data = root.child("sheetData")?;
    let format = root.child("sheetFormatPr");
    // Excel measures columns in digits of 7 pixels, plus the margin of the cell
    let to_points = |digits: f32| ((digits * 7.0 + 5.0) * 0.75).max(0.0);
    let base = format.and_then(|f| f.number("defaultColWidth"));
    let mut widths = HashMap::new();
    for col in root.child("cols").map(|c| c.all("col")).unwrap_or_default() {
        let (Some(min), Some(max)) = (col.number("min"), col.number("max")) else {
            continue;
        };
        let hidden = col.flag("hidden").unwrap_or(false);
        let width = match col.number("width") {
            _ if hidden => 0.0,
            // This width already includes the margin
            Some(width) => width * 7.0 * 0.75,
            None => continue,
        };
        for at in min as u32..=(max as u32).min(min as u32 + 1000) {
            widths.insert(at.saturating_sub(1), width);
        }
    }

    let mut cells = HashMap::new();
    let mut heights = HashMap::new();
    let mut next_row = 0;
    for row in data.all("row") {
        let at = row
            .number("r")
            .map_or(next_row, |r| (r as u32).saturating_sub(1));
        next_row = at + 1;
        if row.flag("hidden").unwrap_or(false) {
            heights.insert(at, 0.0);
            continue;
        }
        if let Some(height) = row.number("ht") {
            heights.insert(at, height);
        }
        let mut next_col = 0;
        for cell in row.all("c") {
            let col = cell
                .attr("r")
                .and_then(cell_position)
                .map_or(next_col, |(_, col)| col);
            next_col = col + 1;
            let style = cell
                .number("s")
                .map_or(0, |s| s as usize)
                .min(styles.len() - 1);
            let value = cell.child("v").and_then(|v| v.text()).unwrap_or_default();
            let mut is_number = false;
            let text = match cell.attr("t") {
                Some("s") => value
                    .parse::<usize>()
                    .ok()
                    .and_then(|at| shared.get(at).cloned())
                    .unwrap_or_default(),
                Some("inlineStr") => cell.child("is").map(|n| rich_text(&n)).unwrap_or_default(),
                Some("b") => if value == "1" { "VERDADERO" } else { "FALSO" }.to_string(),
                Some("str" | "e" | "d") => value.to_string(),
                _ => match value.parse::<f64>() {
                    Ok(number) => {
                        is_number = true;
                        format_number(number, &styles[style].format, date1904)
                    }
                    Err(_) => value.to_string(),
                },
            };
            cells.insert(
                (at, col),
                Cell {
                    text,
                    is_number,
                    style,
                },
            );
        }
    }

    let merges = root
        .child("mergeCells")
        .map(|m| m.all("mergeCell"))
        .unwrap_or_default()
        .iter()
        .filter_map(|m| {
            let (from, to) = m.attr("ref")?.split_once(':')?;
            let ((r0, c0), (r1, c1)) = (cell_position(from)?, cell_position(to)?);
            Some([r0, c0, r1, c1])
        })
        .collect();
    let setup = root.child("pageSetup");
    let margin = |side: &str, default: f32| {
        root.child("pageMargins")
            .and_then(|m| m.number(side))
            .unwrap_or(default)
            .clamp(0.2, 2.0)
            * 72.0
    };
    let sheet = Sheet {
        name,
        cells,
        widths,
        default_width: base.map_or_else(|| to_points(8.43), |w| w * 7.0 * 0.75),
        heights,
        default_height: format
            .and_then(|f| f.number("defaultRowHeight"))
            .unwrap_or(15.0),
        merges,
        pictures: read_pictures(package, part),
        landscape: setup
            .and_then(|s| s.attr("orientation"))
            .filter(|o| *o != "default")
            .map(|o| o == "landscape"),
        paper: paper_size(
            setup
                .and_then(|s| s.number("paperSize"))
                .map_or(9, |p| p as u32),
        ),
        margins: [
            margin("left", 0.7),
            margin("top", 0.75),
            margin("right", 0.7),
            margin("bottom", 0.75),
        ],
        grid: root
            .child("printOptions")
            .and_then(|p| p.flag("gridLines"))
            .unwrap_or(false),
    };
    Some(sheet)
}

const EMU: f32 = 12_700.0;

fn read_pictures(package: &mut Package, sheet: &str) -> Vec<(Vec<u8>, Anchor)> {
    let Some(part) = package.related(sheet, "drawing") else {
        return Vec::new();
    };
    let relations = package.relations(&part);
    let Some(text) = package.text(&part) else {
        return Vec::new();
    };
    let Ok(xml) = Xml::parse(&text) else {
        return Vec::new();
    };
    let place = |node: Option<Node>| -> Option<(u32, f32, u32, f32)> {
        let node = node?;
        let value = |name: &str| node.child(name)?.text()?.trim().parse::<f32>().ok();
        Some((
            value("col")? as u32,
            value("colOff").unwrap_or(0.0) / EMU,
            value("row")? as u32,
            value("rowOff").unwrap_or(0.0) / EMU,
        ))
    };
    let mut pictures = Vec::new();
    for anchor in xml.root_element().children().filter(Node::is_element) {
        let Some(blip) = anchor.descendants().find(|n| n.has_tag_name_local("blip")) else {
            continue;
        };
        let Some(from) = place(anchor.child("from")) else {
            continue;
        };
        let bytes = blip
            .attr("embed")
            .and_then(|id| relations.get(id))
            .and_then(|(_, target)| package.bytes(target));
        let Some(bytes) = bytes else {
            continue;
        };
        let size = anchor.child("ext").map_or((0.0, 0.0), |e| {
            (
                e.number("cx").unwrap_or(0.0) / EMU,
                e.number("cy").unwrap_or(0.0) / EMU,
            )
        });
        let to = place(anchor.child("to"));
        pictures.push((bytes, Anchor { from, to, size }));
    }
    pictures
}

/// Convert an Excel workbook: each visible sheet starts a page, and its columns are made to fit.
pub fn xlsx_to_pdf(input: &Path, output: &Path) -> Result<u32> {
    let mut package = Package::open(input)?;
    let (sheets, styles) = read_workbook(&mut package)?;
    let mut painter = Painter::new();
    let mut empty = true;
    for sheet in &sheets {
        empty &= !draw_sheet(&mut painter, sheet, &styles);
    }
    if empty {
        return Err(PdfError::InvalidInput(
            "The workbook has nothing to convert".into(),
        ));
    }
    painter.finish(&title_of(input), output)
}

const CELL_PAD: f32 = 2.5;

/// More than this is a formatted but empty area, not a table.
const MAX_ROWS: u32 = 100_000;
const MAX_COLS: u32 = 1_000;

fn draw_sheet(painter: &mut Painter, sheet: &Sheet, styles: &[CellStyle]) -> bool {
    // Only what has something to show counts
    let shows = |cell: &Cell| {
        let s = &styles[cell.style];
        !cell.text.trim().is_empty() || s.fill.is_some() || s.borders.iter().any(Option::is_some)
    };
    let used = sheet
        .cells
        .iter()
        .filter(|(_, c)| shows(c))
        .map(|(at, _)| *at);
    let (mut rows, mut cols) = used.fold((0, 0), |(r, c), (row, col)| {
        (r.max(row + 1), c.max(col + 1))
    });
    for [r0, c0, r1, c1] in &sheet.merges {
        if sheet.cells.get(&(*r0, *c0)).is_some_and(shows) {
            rows = rows.max(r1 + 1);
            cols = cols.max(c1 + 1);
        }
    }
    for (_, anchor) in &sheet.pictures {
        let (col, _, row, _) = anchor.to.unwrap_or(anchor.from);
        rows = rows.max(row + 1);
        cols = cols.max(col + 1);
    }
    let (rows, mut cols) = (rows.min(MAX_ROWS), cols.min(MAX_COLS));
    if rows == 0 || cols == 0 {
        return false;
    }
    // Long texts go on over the columns after the last one
    let width_of = |c: u32| sheet.widths.get(&c).copied().unwrap_or(sheet.default_width);
    for ((row, col), cell) in &sheet.cells {
        let style = &styles[cell.style];
        let spreads = matches!(style.align, Align::General | Align::Left)
            && !cell.is_number
            && !style.wrap
            && *row < rows
            && !cell.text.is_empty();
        if !spreads || sheet.merges.iter().any(|m| (m[0], m[1]) == (*row, *col)) {
            continue;
        }
        let mut missing = style.text.width(&cell.text) + CELL_PAD * 2.0 + style.indent;
        let mut at = *col;
        while missing > 0.0 && at < MAX_COLS {
            let next = sheet.cells.get(&(*row, at));
            if at > *col && next.is_some_and(|c| !c.text.is_empty()) {
                break;
            }
            missing -= width_of(at);
            at += 1;
        }
        // Not to shrink the whole sheet because of one endless text
        cols = cols.max(at.min(*col + 12));
    }

    let edges = |count: u32, size: &dyn Fn(u32) -> f32| {
        let mut edges = vec![0.0];
        let mut at = 0.0;
        for i in 0..count {
            at += size(i);
            edges.push(at);
        }
        edges
    };
    let xs = edges(cols, &width_of);
    // Rows without a height of their own grow with their text, as in Excel
    let mut grown: HashMap<u32, f32> = HashMap::new();
    let merged: HashMap<(u32, u32), [u32; 4]> =
        sheet.merges.iter().map(|m| ((m[0], m[1]), *m)).collect();
    for ((row, col), cell) in &sheet.cells {
        if *col >= cols || cell.text.is_empty() || sheet.heights.contains_key(row) {
            continue;
        }
        let style = &styles[cell.style];
        let height = if style.wrap && !merged.contains_key(&(*row, *col)) {
            let width = xs[*col as usize + 1] - xs[*col as usize] - CELL_PAD * 2.0;
            wrap(&cell.text, &style.text, width).len() as f32 * style.text.size * 1.25 + 2.0
        } else {
            style.text.size * 1.25 + 1.5
        };
        let own = grown.entry(*row).or_insert(0.0);
        *own = own.max(height);
    }
    let ys = edges(rows, &|r| match sheet.heights.get(&r) {
        Some(height) => *height,
        None => grown
            .get(&r)
            .copied()
            .unwrap_or(0.0)
            .max(sheet.default_height),
    });

    let total = xs[cols as usize];
    let (short, long) = sheet.paper;
    let [left, top, right, bottom] = sheet.margins;
    let landscape = sheet
        .landscape
        .unwrap_or(total > (short - left - right) * 1.15);
    let (page_w, page_h) = if landscape {
        (long, short)
    } else {
        (short, long)
    };
    let room_w = page_w - left - right;
    let room_h = page_h - top - bottom;
    // Smaller than this cannot be read: the columns go on in more pages
    let scale = (room_w / total).clamp(0.42, 1.0);

    let breaks = |edges: &[f32], room: f32| {
        let mut breaks = vec![0usize];
        for i in 1..edges.len() {
            let start = *breaks.last().unwrap_or(&0);
            if edges[i] - edges[start] > room + 0.5 && i - 1 > start {
                breaks.push(i - 1);
            }
        }
        breaks.push(edges.len() - 1);
        breaks
    };
    let col_breaks = breaks(&xs, room_w / scale);
    let row_breaks = breaks(&ys, room_h / scale);
    let mut by_row: Vec<(&(u32, u32), &Cell)> = sheet
        .cells
        .iter()
        .filter(|((r, c), _)| *r < rows && *c < cols)
        .collect();
    by_row.sort_by_key(|(at, _)| **at);
    let covered = |row: u32, col: u32| {
        sheet.merges.iter().any(|m| {
            (m[0]..=m[2]).contains(&row)
                && (m[1]..=m[3]).contains(&col)
                && (m[0], m[1]) != (row, col)
        })
    };
    // Looking for the merge of each cell is slow in large sheets
    let covered: std::collections::HashSet<(u32, u32)> = if sheet.merges.is_empty() {
        Default::default()
    } else {
        by_row
            .iter()
            .map(|(at, _)| **at)
            .filter(|(r, c)| covered(*r, *c))
            .collect()
    };

    for rows in row_breaks.windows(2) {
        for cols in col_breaks.windows(2) {
            let mut page = Canvas::new(page_w, page_h);
            let to_x = |x: f32| left + (x - xs[cols[0]]) * scale;
            let to_y = |y: f32| top + (y - ys[rows[0]]) * scale;
            let area_w = (xs[cols[1]] - xs[cols[0]]) * scale;
            let area_h = (ys[rows[1]] - ys[rows[0]]) * scale;
            let place = |row: u32, col: u32| {
                let [r0, c0, r1, c1] = merged
                    .get(&(row, col))
                    .copied()
                    .unwrap_or([row, col, row, col]);
                let r1 = (r1 as usize + 1).min(ys.len() - 1);
                let c1 = (c1 as usize + 1).min(xs.len() - 1);
                let (x, y) = (to_x(xs[c0 as usize]), to_y(ys[r0 as usize]));
                [x, y, to_x(xs[c1]) - x, to_y(ys[r1]) - y]
            };
            let start = by_row.partition_point(|((r, _), _)| (*r as usize) < rows[0]);
            let end = by_row.partition_point(|((r, _), _)| (*r as usize) < rows[1]);
            let on_page = |row: u32, col: u32| {
                let reach = merged.get(&(row, col)).map_or(col, |m| m[3]) as usize;
                reach >= cols[0] && (col as usize) < cols[1]
            };
            let here = &by_row[start..end];

            page.save();
            page.clip(left - 1.0, top - 1.0, area_w + 2.0, area_h + 2.0);
            for ((row, col), cell) in here {
                if let Some(fill) = styles[cell.style].fill
                    && on_page(*row, *col)
                    && !covered.contains(&(*row, *col))
                {
                    let [x, y, w, h] = place(*row, *col);
                    page.fill_rect(x, y, w, h, fill);
                }
            }
            if sheet.grid {
                let color = [0.8; 3];
                for x in &xs[cols[0]..=cols[1]] {
                    page.line((to_x(*x), top), (to_x(*x), top + area_h), 0.3, color);
                }
                for y in &ys[rows[0]..=rows[1]] {
                    page.line((left, to_y(*y)), (left + area_w, to_y(*y)), 0.3, color);
                }
            }
            for ((row, col), cell) in here {
                if !on_page(*row, *col) || covered.contains(&(*row, *col)) {
                    continue;
                }
                let area = place(*row, *col);
                // Text of a cell goes on over the empty ones at its side
                let mut free = [area[0], area[0] + area[2]];
                let is_free = |c: u32| {
                    sheet
                        .cells
                        .get(&(*row, c))
                        .is_none_or(|c| c.text.is_empty())
                        && !covered.contains(&(*row, c))
                };
                if !merged.contains_key(&(*row, *col)) {
                    let mut c = col + 1;
                    while (c as usize) < cols[1] && is_free(c) && c < col + 60 {
                        free[1] = to_x(xs[c as usize + 1]);
                        c += 1;
                    }
                    let mut c = *col;
                    while c as usize > cols[0] && is_free(c - 1) && col - c < 60 {
                        c -= 1;
                        free[0] = to_x(xs[c as usize]);
                    }
                }
                draw_cell(&mut page, cell, &styles[cell.style], area, free, scale);
            }
            // Borders go last, over the colour of the neighbours
            for ((row, col), cell) in here {
                if !(cols[0]..cols[1]).contains(&(*col as usize)) {
                    continue;
                }
                let (x0, x1) = (to_x(xs[*col as usize]), to_x(xs[*col as usize + 1]));
                let (y0, y1) = (to_y(ys[*row as usize]), to_y(ys[*row as usize + 1]));
                let sides = [
                    ((x0, y0), (x0, y1)),
                    ((x1, y0), (x1, y1)),
                    ((x0, y0), (x1, y0)),
                    ((x0, y1), (x1, y1)),
                ];
                for (border, (from, to)) in styles[cell.style].borders.iter().zip(sides) {
                    if let Some((width, color)) = border {
                        page.line(from, to, (width * scale).max(0.25), *color);
                    }
                }
            }
            for (bytes, anchor) in &sheet.pictures {
                let corner = |(col, dx, row, dy): (u32, f32, u32, f32)| {
                    let x = xs[(col as usize).min(xs.len() - 1)] + dx;
                    let y = ys[(row as usize).min(ys.len() - 1)] + dy;
                    (to_x(x), to_y(y))
                };
                let (x, y) = corner(anchor.from);
                let (x1, y1) = anchor.to.map_or_else(
                    || (x + anchor.size.0 * scale, y + anchor.size.1 * scale),
                    corner,
                );
                let on_page = x < left + area_w && x1 > left && y < top + area_h && y1 > top;
                if on_page && x1 > x && y1 > y {
                    page.image(painter, bytes, [x, y, x1 - x, y1 - y], [0.0; 4]);
                }
            }
            page.restore();
            let foot = TextStyle {
                size: 7.5,
                color: [0.45; 3],
                ..TextStyle::default()
            };
            page.text(left, page_h - bottom.min(40.0) * 0.5, &sheet.name, &foot);
            painter.add_page(page);
        }
    }
    true
}

fn draw_cell(
    page: &mut Canvas,
    cell: &Cell,
    style: &CellStyle,
    [x, y, w, h]: [f32; 4],
    free: [f32; 2],
    scale: f32,
) {
    if cell.text.trim().is_empty() || w <= 0.5 || h <= 0.5 {
        return;
    }
    let mut text = style.text;
    text.size *= scale;
    let pad = CELL_PAD * scale;
    let lines = if style.wrap {
        wrap(&cell.text, &text, w - pad * 2.0)
    } else {
        vec![cell.text.replace(['\n', '\r'], " ")]
    };
    let align = match style.align {
        Align::General if cell.is_number => Align::Right,
        Align::General => Align::Left,
        other => other,
    };
    let widest = lines.iter().map(|l| text.width(l)).fold(0.0, f32::max);
    let mut clip = [x, x + w];
    if widest > w - pad * 2.0 {
        if cell.is_number {
            // A cut number would be read as another one
            text.size *= ((w - pad) / widest).max(0.3);
        } else if !style.wrap {
            clip = match align {
                Align::Right => [free[0], x + w],
                Align::Center => free,
                _ => [x, free[1]],
            };
        }
    }
    let leading = text.size * 1.22;
    let block = leading * lines.len() as f32;
    let first = y + (h - block) * if block > h { 0.0 } else { style.vertical };
    page.save();
    page.clip(clip[0], y, clip[1] - clip[0], h);
    for (i, line) in lines.iter().enumerate() {
        let width = text.width(line);
        let at = match align {
            Align::Right => x + w - pad - style.indent * scale - width,
            Align::Center => x + (w - width) / 2.0,
            _ => x + pad + style.indent * scale,
        };
        page.text(
            at,
            first + leading * i as f32 + text.size * 0.95,
            line,
            &text,
        );
    }
    page.restore();
}

// ---------------------------------------------------------------------------
// PowerPoint
// ---------------------------------------------------------------------------

/// Position on the slide after the groups that hold the shape.
#[derive(Clone, Copy)]
struct Group {
    scale: (f32, f32),
    offset: (f32, f32),
}

impl Group {
    const NONE: Self = Self {
        scale: (1.0, 1.0),
        offset: (0.0, 0.0),
    };

    fn inside(self, xfrm: Option<Node>) -> Self {
        let Some(xfrm) = xfrm else {
            return self;
        };
        let pair = |name: &str, a: &str, b: &str| {
            let node = xfrm.child(name)?;
            Some((node.number(a)? / EMU, node.number(b)? / EMU))
        };
        let (Some(off), Some(ext), Some(ch_off), Some(ch_ext)) = (
            pair("off", "x", "y"),
            pair("ext", "cx", "cy"),
            pair("chOff", "x", "y"),
            pair("chExt", "cx", "cy"),
        ) else {
            return self;
        };
        let ratio = |a: f32, b: f32| if b.abs() < 0.001 { 1.0 } else { a / b };
        let own = (ratio(ext.0, ch_ext.0), ratio(ext.1, ch_ext.1));
        Self {
            scale: (self.scale.0 * own.0, self.scale.1 * own.1),
            offset: (
                self.offset.0 + (off.0 - ch_off.0 * own.0) * self.scale.0,
                self.offset.1 + (off.1 - ch_off.1 * own.1) * self.scale.1,
            ),
        }
    }
}

#[derive(Clone, Copy)]
struct Frame {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    /// Degrees clockwise
    turn: f32,
    flip: bool,
}

fn frame_of(xfrm: Option<Node>, group: Group) -> Option<Frame> {
    let xfrm = xfrm?;
    let (off, ext) = (xfrm.child("off")?, xfrm.child("ext")?);
    Some(Frame {
        x: off.number("x")? / EMU * group.scale.0 + group.offset.0,
        y: off.number("y")? / EMU * group.scale.1 + group.offset.1,
        w: ext.number("cx")? / EMU * group.scale.0,
        h: ext.number("cy")? / EMU * group.scale.1,
        turn: xfrm.number("rot").unwrap_or(0.0) / 60_000.0,
        flip: xfrm.flag("flipV").unwrap_or(false) != xfrm.flag("flipH").unwrap_or(false),
    })
}

/// A slide, layout or master, with what it links to.
struct Part {
    xml: String,
    relations: HashMap<String, (String, String)>,
}

impl Part {
    fn read(package: &mut Package, name: &str) -> Option<Self> {
        Some(Self {
            xml: package.text(name)?,
            relations: package.relations(name),
        })
    }

    fn linked(&self, kind: &str) -> Option<String> {
        self.relations
            .values()
            .find(|(k, _)| k == kind)
            .map(|(_, target)| target.clone())
    }
}

/// What is needed to draw the shapes of a slide.
struct Slide<'a, 'i> {
    colors: &'a HashMap<String, Color>,
    layout: Option<Node<'a, 'i>>,
    master: Option<Node<'a, 'i>>,
    number: usize,
}

fn drawing_color(node: Option<Node>, colors: &HashMap<String, Color>) -> Option<Color> {
    let node = node?.children().find(|n| {
        n.is_element()
            && matches!(
                n.tag_name().name(),
                "srgbClr" | "schemeClr" | "sysClr" | "prstClr" | "scrgbClr"
            )
    })?;
    let value = node.attr("val").unwrap_or_default();
    let mut color = match node.tag_name().name() {
        "schemeClr" => {
            // Names used in text and backgrounds, as most themes assign them
            let name = match value {
                "bg1" => "lt1",
                "tx1" => "dk1",
                "bg2" => "lt2",
                "tx2" => "dk2",
                other => other,
            };
            *colors.get(name)?
        }
        "sysClr" => hex_color(node.attr("lastClr")?)?,
        "prstClr" => match value {
            "white" => [1.0; 3],
            "red" => [1.0, 0.0, 0.0],
            "blue" => [0.0, 0.0, 1.0],
            "green" => [0.0, 0.5, 0.0],
            "yellow" => [1.0, 1.0, 0.0],
            "gray" | "grey" => [0.5; 3],
            _ => [0.0; 3],
        },
        "scrgbClr" => ["r", "g", "b"].map(|c| node.number(c).unwrap_or(0.0) / 100_000.0),
        _ => hex_color(value)?,
    };
    let mut lum = (1.0, 0.0);
    for change in node.children().filter(Node::is_element) {
        let amount = change.number("val").unwrap_or(100_000.0) / 100_000.0;
        match change.tag_name().name() {
            "lumMod" => lum.0 = amount,
            "lumOff" => lum.1 = amount,
            "shade" => color = mix(color, 0.0, 1.0 - amount),
            "tint" => color = mix(color, 1.0, 1.0 - amount),
            // Over the white of most slides
            "alpha" => color = mix(color, 1.0, 1.0 - amount),
            _ => {}
        }
    }
    if lum != (1.0, 0.0) {
        color = with_luminance(color, lum.0, lum.1);
    }
    Some(color)
}

fn with_luminance([r, g, b]: Color, factor: f32, offset: f32) -> Color {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let light = (max + min) / 2.0;
    let new = (light * factor + offset).clamp(0.0, 1.0);
    let range = |l: f32| 1.0 - (2.0 * l - 1.0).abs();
    if max - min < 0.001 || range(light) < 0.001 {
        return [new; 3];
    }
    // The tone stays; its strength follows the room left by the new light
    let ratio = range(new) / range(light);
    [r, g, b].map(|c| (new + (c - light) * ratio).clamp(0.0, 1.0))
}

/// Fill of a shape or background. `None` when it says nothing, `Some(None)` when it is empty.
fn fill_of(node: Node, colors: &HashMap<String, Color>) -> Option<Option<Color>> {
    for child in node.children().filter(Node::is_element) {
        match child.tag_name().name() {
            "noFill" => return Some(None),
            "solidFill" => return Some(drawing_color(Some(child), colors)),
            "gradFill" => {
                let stops: Vec<Color> = child
                    .child("gsLst")?
                    .all("gs")
                    .iter()
                    .filter_map(|s| drawing_color(Some(*s), colors))
                    .collect();
                let count = stops.len().max(1) as f32;
                let sum = |i: usize| stops.iter().map(|c| c[i]).sum::<f32>() / count;
                return Some((!stops.is_empty()).then(|| [sum(0), sum(1), sum(2)]));
            }
            "pattFill" => return Some(drawing_color(child.child("bgClr"), colors)),
            _ => {}
        }
    }
    None
}

/// Convert a PowerPoint presentation, one page per slide.
pub fn pptx_to_pdf(input: &Path, output: &Path) -> Result<u32> {
    let wrong = || PdfError::InvalidInput("This is not a PowerPoint presentation (.pptx)".into());
    let mut package = Package::open(input)?;
    const MAIN: &str = "ppt/presentation.xml";
    let main = package.text(MAIN).ok_or_else(wrong)?;
    let main = Xml::parse(&main).map_err(|_| wrong())?;
    let root = main.root_element();
    let size = root.child("sldSz");
    let side = |name: &str, default: f32| {
        size.and_then(|s| s.number(name))
            .map_or(default, |v| v / EMU)
            .clamp(72.0, 5000.0)
    };
    let (width, height) = (side("cx", 960.0), side("cy", 540.0));
    let relations = package.relations(MAIN);
    let slides: Vec<String> = root
        .child("sldIdLst")
        .map(|l| l.all("sldId"))
        .unwrap_or_default()
        .iter()
        .filter_map(|n| {
            // It also has an id of its own, without namespace
            let link = n
                .attributes()
                .find(|a| a.name() == "id" && a.namespace().is_some())?;
            Some(relations.get(link.value())?.1.clone())
        })
        .collect();

    let mut painter = Painter::new();
    let mut drawn = 0;
    for (at, name) in slides.iter().enumerate() {
        let Some(slide) = Part::read(&mut package, name) else {
            continue;
        };
        let layout = slide
            .linked("slideLayout")
            .and_then(|n| Part::read(&mut package, &n));
        let master = layout
            .as_ref()
            .and_then(|l| l.linked("slideMaster"))
            .and_then(|n| Part::read(&mut package, &n));
        let theme = master.as_ref().and_then(|m| m.linked("theme"));
        let colors = theme_colors(&mut package, theme);
        let Ok(slide_xml) = Xml::parse(&slide.xml) else {
            continue;
        };
        if slide_xml.root_element().flag("show") == Some(false) {
            continue;
        }
        let layout_xml = layout.as_ref().and_then(|p| Xml::parse(&p.xml).ok());
        let master_xml = master.as_ref().and_then(|p| Xml::parse(&p.xml).ok());
        let context = Slide {
            colors: &colors,
            layout: layout_xml.as_ref().map(|x| x.root_element()),
            master: master_xml.as_ref().map(|x| x.root_element()),
            number: at + 1,
        };
        let mut page = Canvas::new(width, height);
        // From the most general to the slide itself
        let layers = [
            (context.master, master.as_ref()),
            (context.layout, layout.as_ref()),
            (Some(slide_xml.root_element()), Some(&slide)),
        ];
        let background = layers.iter().rev().find_map(|(node, part)| {
            let bg = node.as_ref()?.at(&["cSld", "bg"])?;
            Some((bg, (*part)?))
        });
        if let Some((bg, part)) = background {
            draw_background(&mut page, &mut painter, &mut package, bg, part, &colors);
        }
        let shows_master =
            |node: Option<Node>| node.and_then(|n| n.flag("showMasterSp")).unwrap_or(true);
        let own = Some(slide_xml.root_element());
        for (i, (node, part)) in layers.iter().enumerate() {
            let (Some(node), Some(part)) = (node, part) else {
                continue;
            };
            let hidden = match i {
                0 => !shows_master(own) || !shows_master(context.layout),
                1 => !shows_master(own),
                _ => false,
            };
            if let Some(tree) = node.at(&["cSld", "spTree"]).filter(|_| !hidden) {
                let mut brush = Brush {
                    page: &mut page,
                    painter: &mut painter,
                    package: &mut package,
                    part,
                    slide: &context,
                    is_slide: i == 2,
                };
                brush.tree(tree, Group::NONE, 0);
            }
        }
        painter.add_page(page);
        drawn += 1;
    }
    if drawn == 0 {
        return Err(PdfError::InvalidInput(
            "The presentation has no slides".into(),
        ));
    }
    painter.finish(&title_of(input), output)
}

fn draw_background(
    page: &mut Canvas,
    painter: &mut Painter,
    package: &mut Package,
    bg: Node,
    part: &Part,
    colors: &HashMap<String, Color>,
) {
    let (w, h) = (page.width, page.height);
    if let Some(own) = bg.child("bgPr") {
        if let Some(Some(color)) = fill_of(own, colors) {
            page.fill_rect(0.0, 0.0, w, h, color);
        } else if let Some(bytes) = own
            .at(&["blipFill", "blip"])
            .and_then(|b| part.relations.get(b.attr("embed")?))
            .and_then(|(_, target)| package.bytes(target))
        {
            page.image(painter, &bytes, [0.0, 0.0, w, h], [0.0; 4]);
        }
    } else if let Some(color) = drawing_color(bg.child("bgRef"), colors) {
        page.fill_rect(0.0, 0.0, w, h, color);
    }
}

struct Brush<'b, 'a, 'i> {
    page: &'b mut Canvas,
    painter: &'b mut Painter,
    package: &'b mut Package,
    part: &'b Part,
    slide: &'b Slide<'a, 'i>,
    /// Layouts and masters also hold samples of text, which are not drawn
    is_slide: bool,
}

/// Type and number of the placeholder a shape fills, such as the title.
fn placeholder<'a>(shape: Node<'a, '_>) -> Option<(&'a str, Option<&'a str>)> {
    let ph = shape
        .children()
        .filter(Node::is_element)
        .find_map(|n| n.at(&["nvPr", "ph"]))?;
    Some((ph.attr("type").unwrap_or("body"), ph.attr("idx")))
}

/// Kind and number of a placeholder.
type Place<'a> = (&'a str, Option<&'a str>);

fn matching<'a, 'i>(
    root: Option<Node<'a, 'i>>,
    (kind, index): Place,
    by_index: bool,
) -> Option<Node<'a, 'i>> {
    let same_kind = |other: &str| {
        let plain = |k: &str| match k {
            "ctrTitle" => "title".to_string(),
            "subTitle" | "obj" => "body".to_string(),
            k => k.to_string(),
        };
        plain(other) == plain(kind)
    };
    let shapes = root?.at(&["cSld", "spTree"])?.all("sp");
    let find = |test: &dyn Fn(Place) -> bool| {
        shapes
            .iter()
            .find(|s| placeholder(**s).is_some_and(test))
            .copied()
    };
    if by_index
        && index.is_some()
        && let Some(found) = find(&|(_, i)| i == index)
    {
        return Some(found);
    }
    find(&|(k, _)| same_kind(k))
}

/// How a paragraph of a level looks, gathered from the general to the particular.
#[derive(Clone, Copy)]
struct ParagraphStyle<'a> {
    text: TextStyle,
    align: &'a str,
    margin: f32,
    indent: f32,
    bullet: Option<&'a str>,
    numbered: bool,
    before: f32,
    leading: f32,
}

impl<'a> ParagraphStyle<'a> {
    fn apply(&mut self, node: Option<Node<'a, '_>>, colors: &HashMap<String, Color>) {
        let Some(node) = node else {
            return;
        };
        self.align = node.attr("algn").unwrap_or(self.align);
        self.margin = node.number("marL").map_or(self.margin, |v| v / EMU);
        self.indent = node.number("indent").map_or(self.indent, |v| v / EMU);
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "buNone" => (self.bullet, self.numbered) = (None, false),
                "buChar" => {
                    self.bullet = child.attr("char");
                    self.numbered = false;
                }
                "buAutoNum" => (self.bullet, self.numbered) = (None, true),
                "spcBef" => {
                    if let Some(points) = child.child("spcPts").and_then(|s| s.number("val")) {
                        self.before = points / 100.0;
                    }
                }
                "lnSpc" => {
                    if let Some(part) = child.child("spcPct").and_then(|s| s.number("val")) {
                        self.leading = part / 100_000.0;
                    }
                }
                "defRPr" => apply_run(&mut self.text, child, colors),
                _ => {}
            }
        }
    }
}

fn apply_run(style: &mut TextStyle, node: Node, colors: &HashMap<String, Color>) {
    if let Some(size) = node.number("sz") {
        style.size = size / 100.0;
    }
    style.bold = node.flag("b").unwrap_or(style.bold);
    style.italic = node.flag("i").unwrap_or(style.italic);
    if let Some(Some(color)) = fill_of(node, colors) {
        style.color = color;
    }
}

/// A piece of a line with one look.
type Piece = (String, TextStyle);

impl<'a, 'i> Brush<'_, 'a, 'i> {
    fn tree(&mut self, tree: Node<'a, 'i>, group: Group, depth: u32) {
        if depth > 16 {
            return;
        }
        for node in tree.children().filter(Node::is_element) {
            match node.tag_name().name() {
                "sp" | "cxnSp" => self.shape(node, group),
                "pic" => self.picture(node, group),
                "graphicFrame" => self.table(node, group),
                "grpSp" => {
                    let inner = group.inside(node.at(&["grpSpPr", "xfrm"]));
                    self.tree(node, inner, depth + 1);
                }
                // Newer drawings come with a version for older programs
                "AlternateContent" => {
                    if let Some(old) = node.child("Fallback") {
                        self.tree(old, group, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }

    fn inherited(&self, shape: Node<'a, 'i>) -> [Option<Node<'a, 'i>>; 2] {
        let Some(own) = placeholder(shape).filter(|_| self.is_slide) else {
            return [None, None];
        };
        [
            matching(self.slide.master, own, false),
            matching(self.slide.layout, own, true),
        ]
    }

    fn shape(&mut self, node: Node<'a, 'i>, group: Group) {
        if !self.is_slide && placeholder(node).is_some() {
            return;
        }
        let bases = self.inherited(node);
        let colors = self.slide.colors;
        let frame = frame_of(node.at(&["spPr", "xfrm"]), group).or_else(|| {
            let of = |n: &Option<Node>| frame_of(n.as_ref()?.at(&["spPr", "xfrm"]), Group::NONE);
            bases.iter().rev().find_map(of)
        });
        let Some(frame) = frame else {
            return;
        };
        let properties: Vec<Node> = [bases[0], bases[1], Some(node)]
            .into_iter()
            .flatten()
            .filter_map(|n| n.child("spPr"))
            .collect();
        let style = node.child("style");
        let styled = |name: &str| {
            style
                .and_then(|s| s.child(name))
                .filter(|r| r.number("idx") != Some(0.0))
                .and_then(|r| drawing_color(Some(r), colors))
        };
        let fill = properties
            .iter()
            .rev()
            .find_map(|p| fill_of(*p, colors))
            .unwrap_or_else(|| styled("fillRef"));
        let line = properties.iter().rev().find_map(|p| p.child("ln"));
        let line_width = line.and_then(|l| l.number("w")).map_or(0.75, |w| w / EMU);
        let stroke = match line.and_then(|l| fill_of(l, colors)) {
            Some(color) => color,
            None => styled("lnRef"),
        }
        .map(|color| (color, line_width.max(0.25)));
        let geometry = properties
            .iter()
            .rev()
            .find_map(|p| p.child("prstGeom")?.attr("prst"))
            .unwrap_or("rect");

        self.page.save();
        let Frame { x, y, w, h, .. } = frame;
        if frame.turn != 0.0 {
            self.page.rotate(frame.turn, (x + w / 2.0, y + h / 2.0));
        }
        if geometry.contains("Connector") || geometry == "line" {
            let (y0, y1) = if frame.flip { (y + h, y) } else { (y, y + h) };
            if let Some((color, width)) = stroke {
                self.page.line((x, y0), (x + w, y1), width, color);
            }
        } else if fill.is_some() || stroke.is_some() {
            let image = properties.last().and_then(|p| p.at(&["blipFill", "blip"]));
            let image = image.and_then(|b| self.linked_image(b));
            self.page.shape(&outline(geometry, frame), fill, stroke);
            if let Some(bytes) = image {
                self.page
                    .image(self.painter, &bytes, [x, y, w, h], [0.0; 4]);
            }
        }
        if let Some(body) = node.child("txBody") {
            let bodies = [
                bases[0].and_then(|b| b.child("txBody")),
                bases[1].and_then(|b| b.child("txBody")),
                Some(body),
            ];
            let kind = placeholder(node).map(|(kind, _)| kind);
            let base = TextStyle {
                size: 18.0,
                color: styled("fontRef")
                    .or_else(|| colors.get("dk1").copied())
                    .unwrap_or([0.0; 3]),
                ..TextStyle::default()
            };
            self.text(body, &bodies, kind, base, frame);
        }
        self.page.restore();
    }

    fn linked_image(&mut self, blip: Node) -> Option<Vec<u8>> {
        let (_, target) = self.part.relations.get(blip.attr("embed")?)?;
        self.package.bytes(target)
    }

    fn picture(&mut self, node: Node<'a, 'i>, group: Group) {
        let bases = self.inherited(node);
        let frame = frame_of(node.at(&["spPr", "xfrm"]), group).or_else(|| {
            let of = |n: &Option<Node>| frame_of(n.as_ref()?.at(&["spPr", "xfrm"]), Group::NONE);
            bases.iter().rev().find_map(of)
        });
        let (Some(frame), Some(fill)) = (frame, node.child("blipFill")) else {
            return;
        };
        let Some(bytes) = fill.child("blip").and_then(|b| self.linked_image(b)) else {
            return;
        };
        let cut = fill.child("srcRect").map_or([0.0; 4], |r| {
            ["l", "t", "r", "b"].map(|side| r.number(side).unwrap_or(0.0) / 100_000.0)
        });
        self.page.save();
        if frame.turn != 0.0 {
            let centre = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
            self.page.rotate(frame.turn, centre);
        }
        let area = [frame.x, frame.y, frame.w, frame.h];
        self.page.image(self.painter, &bytes, area, cut);
        self.page.restore();
    }

    fn table(&mut self, node: Node<'a, 'i>, group: Group) {
        let (Some(frame), Some(table)) = (
            frame_of(node.child("xfrm"), group),
            node.descendants().find(|n| n.has_tag_name_local("tbl")),
        ) else {
            return;
        };
        let colors = self.slide.colors;
        let widths: Vec<f32> = table
            .child("tblGrid")
            .map(|g| g.all("gridCol"))
            .unwrap_or_default()
            .iter()
            .map(|c| c.number("w").unwrap_or(0.0) / EMU * group.scale.0)
            .collect();
        let header = table
            .child("tblPr")
            .and_then(|p| p.flag("firstRow"))
            .unwrap_or(false);
        let banded = table
            .child("tblPr")
            .and_then(|p| p.flag("bandRow"))
            .unwrap_or(false);
        let accent = colors.get("accent1").copied().unwrap_or([0.27, 0.45, 0.77]);
        let mut y = frame.y;
        for (r, row) in table.all("tr").into_iter().enumerate() {
            let is_header = header && r == 0;
            let base = TextStyle {
                size: 18.0,
                bold: is_header,
                color: if is_header {
                    colors.get("lt1").copied().unwrap_or([1.0; 3])
                } else {
                    colors.get("dk1").copied().unwrap_or([0.0; 3])
                },
                ..TextStyle::default()
            };
            let cells = row.all("tc");
            // Rows grow with their text
            let mut height = row.number("h").unwrap_or(0.0) / EMU * group.scale.1;
            let at = |i: usize| Frame {
                x: frame.x + widths[..i.min(widths.len())].iter().sum::<f32>(),
                y,
                w: widths.get(i).copied().unwrap_or(0.0),
                h: 0.0,
                turn: 0.0,
                flip: false,
            };
            for (i, cell) in cells.iter().enumerate() {
                if let Some(body) = cell.child("txBody")
                    && cell.number("rowSpan").unwrap_or(1.0) <= 1.0
                    && cell.number("gridSpan").unwrap_or(1.0) <= 1.0
                {
                    let lines =
                        self.layout_text(body, &[Some(body)], None, base, at(i).w - 14.4, 1.0);
                    height = height.max(lines.iter().map(|l| l.height).sum::<f32>() + 7.2);
                }
            }
            for (i, cell) in cells.iter().enumerate() {
                if cell.flag("hMerge") == Some(true) || cell.flag("vMerge") == Some(true) {
                    continue;
                }
                let span = cell.number("gridSpan").unwrap_or(1.0).max(1.0) as usize;
                let end = (i + span).min(widths.len());
                let area = Frame {
                    w: widths.get(i..end).unwrap_or(&[]).iter().sum(),
                    h: height,
                    ..at(i)
                };
                let own = cell.child("tcPr").and_then(|p| fill_of(p, colors));
                let fill = own.unwrap_or(if is_header {
                    Some(accent)
                } else if banded {
                    Some(mix(
                        accent,
                        1.0,
                        if (r - usize::from(header)).is_multiple_of(2) {
                            0.8
                        } else {
                            0.9
                        },
                    ))
                } else {
                    None
                });
                let edge = if fill.is_some() { [1.0; 3] } else { [0.6; 3] };
                let shape = outline("rect", area);
                self.page.shape(&shape, fill, Some((edge, 0.75)));
                if let Some(body) = cell.child("txBody") {
                    self.text(body, &[Some(body)], None, base, area);
                }
            }
            y += height;
        }
    }

    /// Draw the text of a shape inside its frame.
    fn text(
        &mut self,
        body: Node<'a, 'i>,
        bodies: &[Option<Node<'a, 'i>>],
        kind: Option<&str>,
        base: TextStyle,
        frame: Frame,
    ) {
        let setting = |name: &str| {
            let of = |b: &Option<Node<'a, 'i>>| b.as_ref()?.child("bodyPr")?.attr(name);
            bodies.iter().rev().find_map(of)
        };
        let inset = |name: &str, default: f32| {
            setting(name)
                .and_then(|v| v.parse::<f32>().ok())
                .map_or(default, |v| v / EMU)
        };
        let (left, right) = (inset("lIns", 7.2), inset("rIns", 7.2));
        let (top, bottom) = (inset("tIns", 3.6), inset("bIns", 3.6));
        let width = if setting("wrap") == Some("none") {
            f32::MAX
        } else {
            (frame.w - left - right).max(1.0)
        };
        let fit = body
            .at(&["bodyPr", "normAutofit"])
            .and_then(|f| f.number("fontScale"))
            .map_or(1.0, |v| v / 100_000.0);
        let lines = self.layout_text(body, bodies, kind, base, width, fit);
        let total: f32 = lines.iter().map(|l| l.height).sum();
        let room = frame.h - top - bottom;
        let anchor = match setting("anchor") {
            Some("ctr") => 0.5,
            Some("b") => 1.0,
            _ => 0.0,
        };
        let mut y = frame.y + top + (room - total) * anchor;
        let across = if width == f32::MAX {
            frame.w - left - right
        } else {
            width
        };
        for line in lines {
            let used: f32 = line.pieces.iter().map(|(t, s)| s.width(t)).sum();
            let mut x = frame.x
                + left
                + match line.align {
                    "ctr" => (across + line.margin - used) / 2.0,
                    "r" => across - used,
                    _ => line.margin,
                };
            let baseline = y + line.height - line.size * 0.28;
            if let Some((mark, style)) = &line.bullet {
                self.page.text(x + line.indent, baseline, mark, style);
            }
            for (text, style) in &line.pieces {
                self.page.text(x, baseline, text, style);
                x += style.width(text);
            }
            y += line.height;
        }
    }

    fn layout_text(
        &self,
        body: Node<'a, 'i>,
        bodies: &[Option<Node<'a, 'i>>],
        kind: Option<&str>,
        base: TextStyle,
        width: f32,
        fit: f32,
    ) -> Vec<TextLine<'a>> {
        let colors = self.slide.colors;
        let general = kind.and_then(|kind| {
            let group = match kind {
                "title" | "ctrTitle" => "titleStyle",
                "body" | "subTitle" | "obj" => "bodyStyle",
                _ => "otherStyle",
            };
            self.slide.master?.at(&["txStyles", group])
        });
        let mut out: Vec<TextLine> = Vec::new();
        let mut number = 0;
        for paragraph in body.all("p") {
            let own = paragraph.child("pPr");
            let level = own.and_then(|p| p.number("lvl")).unwrap_or(0.0) as u32 + 1;
            let level = format!("lvl{level}pPr");
            let mut style = ParagraphStyle {
                text: base,
                align: "l",
                margin: 0.0,
                indent: 0.0,
                bullet: None,
                numbered: false,
                before: 0.0,
                leading: 1.0,
            };
            style.apply(general.and_then(|g| g.child(&level)), colors);
            for body in bodies.iter().flatten() {
                style.apply(body.child("lstStyle").and_then(|l| l.child(&level)), colors);
            }
            style.apply(own, colors);

            let mut lines: Vec<Vec<Piece>> = vec![Vec::new()];
            let mut used = 0.0;
            let room = (width - style.margin).max(1.0);
            let mut largest = style.text.size;
            for run in paragraph.children().filter(Node::is_element) {
                let mut look = style.text;
                if let Some(own) = run.child("rPr") {
                    apply_run(&mut look, own, colors);
                }
                look.size *= fit;
                let text = match run.tag_name().name() {
                    "br" => {
                        lines.push(Vec::new());
                        used = 0.0;
                        continue;
                    }
                    "fld" if run.attr("type") == Some("slidenum") => self.slide.number.to_string(),
                    "r" | "fld" => run
                        .child("t")
                        .and_then(|t| t.text())
                        .unwrap_or_default()
                        .replace('\u{b}', " "),
                    _ => continue,
                };
                if lines.len() == 1 && lines[0].is_empty() {
                    largest = look.size / fit;
                }
                for word in text.split_inclusive(' ') {
                    if used > 0.0 && used + look.width(word.trim_end()) > room {
                        lines.push(Vec::new());
                        used = 0.0;
                    }
                    used += look.width(word);
                    let line = lines.last_mut().expect("there is always a line");
                    match line.last_mut() {
                        Some((text, same)) if *same == look => text.push_str(word),
                        _ => line.push((word.to_string(), look)),
                    }
                }
            }
            let is_empty = lines.iter().all(Vec::is_empty);
            if is_empty {
                largest = paragraph
                    .child("endParaRPr")
                    .and_then(|e| e.number("sz"))
                    .map_or(largest, |s| s / 100.0);
            }
            number = if style.numbered && !is_empty {
                number + 1
            } else {
                0
            };
            for (i, mut pieces) in lines.into_iter().enumerate() {
                if let Some((text, _)) = pieces.last_mut() {
                    text.truncate(text.trim_end().len());
                }
                let size = pieces.iter().map(|(_, s)| s.size).fold(0.0, f32::max);
                let size = if size > 0.0 { size } else { largest * fit };
                let mark = match style.bullet {
                    _ if i > 0 || is_empty => None,
                    _ if style.numbered => Some(format!("{number}.")),
                    // Marks of symbol fonts are letters in other fonts
                    Some(mark) => Some(
                        if matches!(mark, "–" | "-" | "—") {
                            mark
                        } else {
                            "•"
                        }
                        .to_string(),
                    ),
                    None => None,
                };
                let look = pieces.first().map_or(style.text, |p| p.1);
                out.push(TextLine {
                    pieces,
                    align: style.align,
                    margin: style.margin,
                    indent: style.indent,
                    bullet: mark.map(|m| (m, look)),
                    size,
                    height: size * 1.2 * style.leading
                        + if i == 0 && !out.is_empty() {
                            style.before * fit
                        } else {
                            0.0
                        },
                });
            }
        }
        out
    }
}

struct TextLine<'a> {
    pieces: Vec<Piece>,
    align: &'a str,
    margin: f32,
    indent: f32,
    bullet: Option<Piece>,
    size: f32,
    height: f32,
}

/// Outline of a shape as curves; the ones not known are drawn as rectangles.
fn outline(kind: &str, Frame { x, y, w, h, .. }: Frame) -> Vec<(f32, f32)> {
    let polygon = |corners: &[(f32, f32)]| {
        let place = |(px, py): (f32, f32)| (x + w * px, y + h * py);
        let mut points = vec![place(corners[0])];
        for corner in &corners[1..] {
            // A straight curve
            let from = points[points.len() - 1];
            points.extend([from, place(*corner), place(*corner)]);
        }
        points
    };
    match kind {
        "ellipse" | "flowChartConnector" => {
            const K: f32 = 0.5523;
            let (rx, ry) = (w / 2.0, h / 2.0);
            let (cx, cy) = (x + rx, y + ry);
            let p = |dx: f32, dy: f32| (cx + rx * dx, cy + ry * dy);
            vec![
                p(1.0, 0.0),
                p(1.0, K),
                p(K, 1.0),
                p(0.0, 1.0),
                p(-K, 1.0),
                p(-1.0, K),
                p(-1.0, 0.0),
                p(-1.0, -K),
                p(-K, -1.0),
                p(0.0, -1.0),
                p(K, -1.0),
                p(1.0, -K),
                p(1.0, 0.0),
            ]
        }
        "roundRect" | "flowChartAlternateProcess" | "flowChartTerminator" => {
            let r = w.min(h)
                * if kind == "flowChartTerminator" {
                    0.5
                } else {
                    0.1667
                };
            let k = r * 0.4477;
            let (x1, y1) = (x + w, y + h);
            vec![
                (x + r, y),
                (x + r, y),
                (x1 - r, y),
                (x1 - r, y),
                (x1 - k, y),
                (x1, y + k),
                (x1, y + r),
                (x1, y + r),
                (x1, y1 - r),
                (x1, y1 - r),
                (x1, y1 - k),
                (x1 - k, y1),
                (x1 - r, y1),
                (x1 - r, y1),
                (x + r, y1),
                (x + r, y1),
                (x + k, y1),
                (x, y1 - k),
                (x, y1 - r),
                (x, y1 - r),
                (x, y + r),
                (x, y + r),
                (x, y + k),
                (x + k, y),
                (x + r, y),
            ]
        }
        "triangle" => polygon(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        "rtTriangle" => polygon(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        "diamond" | "flowChartDecision" => {
            polygon(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)])
        }
        "parallelogram" => polygon(&[(0.25, 0.0), (1.0, 0.0), (0.75, 1.0), (0.0, 1.0)]),
        "hexagon" => polygon(&[
            (0.2, 0.0),
            (0.8, 0.0),
            (1.0, 0.5),
            (0.8, 1.0),
            (0.2, 1.0),
            (0.0, 0.5),
        ]),
        "homePlate" => polygon(&[(0.0, 0.0), (0.8, 0.0), (1.0, 0.5), (0.8, 1.0), (0.0, 1.0)]),
        "chevron" => polygon(&[
            (0.0, 0.0),
            (0.75, 0.0),
            (1.0, 0.5),
            (0.75, 1.0),
            (0.0, 1.0),
            (0.25, 0.5),
        ]),
        "rightArrow" => polygon(&[
            (0.0, 0.25),
            (0.65, 0.25),
            (0.65, 0.0),
            (1.0, 0.5),
            (0.65, 1.0),
            (0.65, 0.75),
            (0.0, 0.75),
        ]),
        "leftArrow" => polygon(&[
            (1.0, 0.25),
            (0.35, 0.25),
            (0.35, 0.0),
            (0.0, 0.5),
            (0.35, 1.0),
            (0.35, 0.75),
            (1.0, 0.75),
        ]),
        _ => polygon(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_look_as_in_excel() {
        let cases = [
            (1234.5, "General", "1234,5"),
            (0.1 + 0.2, "General", "0,3"),
            (1234567.891, "#,##0.00", "1.234.567,89"),
            (-1234.0, "#,##0", "-1.234"),
            (-1234.0, "#,##0_);(#,##0)", "(1.234)"),
            (0.256, "0.0%", "25,6%"),
            (0.0, "0;-0;\"-\"", "-"),
            (12.0, "\"Bs\" #,##0.00", "Bs 12,00"),
            (12.0, "[$Bs-400A] #,##0.00", "Bs 12,00"),
            (7.0, "000", "007"),
            (1500000.0, "0.0,,\" M\"", "1,5 M"),
            (2.5, "0.##", "2,5"),
            (12345.0, "0.00E+00", "1,23E+04"),
            (45658.0, "dd/mm/yyyy", "01/01/2025"),
            (45658.0, "d \"de\" mmmm \"de\" yyyy", "1 de enero de 2025"),
            (45658.75, "dd/mm/yy hh:mm", "01/01/25 18:00"),
            (0.5, "h:mm AM/PM", "12:00 p. m."),
            (1.5, "[h]:mm", "36:00"),
            (59.0, "d/m/yyyy", "28/2/1900"),
        ];
        for (value, format, wanted) in cases {
            assert_eq!(
                format_number(value, format, false),
                wanted,
                "{value} {format}"
            );
        }
    }

    #[test]
    fn references_and_paths() {
        assert_eq!(cell_position("$AB$12"), Some((11, 27)));
        assert_eq!(cell_position("A0"), None);
        assert_eq!(resolve("ppt/slides", "../media/a.png"), "ppt/media/a.png");
        assert_eq!(resolve("ppt/slides", "/ppt/x.xml"), "ppt/x.xml");
    }
}
