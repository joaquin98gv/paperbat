use crate::es::{PATTERNS, TEXTS};
use leptos::prelude::*;
use leptos::reactive::graph::Observer;
use std::cell::Cell;
use std::collections::HashMap;

thread_local! {
    static CURRENT: Cell<Option<ReadSignal<Lang>>> = const { Cell::new(None) };
    static SPANISH: HashMap<String, &'static str> = spanish_texts();
}

/// Every text, also with the spaces that surround it next to an icon or a key.
fn spanish_texts() -> HashMap<String, &'static str> {
    let mut map = HashMap::new();
    for (en, es) in TEXTS {
        map.insert(en.to_string(), *es);
        for (before, after) in [(" ", ""), ("", " "), (" ", " ")] {
            let spaced: &'static str = Box::leak(format!("{before}{es}{after}").into_boxed_str());
            map.insert(format!("{before}{en}{after}"), spaced);
        }
    }
    map
}

/// Set the signal that holds the language. Call it before drawing anything.
pub fn follow(lang: ReadSignal<Lang>) {
    CURRENT.with(|current| current.set(Some(lang)));
}

fn is_spanish() -> bool {
    CURRENT.with(Cell::get).is_some_and(|lang| {
        let lang = if Observer::get().is_some() {
            lang.get()
        } else {
            lang.get_untracked()
        };
        lang == Lang::Es
    })
}

/// A fixed text in the current language. Texts without translation stay in English.
pub fn t(en: &'static str) -> &'static str {
    if !is_spanish() {
        return en;
    }
    SPANISH.with(|texts| texts.get(en).copied().unwrap_or(en))
}

/// [`t`] for a view: it changes when the language does.
pub fn tv(en: &'static str) -> impl Fn() -> &'static str + Copy + Send + 'static {
    move || t(en)
}

/// A text with data already in it, such as a status message or an error of the PDF engine.
pub fn tp(en: &str) -> String {
    if !is_spanish() {
        return en.to_string();
    }
    if let Some(es) = SPANISH.with(|texts| texts.get(en).copied()) {
        return es.to_string();
    }
    // The spaces around it are not part of the pattern
    let inner = en.trim();
    if inner.len() < en.len() && !inner.is_empty() {
        let (before, after) = en.split_once(inner).unwrap_or_default();
        return format!("{before}{}{after}", tp(inner));
    }
    // The most specific pattern wins.
    let found = PATTERNS
        .iter()
        .filter_map(|(pattern, es)| Some((pattern.len(), capture(pattern, en)?, es)))
        .max_by_key(|(length, _, _)| *length);
    let Some((_, values, es)) = found else {
        return en.to_string();
    };
    let mut out = String::new();
    let mut rest = *es;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((slot, tail)) = after.split_once('}') else {
            break;
        };
        let value = slot
            .trim_end_matches('!')
            .parse::<usize>()
            .ok()
            .and_then(|i| values.get(i).copied())
            .unwrap_or_default();
        if slot.ends_with('!') {
            out.push_str(&tp(value));
        } else {
            out.push_str(value);
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// The values that fill the `{}` of a pattern, if the text matches it.
fn capture<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut parts = pattern.split("{}");
    let mut rest = text.strip_prefix(parts.next()?)?;
    let parts: Vec<&str> = parts.collect();
    let mut values = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if i + 1 == parts.len() {
            values.push(rest.strip_suffix(part)?);
        } else {
            let at = rest.find(part)?;
            values.push(&rest[..at]);
            rest = &rest[at + part.len()..];
        }
    }
    Some(values)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Es,
}

impl Lang {
    pub const ALL: &'static [Lang] = &[Lang::En, Lang::Es];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Es => "Español",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code.to_ascii_lowercase().as_str() {
            "en" => Lang::En,
            _ => Lang::Es,
        }
    }

    pub fn hero_heading(self) -> &'static str {
        match self {
            Lang::En => "What would you like to work on today?",
            Lang::Es => "¿En qué te gustaría trabajar hoy?",
        }
    }

    pub fn all_tools(self) -> &'static str {
        match self {
            Lang::En => "All tools",
            Lang::Es => "Todas las herramientas",
        }
    }

    pub fn work_across_files(self) -> &'static str {
        match self {
            Lang::En => "Work across files",
            Lang::Es => "Espacios PDF",
        }
    }

    pub fn open_file(self) -> &'static str {
        match self {
            Lang::En => "Open file",
            Lang::Es => "Abrir archivo",
        }
    }

    pub fn suggested_tools(self) -> &'static str {
        match self {
            Lang::En => "Suggested tools",
            Lang::Es => "Herramientas sugeridas",
        }
    }

    pub fn recent_files(self) -> &'static str {
        match self {
            Lang::En => "Recent files",
            Lang::Es => "Archivos recientes",
        }
    }

    pub fn create_template(self) -> &'static str {
        match self {
            Lang::En => "Create from a template",
            Lang::Es => "Crear desde plantilla",
        }
    }

    pub fn command_palette_placeholder(self) -> &'static str {
        match self {
            Lang::En => "Type a command or tool (e.g. export, preflight, organize, dark)...",
            Lang::Es => "Escribe un comando o herramienta (ej. exportar, preflight, tema)...",
        }
    }
}
