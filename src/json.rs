//! JSON that other programs wrote: whatever is missing or of another kind reads as nothing.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::text::shows;

/// A record, or None if it is not JSON. JavaScript cuts texts between the halves of an emoji and writes the half that is
/// left as `\ud83d`, which is no character; such a half becomes U+FFFD instead of costing the whole record.
pub fn parse(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice(bytes).ok().or_else(|| serde_json::from_slice(&mended(bytes)?).ok())
}

/// The same of settings as people write them: with remarks, and with a comma after the last entry.
pub fn parse_settings(text: &str) -> Option<Value> {
    // A text comes first, so that nothing in it is taken for one of these.
    static REMARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"("(?:[^"\\]|\\.)*")|//[^\n]*|(?s:/\*.*?\*/)"#).unwrap());
    static COMMAS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"("(?:[^"\\]|\\.)*")|,(\s*[}\]])"#).unwrap());
    parse(COMMAS.replace_all(&REMARKS.replace_all(text, "$1"), "$1$2").as_bytes())
}

/// The bytes with lone halves of surrogate pairs replaced, or None if there are none.
fn mended(bytes: &[u8]) -> Option<Vec<u8>> {
    let unit = |at: usize| -> Option<u16> {
        let hex = bytes.get(at..at + 6)?.strip_prefix(b"\\u")?;
        u16::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
    };
    let (mut out, mut i, mut changed) = (Vec::with_capacity(bytes.len()), 0, false);
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        let length = match unit(i) {
            Some(0xd800..0xdc00) if matches!(unit(i + 6), Some(0xdc00..0xe000)) => 12,
            Some(0xd800..0xe000) => {
                out.extend_from_slice(b"\\ufffd");
                (i, changed) = (i + 6, true);
                continue;
            }
            Some(_) => 6,
            None => 2,
        };
        out.extend_from_slice(&bytes[i..bytes.len().min(i + length)]);
        i += length;
    }
    changed.then_some(out)
}

/// All of one look for scripts. `at`: when that was, in Unix seconds; `time` is what the clock on the wall said.
pub fn snapshot(look: &crate::model::Snapshot) -> String {
    let mut all = serde_json::Map::from_iter([("at".to_owned(), Value::from(crate::clock::now() as i64))]);
    if let Ok(Value::Object(look)) = serde_json::to_value(look) {
        all.extend(look);
    }
    printed(&all, true)
}

/// JSON on one line, or for people to read, with nothing in it that a terminal obeys or does not show.
pub fn printed(value: &impl serde::Serialize, pretty: bool) -> String {
    let text = if pretty { serde_json::to_string_pretty(value) } else { serde_json::to_string(value) }.unwrap_or_default();
    if text.is_ascii() && !text.contains('\x7f') {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '\n' || shows(c) {
            out.push(c);
        } else {
            c.encode_utf16(&mut [0; 2]).iter().for_each(|half| out.push_str(&format!("\\u{half:04x}")));
        }
    }
    out
}

/// What Python calls truth: not null, false, 0, "" or empty.
pub fn is_some(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// A value as text; nothing for null.
pub fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The text under a key, empty if there is none.
pub fn str_of<'a>(d: &'a Value, key: &str) -> &'a str {
    d[key].as_str().unwrap_or("")
}

pub fn list<'a>(v: &'a Value) -> impl DoubleEndedIterator<Item = &'a Value> + 'a {
    v.as_array().into_iter().flatten()
}

/// The time a record carries, if it is one.
pub fn stamp<'a>(d: &'a Value, key: &str) -> Option<&'a str> {
    d[key].as_str().filter(|at| crate::clock::is_stamp(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_printed_steers_no_terminal() {
        // Letters that no screen shows may be meant for a model that is given the text.
        let odd = serde_json::json!({"a": "x\u{9b}31m\u{202e}\u{7f} – ş\u{e0041}\u{3164}😀"});
        let text = printed(&odd, false);
        assert_eq!(text, r#"{"a":"x\u009b31m\u202e\u007f – ş\udb40\udc41\u3164😀"}"#);
        assert_eq!(parse(text.as_bytes()).unwrap(), odd);
        assert_eq!(parse(printed(&odd, true).as_bytes()).unwrap(), odd);
    }

    #[test]
    fn settings_may_have_remarks() {
        let text = r#"{ // mine
            "$schema": "https://a.example/x", /* "a": 1,
            "b": 2 */ "c": ["say \"//\", ok", 3,], // }
        }"#;
        assert_eq!(parse_settings(text).unwrap(), serde_json::json!({"$schema": "https://a.example/x", "c": ["say \"//\", ok", 3]}));
        assert!(parse_settings("{ // }").is_none());
    }

    #[test]
    fn half_an_emoji_does_not_cost_the_record() {
        assert_eq!(
            parse(br#"{"a":"x\ud83d","b":"\ud83d\ude00 \\ud83d \n"}"#).unwrap(),
            serde_json::json!({"a": "x\u{fffd}", "b": "😀 \\ud83d \n"})
        );
        assert_eq!(parse(br#"["\ude00\ud83d"]"#).unwrap(), serde_json::json!(["\u{fffd}\u{fffd}"]));
        for wrong in [&b"oops"[..], b"{\"a\":\"\\", b"", b"\"\\ud8", b"\xff"] {
            assert!(parse(wrong).is_none());
        }
    }
}
