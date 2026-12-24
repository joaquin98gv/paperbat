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
    Id,
    Es,
    De,
    Fr,
    Ja,
    Zh,
    Pt,
    Ru,
    It,
}

impl Lang {
    pub const ALL: &'static [Lang] = &[
        Lang::En,
        Lang::Id,
        Lang::Es,
        Lang::De,
        Lang::Fr,
        Lang::Ja,
        Lang::Zh,
        Lang::Pt,
        Lang::Ru,
        Lang::It,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Id => "id",
            Lang::Es => "es",
            Lang::De => "de",
            Lang::Fr => "fr",
            Lang::Ja => "ja",
            Lang::Zh => "zh",
            Lang::Pt => "pt",
            Lang::Ru => "ru",
            Lang::It => "it",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Lang::En => "EN · English",
            Lang::Id => "ID · Bahasa Indonesia",
            Lang::Es => "ES · Español",
            Lang::De => "DE · Deutsch",
            Lang::Fr => "FR · Français",
            Lang::Ja => "JA · 日本語",
            Lang::Zh => "ZH · 中文",
            Lang::Pt => "PT · Português",
            Lang::Ru => "RU · Русский",
            Lang::It => "IT · Italiano",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code.to_ascii_lowercase().as_str() {
            "id" => Lang::Id,
            "es" => Lang::Es,
            "de" => Lang::De,
            "fr" => Lang::Fr,
            "ja" => Lang::Ja,
            "zh" => Lang::Zh,
            "pt" => Lang::Pt,
            "ru" => Lang::Ru,
            "it" => Lang::It,
            _ => Lang::En,
        }
    }

    pub fn hero_heading(self) -> &'static str {
        match self {
            Lang::En => "What would you like to work on today?",
            Lang::Id => "Apa yang ingin Anda kerjakan hari ini?",
            Lang::Es => "¿En qué te gustaría trabajar hoy?",
            Lang::De => "Woran möchten Sie heute arbeiten?",
            Lang::Fr => "Sur quoi souhaitez-vous travailler aujourd'hui ?",
            Lang::Ja => "今日はどのPDFを作業しますか？",
            Lang::Zh => "今天想处理什么 PDF？",
            Lang::Pt => "No que você gostaria de trabalhar hoje?",
            Lang::Ru => "Над чем вы хотите поработать сегодня?",
            Lang::It => "Su cosa vorresti lavorare oggi?",
        }
    }

    pub fn all_tools(self) -> &'static str {
        match self {
            Lang::En => "All tools",
            Lang::Id => "Semua alat",
            Lang::Es => "Todas las herramientas",
            Lang::De => "Alle Werkzeuge",
            Lang::Fr => "Tous les outils",
            Lang::Ja => "すべてのツール",
            Lang::Zh => "所有工具",
            Lang::Pt => "Todas as ferramentas",
            Lang::Ru => "Все инструменты",
            Lang::It => "Tutti gli strumenti",
        }
    }

    pub fn work_across_files(self) -> &'static str {
        match self {
            Lang::En => "Work across files",
            Lang::Id => "Ruang PDF",
            Lang::Es => "Espacios PDF",
            Lang::De => "PDF-Bereiche",
            Lang::Fr => "Espaces PDF",
            Lang::Ja => "複数ファイル作業",
            Lang::Zh => "跨文件空间",
            Lang::Pt => "Espaços PDF",
            Lang::Ru => "Пространства PDF",
            Lang::It => "Spazi PDF",
        }
    }

    pub fn open_file(self) -> &'static str {
        match self {
            Lang::En => "Open file",
            Lang::Id => "Buka file",
            Lang::Es => "Abrir archivo",
            Lang::De => "Datei öffnen",
            Lang::Fr => "Ouvrir un fichier",
            Lang::Ja => "ファイルを開く",
            Lang::Zh => "打开文件",
            Lang::Pt => "Abrir arquivo",
            Lang::Ru => "Открыть файл",
            Lang::It => "Apri file",
        }
    }

    pub fn suggested_tools(self) -> &'static str {
        match self {
            Lang::En => "Suggested tools",
            Lang::Id => "Alat rekomendasi",
            Lang::Es => "Herramientas sugeridas",
            Lang::De => "Empfohlene Werkzeuge",
            Lang::Fr => "Outils suggérés",
            Lang::Ja => "おすすめツール",
            Lang::Zh => "常用工具",
            Lang::Pt => "Ferramentas sugeridas",
            Lang::Ru => "Популярные инструменты",
            Lang::It => "Strumenti consigliati",
        }
    }

    pub fn recent_files(self) -> &'static str {
        match self {
            Lang::En => "Recent files",
            Lang::Id => "File terbaru",
            Lang::Es => "Archivos recientes",
            Lang::De => "Zuletzt verwendet",
            Lang::Fr => "Fichiers récents",
            Lang::Ja => "最近のファイル",
            Lang::Zh => "最近的文件",
            Lang::Pt => "Arquivos recentes",
            Lang::Ru => "Недавние файлы",
            Lang::It => "File recenti",
        }
    }

    pub fn create_template(self) -> &'static str {
        match self {
            Lang::En => "Create from a template",
            Lang::Id => "Buat dari templat",
            Lang::Es => "Crear desde plantilla",
            Lang::De => "Aus Vorlage erstellen",
            Lang::Fr => "Créer depuis un modèle",
            Lang::Ja => "テンプレートから作成",
            Lang::Zh => "从模板创建",
            Lang::Pt => "Criar de um modelo",
            Lang::Ru => "Создать из шаблона",
            Lang::It => "Crea da modello",
        }
    }

    pub fn command_palette_placeholder(self) -> &'static str {
        match self {
            Lang::En => "Type a command or tool (e.g. export, preflight, organize, dark)...",
            Lang::Id => "Ketik perintah atau alat (mis. ekspor, preflight, atur, gelap)...",
            Lang::Es => "Escribe un comando o herramienta (ej. exportar, preflight, tema)...",
            Lang::De => "Befehl oder Werkzeug eingeben (z. B. Export, Preflight, Thema)...",
            Lang::Fr => "Saisir une commande ou un outil (ex. exporter, preflight, thème)...",
            Lang::Ja => "コマンドやツールを検索 (例: export, preflight, organize)...",
            Lang::Zh => "输入命令或工具（如 export, preflight, organize）...",
            Lang::Pt => "Digite um comando ou ferramenta (ex. exportar, preflight)...",
            Lang::Ru => "Введите команду или инструмент (напр. export, preflight)...",
            Lang::It => "Digita un comando o strumento (es. esporta, preflight)...",
        }
    }
}
