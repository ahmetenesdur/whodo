//! The interface's language, and how this computer writes numbers.

use std::collections::HashMap;
use std::env;
use std::sync::{LazyLock, OnceLock};

use crate::turkish::TURKISH;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Tr,
}

impl Lang {
    pub fn code(self) -> &'static str {
        if self == Lang::Tr { "tr" } else { "en" }
    }

    pub fn other(self) -> Lang {
        if self == Lang::Tr { Lang::En } else { Lang::Tr }
    }

    fn named(name: &str) -> Lang {
        if name.to_lowercase().starts_with("tr") { Lang::Tr } else { Lang::En }
    }
}

static LANG: OnceLock<Lang> = OnceLock::new();
/// What the user had chosen with the l key when this program asked for it; nothing where something else decides.
static KEPT: OnceLock<String> = OnceLock::new();

/// WHODO_LANG, else the choice made with the l key, else the system's language.
pub fn lang() -> Lang {
    #[cfg(test)]
    if let Some(lang) = tests::SPOKEN.get() {
        return lang;
    }
    *LANG.get_or_init(|| {
        let set = |name: &str| env::var(name).ok().filter(|v| !v.is_empty());
        let kept = || KEPT.get_or_init(|| crate::state::load().lang).clone();
        let chosen = set("WHODO_LANG").or_else(|| Some(kept()).filter(|l| !l.is_empty()));
        Lang::named(&chosen.or_else(crate::sys::language).unwrap_or_default())
    })
}

/// Fix the language before the first text: scripts need words that do not change with the user.
pub fn set(lang: Lang) {
    #[cfg(test)]
    tests::SPOKEN.set(Some(lang));
    let _ = LANG.set(lang);
}

/// Whether the user has chosen another one meanwhile, in another window. `kept`: what whodo remembers of it now.
pub fn is_changed(kept: &str) -> bool {
    KEPT.get().is_some_and(|known| known != kept)
}

/// Interface text in the user's language; the English text is the key.
pub fn tx(text: &'static str) -> &'static str {
    static TABLE: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| TURKISH.iter().copied().collect());
    if lang() == Lang::Tr { TABLE.get(text).copied().unwrap_or(text) } else { text }
}

pub enum Arg {
    Text(String),
    Whole(i64),
    Real(f64),
}

macro_rules! arg {
    ($kind:ident as $as:ty: $($from:ty),*) => { $(impl From<$from> for Arg { fn from(v: $from) -> Arg { Arg::$kind(v as $as) } })* };
}
arg!(Whole as i64: i32, i64, u16, u32, u64, usize);
arg!(Real as f64: f64);

impl From<&str> for Arg {
    fn from(v: &str) -> Arg {
        Arg::Text(v.to_owned())
    }
}
impl From<&String> for Arg {
    fn from(v: &String) -> Arg {
        Arg::Text(v.clone())
    }
}
impl From<String> for Arg {
    fn from(v: String) -> Arg {
        Arg::Text(v)
    }
}

/// Fill in `%s`, `%d`, `%02d`, `%.0f` and `%%`, in order.
pub fn fill(pattern: &str, args: &[Arg]) -> String {
    let (mut out, mut args, mut rest) = (String::with_capacity(pattern.len() + 16), args.iter(), pattern);
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let end = rest.find(|c: char| c == '%' || c.is_ascii_alphabetic()).unwrap_or(rest.len() - 1);
        let spec = &rest[..end];
        if rest[end..].starts_with('%') {
            out.push('%');
        } else {
            match args.next() {
                Some(Arg::Text(v)) => out.push_str(v),
                Some(Arg::Whole(v)) if spec == "02" => out.push_str(&format!("{v:02}")),
                Some(Arg::Whole(v)) => out.push_str(&v.to_string()),
                Some(Arg::Real(v)) => out.push_str(&format!("{v:.*}", spec.trim_start_matches('.').parse().unwrap_or(0))),
                None => debug_assert!(false, "too few values for {pattern:?}"),
            }
        }
        rest = &rest[end + 1..];
    }
    debug_assert!(args.next().is_none(), "too many values for {pattern:?}");
    out + rest
}

