//! Text on a grid of cells: how wide it is, cutting, wrapping, and leaving out what terminals disagree about.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;
use unicode_width::UnicodeWidthChar;

fn wide(c: char) -> bool {
    c.width() == Some(2)
}

/// Text without parts of an emoji on whose width terminals disagree: one such sign would shift the rest of its row.
/// Pictures that are two cells wide everywhere stay.
pub fn steady(text: &str) -> Cow<'_, str> {
    static UNSTEADY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"([\x{a9}-\x{3299}]\x{fe0f}|[\x{1f000}-\x{1f3fa}\x{1f400}-\x{1faff}]\x{fe0f}?) ?",
            r"|[\x{20e3}\x{fe00}-\x{fe0f}\x{1f3fb}-\x{1f3ff}]"
        ))
        .unwrap()
    });
    if text.is_ascii() {
        return Cow::Borrowed(text);
    }
    UNSTEADY.replace_all(text, |m: &regex::Captures| match m.get(1).and_then(|sign| sign.as_str().chars().next()) {
        Some(sign) if wide(sign) => m[0].replace('\u{fe0f}', ""),
        _ => String::new(),
    })
}

/// Whether a character shows something: not a control, a format sign, or a space other than the usual one.
pub fn printable(c: char) -> bool {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{C}\p{Z}]").unwrap());
    match c {
        ' '..='~' | '\u{2010}'..='\u{2027}' | '\u{2500}'..='\u{28ff}' => true,
        c if c.is_ascii() => false,
        c => !HIDDEN.is_match(c.encode_utf8(&mut [0; 4])),
    }
}

pub fn width_of(c: char) -> usize {
    c.width().unwrap_or(1)
}

/// How many cells a text takes on the screen.
pub fn cells(text: &str) -> usize {
    if text.is_ascii() { text.len() } else { steady(text).chars().map(width_of).sum() }
}

pub fn clip(text: &str, room: usize) -> Cow<'_, str> {
    if cells(text) <= room {
        return Cow::Borrowed(text);
    }
    let mut used = 0;
    for (i, c) in text.char_indices() {
        used += cells(c.encode_utf8(&mut [0; 4]));
        if used + 1 > room {
            return Cow::Owned(format!("{}…", &text[..i]));
        }
    }
    Cow::Borrowed(text)
}

/// Text with nothing hidden in it: characters that print nothing, reorder a line, would be left out by `steady` or pile up
/// on another one are spelled out.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut column, mut piled) = (0, 2); // the marks on the latest character; at first there is none to put one on
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' if chars.peek() == Some(&'\n') => continue,
            '\n' => {
                out.push(c);
                (column, piled) = (0, 2);
                continue;
            }
            '\t' => {
                let gap = 4 - column % 4;
                out.extend(std::iter::repeat_n(' ', gap));
                column += gap;
                continue;
            }
            c if printable(c) && steady(c.encode_utf8(&mut [0; 4])).chars().eq([c]) && (width_of(c) > 0 || piled < 2) => {
                piled = if width_of(c) > 0 { 0 } else { piled + 1 };
                out.push(c);
            }
            c if (c as u32) < 256 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push_str(&format!("\\u{:04x}", c as u32)),
        }
        column += 1;
    }
    out
}

/// The first `n` characters.
pub fn first(text: &str, n: usize) -> &str {
    text.char_indices().nth(n).map_or(text, |(i, _)| &text[..i])
}

/// A name cut in the middle: its end, often a number, tells similar ones apart.
pub fn shorten(name: &str, room: usize) -> Cow<'_, str> {
    if cells(name) <= room || room < 12 {
        return clip(name, room);
    }
    let count = name.chars().count();
    let tail = &name[name.char_indices().nth(count.saturating_sub(room / 3)).map_or(0, |(i, _)| i)..];
    let end = match name.rfind(',') {
        Some(at) if name[at..].chars().count() <= room / 3 => &name[at..],
        _ => tail,
    };
    Cow::Owned(format!("{}{end}", clip(name, room.saturating_sub(cells(end)))))
}

