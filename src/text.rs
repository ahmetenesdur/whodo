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

/// Whether a character shows something: not a control, a format sign, one that is drawn as nothing, or a space other than
/// the usual one.
pub fn printable(c: char) -> bool {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{C}\p{Z}\p{Default_Ignorable_Code_Point}]").unwrap());
    match c {
        ' '..='~' | '\u{2010}'..='\u{2027}' | '\u{2500}'..='\u{28ff}' => true,
        c if c.is_ascii() => false,
        c => !HIDDEN.is_match(c.encode_utf8(&mut [0; 4])),
    }
}

/// Whether every terminal draws a character, and draws just that. The empty sign of Braille belongs in graphs; elsewhere it
/// looks like a space.
pub fn shows(c: char) -> bool {
    c != '\u{2800}' && printable(c) && steady(c.encode_utf8(&mut [0; 4])).chars().eq([c])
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

/// A path loses its beginning, for its end tells which file it is; any other text its end.
pub fn clip_path(text: &str, room: usize) -> Cow<'_, str> {
    if cells(text) <= room || !text.contains('/') || text.contains(' ') {
        return clip(text, room);
    }
    let mut used = 1;
    let fits = text.char_indices().rev().take_while(|(_, c)| {
        used += width_of(*c);
        used <= room
    });
    let rest = &text[fits.last().map_or(text.len(), |(i, _)| i)..];
    // From a whole folder on, if there is one.
    Cow::Owned(format!("…{}", rest.find('/').filter(|at| *at + 1 < rest.len()).map_or(rest, |at| &rest[at..])))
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
            c if shows(c) && (width_of(c) > 0 || piled < 2) => {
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

/// A name cut in the middle: its end, often a number, tells similar ones apart. Words stay whole where that costs little.
pub fn shorten(name: &str, room: usize) -> Cow<'_, str> {
    if cells(name) <= room || room < 12 {
        return clip(name, room);
    }
    let is_little = |part: &str| part.chars().count() <= room / 6;
    let tail = name.char_indices().nth(name.chars().count().saturating_sub(room / 3)).map_or(0, |(i, _)| i);
    let end = match name.rfind(',') {
        Some(at) if name[at..].chars().count() <= room / 3 => &name[at..],
        _ if name[..tail].ends_with(' ') => &name[tail..],
        _ => match name[tail..].split_once(' ') {
            Some((part, rest)) if is_little(part) && !rest.trim().is_empty() => rest,
            _ => &name[tail..],
        },
    };
    let start = clip(name, room.saturating_sub(cells(end)));
    let start = start.strip_suffix('…').unwrap_or(&start);
    let start = match start.rsplit_once(' ') {
        Some((words, part)) if !name[start.len()..].starts_with(' ') && is_little(part) && !words.is_empty() => words,
        _ => start,
    };
    let start = start.trim_end();
    let is_word = name[..name.len() - end.len()].ends_with(' ') && cells(start) + 2 + cells(end) <= room;
    Cow::Owned(format!("{start}…{}{end}", if is_word { " " } else { "" }))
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

/// The words of a text in lines of at most `width` cells. With a limit, the last one says that there is more.
pub fn wrap(text: &str, width: usize, limit: Option<usize>) -> Vec<String> {
    let width = width.max(2); // a double-width letter fits
    let (mut lines, mut line, mut used) = (vec![], String::new(), 0);
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        // `(25 min)` stays in one piece.
        let opens = word.starts_with('(') && !word.ends_with(')');
        let rest = words.next_if(|next| opens && next.len() < 8 && next.ends_with(')'));
        let word = &rest.map_or(Cow::Borrowed(word), |rest| Cow::Owned(format!("{word} {rest}")));
        let size = cells(word);
        if used > 0 && (used + 1 + size <= width || size > width && used + 3 <= width) {
            line.push(' ');
            used += 1;
        } else if used > 0 {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        for c in word.chars() {
            let wide = width_of(c);
            if used + wide > width {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(c);
            used += wide;
        }
        if limit.is_some_and(|limit| lines.len() > limit) {
            break;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    let Some(limit) = limit.filter(|limit| lines.len() > *limit) else { return lines };
    lines.truncate(limit);
    if let Some(last) = lines.last_mut().filter(|last| cells(last) + 2 > width) {
        // Behind the last word for which there is room, or within one that fills the line.
        let (mut used, mut word, mut letter) = (0, 0, 0);
        for (at, c) in last.char_indices() {
            if used + 2 <= width {
                letter = at;
                word = if c == ' ' { at } else { word };
            }
            used += width_of(c);
        }
        last.truncate(if word > 0 { word } else { letter });
        last.push_str(if last.is_empty() { "…" } else { " …" });
    } else if let Some(last) = lines.last_mut() {
        last.push_str(" …");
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
            ("a\u{34f}b", "\\u034f"),
            ("a\u{3164}b", "\\u3164"),
            ("a\u{e0100}b", "\\ue0100"),
            ("a\u{2800}b", "\\u2800"),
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
        assert_eq!(shorten("Fix the checkout page, part 12", 20), "Fix the checkout… 12");
        assert_eq!(shorten("KP17 · Bekleyen plan: birleşme kapısı ve son iki", 37), "KP17 · Bekleyen plan:… ve son iki");
        assert_eq!(shorten("review/pull-request-for-the-checkout", 20), "review/pull-r…eckout");
        for name in [
            "Fix the checkout page, part 12",
            "名前 with 全角 letters and a long end",
            "a b c d e f g h i j k l m n o p q",
            &"x".repeat(80),
        ] {
            for room in 1..50 {
                let short = shorten(name, room);
                assert!(cells(&short) <= room && (cells(name) <= room || short.contains('…')), "{room} {short}");
            }
        }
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
        assert_eq!(wrap("one two three", 7, None), ["one two", "three"]);
        assert_eq!(wrap("one two three", 7, Some(1)), ["one …"]);
        assert_eq!(wrap("abcdefghij", 4, None), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("店店店 ab 店", 6, None), ["店店店", "ab 店"]);
        assert_eq!(wrap("abcdefghij", 4, Some(1)), ["ab …"]);
        assert_eq!(wrap("no jobs running (25 min)", 20, None), ["no jobs running", "(25 min)"]);
        assert_eq!(wrap("", 5, None), Vec::<String>::new());
        let long = "x".repeat(2_000_000);
        assert_eq!(wrap(&long, 100, None).len(), 20_000);
    }
}