/// `tf!("%d working", n)`: a text with values in it, in the user's language.
#[macro_export]
macro_rules! tf {
    ($text:literal, $($arg:expr),+ $(,)?) => { $crate::lang::fill($crate::lang::tx($text), &[$($crate::lang::Arg::from($arg)),+]) };
}

/// `1,818.50` the way this computer writes numbers.
pub fn localized(number: &str) -> String {
    static MARKS: LazyLock<(String, String)> = LazyLock::new(crate::sys::separators);
    let mut out = String::with_capacity(number.len() + 2);
    for c in number.chars() {
        match c {
            '.' => out.push_str(&MARKS.0),
            ',' => out.push_str(&MARKS.1),
            c => out.push(c),
        }
    }
    out
}

pub fn gigabytes(gb: f64) -> String {
    localized(&format!("{gb:.1} GB"))
}

pub fn money(usd: Option<f64>) -> String {
    match usd {
        None => "…".into(),
        Some(usd) if usd < 100.0 => format!("${}", localized(&format!("{usd:.2}"))),
        Some(usd) => {
            let digits = format!("{usd:.0}");
            let mut out = String::new();
            for (i, c) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i) % 3 == 0 {
                    out.push(',');
                }
                out.push(c);
            }
            format!("${}", localized(&out))
        }
    }
}

pub fn percent(share: f64) -> String {
    tf!("%.0f%%", share)
}

/// How long something took or has been, in its largest unit.
pub fn lasted(seconds: i64) -> String {
    match seconds {
        s if s < 60 => tf!("%d s", s),
        s if s < 3600 => tf!("%d min", s / 60),
        s if s < 172_800 => tf!("%d h", s / 3600),
        s => tf!("%d d", s / 86400),
    }
}

pub fn ago(seconds: i64) -> String {
    if seconds < 60 { tx("just now").into() } else { lasted(seconds) + tx(" ago") }
}

/// A text as the beginning of a sentence or the words of a button.
pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    let Some(first) = letters.next() else { return String::new() };
    let first: String = if lang() == Lang::Tr && first == 'i' { "İ".into() } else { first.to_uppercase().collect() };
    first + letters.as_str()
}

/// `5 h`, `7 d`: the length of a limit's window.
pub fn span(seconds: i64) -> String {
    if seconds >= 86400 { tf!("%d d", seconds / 86400) } else { tf!("%d h", seconds / 3600) }
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// Each test has a thread of its own, and may speak one language after the other in it.
        pub static SPOKEN: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) };
    }

    #[test]
    fn values_are_filled_in() {
        assert_eq!(fill("en yüksek %%%.0f, son %s", &[62.5.into(), "2 dk".into()]), "en yüksek %62, son 2 dk");
        assert_eq!(fill("%d / %d at %02d:00%%", &[1i64.into(), 2i64.into(), 9i64.into()]), "1 / 2 at 09:00%");
        assert_eq!(fill("çok %s", &["%d iş".into()]), "çok %d iş");
    }

    /// The texts of the program and those of the table are the same ones, and take the same values.
    #[test]
    fn every_text_is_translated() {
        let mut used = std::collections::BTreeSet::new();
        let call = regex::Regex::new(r#"\b(?:tx|tf!)\(\s*"((?:[^"\\]|\\.)*)""#).unwrap();
        let mut folders = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("demo.rs") {
                    for found in call.captures_iter(&std::fs::read_to_string(&path).unwrap()) {
                        used.insert(serde_json::from_str::<String>(&format!("\"{}\"", &found[1])).unwrap());
                    }
                }
            }
        }
        let known: std::collections::BTreeSet<String> = TURKISH.iter().map(|(english, _)| english.to_string()).collect();
        assert_eq!(known.len(), TURKISH.len(), "a text is there twice");
        assert_eq!(used.difference(&known).collect::<Vec<_>>(), Vec::<&String>::new(), "not translated");
        assert_eq!(known.difference(&used).collect::<Vec<_>>(), Vec::<&String>::new(), "not used");
        let field = regex::Regex::new(r"%[\d.]*[sdf]").unwrap();
        let fields = |text: &str| field.find_iter(&text.replace("%%", "")).map(|m| m.as_str().to_owned()).collect::<Vec<_>>();
        for (english, turkish) in TURKISH {
            assert_eq!(fields(english), fields(turkish), "{english}");
        }
    }
}