/// Text on one line, with single spaces.
pub fn joined(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Lower case without Turkish letters, so `isaret` finds `İşaret`. One character stays one.
pub fn fold(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'İ' | 'I' | 'ı' => 'i',
            'Ş' | 'ş' => 's',
            'Ğ' | 'ğ' => 'g',
            'Ü' | 'ü' => 'u',
            'Ö' | 'ö' => 'o',
            'Ç' | 'ç' => 'c',
            c => c.to_lowercase().next().unwrap_or(c),
        })
        .collect()
}

/// `openai codex` -> `Openai Codex`.
pub fn titled(text: &str) -> String {
    let mut inside = false;
    text.chars()
        .flat_map(|c| {
            let start = !inside;
            inside = c.is_alphabetic();
            if start { c.to_uppercase().collect::<Vec<_>>() } else { c.to_lowercase().collect() }
        })
        .collect()
}

const MORE: &str = " …";

/// A line in parts of at most `room` cells, broken behind a space where there is one. Together they are the line.
pub fn broken(line: &str, room: usize) -> Vec<String> {
    let mut parts = vec![];
    let (mut start, mut used, mut space) = (0, 0, None); // of the part; behind its latest space, and the cells up to there
    for (i, c) in line.char_indices() {
        let width = width_of(c);
        while used + width > room && i > start {
            // Once behind the space; if that is still too much, right here.
            let (end, cells) = space.unwrap_or((i, used));
            parts.push(line[start..end].to_owned());
            (start, used, space) = (end, used - cells, None);
        }
        used += width;
        if c == ' ' {
            space = Some((i + 1, used));
        }
    }
    parts.push(line[start..].to_owned());
    parts
}

/// Lines of at most `width` characters. With a limit, the last one says that there is more. Without `drop_spaces` every
/// space stays, so that a command reads as it was written.
pub fn wrap(text: &str, width: usize, limit: Option<usize>, drop_spaces: bool) -> Vec<String> {
    use std::ops::Range;
    let is_space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r');
    let width = width.max(1);
    let text: Vec<char> = text.chars().map(|c| if is_space(c) { ' ' } else { c }).collect();
    // Words and the spaces between them, the next one last.
    let mut chunks: Vec<Range<usize>> = vec![];
    for (i, c) in text.iter().enumerate() {
        match chunks.last_mut() {
            Some(chunk) if (text[chunk.start] == ' ') == (*c == ' ') => chunk.end = i + 1,
            _ => chunks.push(i..i + 1),
        }
    }
    chunks.reverse();
    let blank = |chunk: &Range<usize>| text[chunk.clone()].iter().all(|c| c.is_whitespace());
    let line = |chunks: &[Range<usize>]| chunks.iter().flat_map(|chunk| &text[chunk.clone()]).collect::<String>();
    let mut lines: Vec<String> = vec![];
    while let Some(next) = chunks.last() {
        if drop_spaces && !lines.is_empty() && blank(next) {
            chunks.pop();
        }
        let (mut current, mut used) = (Vec::<Range<usize>>::new(), 0);
        while let Some(chunk) = chunks.pop_if(|chunk| used + chunk.len() <= width) {
            used += chunk.len();
            current.push(chunk);
        }
        if let Some(chunk) = chunks.last_mut().filter(|chunk| chunk.len() > width) {
            let at = chunk.start + width - used;
            current.push(chunk.start..at);
            chunk.start = at;
            used = width;
        }
        if drop_spaces && let Some(chunk) = current.pop_if(|chunk| blank(chunk)) {
            used -= chunk.len();
        }
        if current.is_empty() {
            continue;
        }
        let ends = chunks.is_empty() || drop_spaces && chunks.len() == 1 && blank(&chunks[0]);
        if limit.is_none_or(|limit| lines.len() + 1 < limit) || ends && used <= width {
            lines.push(line(&current));
            continue;
        }
        let more = MORE.chars().count();
        while let Some(chunk) = current.last() {
            if !blank(chunk) && used + more <= width {
                lines.push(line(&current) + MORE);
                return lines;
            }
            used -= chunk.len();
            current.pop();
        }
        if let Some(last) = lines.last_mut() {
            let kept = last.trim_end();
            if kept.chars().count() + more <= width {
                *last = format!("{kept}{MORE}");
                return lines;
            }
        }
        lines.push(MORE.trim_start().into());
        return lines;
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_do_not_shift_a_row() {
        for (text, drawn, width) in [
            ("🖥️ Mac", "Mac", 3),
            ("🖥 Mac", "Mac", 3),
            ("⚠️ Mac", "Mac", 3),
            ("🎉 done", "🎉 done", 7),
            ("☕️ tea", "☕ tea", 6),
            ("👍🏽 ok", "👍 ok", 5),
            ("🇹🇷 tr", "tr", 2),
            ("1️⃣ x", "1 x", 3),
            ("e\u{301}te", "e\u{301}te", 3),
            ("店舗", "店舗", 4),
            ("● ▲ ✓ ◐", "● ▲ ✓ ◐", 7),
        ] {
            assert_eq!((&*steady(text), cells(text), cells(drawn)), (drawn, width, width), "{text}");
        }
    }

    #[test]
    fn a_request_shows_every_character() {
        for (hidden, shown) in [
            ("rm \u{202e}ab", "\\u202e"),
            ("a\u{200b}b", "\\u200b"),
            ("a\u{fe0f}b", "\\ufe0f"),
            ("\u{1f5a5}", "\\u1f5a5"),
            ("a\x1b[2J", "\\x1b"),
            ("a\rb", "\\x0d"),
            ("a\u{a0}b", "\\xa0"),
        ] {
            let seen = visible(hidden);
            assert!(seen.contains(shown), "{seen}");
            assert_eq!(steady(&seen), seen);
        }
        assert_eq!(visible("çığ 店 é\n🎉"), "çığ 店 é\n🎉");
        assert_eq!(visible("a\tb\r\n\tc"), "a   b\n    c");
        assert_eq!(visible("e\u{301}\u{302}\u{303}x\n\u{301}"), "e\u{301}\u{302}\\u0303x\n\\u0301");
    }

    #[test]
    fn cutting() {
        assert_eq!(clip("店舗店舗", 5), "店舗…");
        assert_eq!(clip("abc", 3), "abc");
        assert_eq!(clip("abc", 0), "…");
        assert_eq!(shorten("Fix the checkout page, part 12", 20), "Fix the check…art 12");
        assert_eq!(shorten("Fix the checkout page, 12", 20), "Fix the checkou…, 12");
        assert_eq!(first("çığ", 2), "çı");
        assert_eq!(titled("openai CODEX-x"), "Openai Codex-X");
    }

    #[test]
    fn breaking_hides_nothing() {
        let mixed = "店".repeat(28) + &"e\u{301}".repeat(28);
        let carried = format!(" {}漢漢", "a".repeat(27));
        for line in [mixed.as_str(), carried.as_str(), "", " ", "ab cd  efghijklmnop q", &"x".repeat(99), &"a ".repeat(50), "   lead"] {
            for room in [2, 10, 28] {
                let parts = broken(line, room);
                assert_eq!(parts.concat(), line);
                assert!(parts.iter().all(|part| cells(part) <= room), "{parts:?}");
            }
        }
        assert_eq!(broken("git push origin", 9), ["git push ", "origin"]);
    }

    #[test]
    fn wrapping() {
        assert_eq!(wrap("one two three", 7, None, true), ["one two", "three"]);
        assert_eq!(wrap("one two three", 7, Some(1), true), ["one …"]);
        assert_eq!(wrap("abcdefghij", 4, None, true), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("a  b", 2, None, false).concat(), "a  b");
        assert_eq!(wrap("", 5, None, true), Vec::<String>::new());
        let long = "x".repeat(2_000_000);
        assert_eq!(wrap(&long, 100, None, false).len(), 20_000);
    }
}
