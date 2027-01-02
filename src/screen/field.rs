//! Text that is being typed: a message, what is searched for, or a name for the cat.

use std::ops::Deref;

use super::Key;
use crate::canvas::{Canvas, Color, wide};
use crate::text::{broken, clip, printable, visible, width_of};

/// The text, and where in it the next letter goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    text: String,
    at: usize,
}

impl Deref for Field {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl From<&str> for Field {
    fn from(text: &str) -> Field {
        Field { text: text.into(), at: text.len() }
    }
}

/// Pasted text as one line: a line break must not send anything, and nothing else in it may steer the terminal.
fn pasted(text: &str) -> String {
    text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| *c == ' ' || printable(*c)).collect()
}

impl Field {
    pub fn clear(&mut self) {
        *self = Field::default();
    }

    /// Where the letter before the cursor begins, and where the one behind it ends. Marks stay with their letter.
    fn letters(&self) -> (usize, usize) {
        let (before, rest) = self.text.split_at(self.at);
        let is_letter = |(_, c): &(usize, char)| width_of(*c) > 0;
        let start = before.char_indices().rfind(is_letter).map_or(0, |(i, _)| i);
        let end = rest.char_indices().skip(1).find(is_letter).map_or(self.text.len(), |(i, _)| self.at + i);
        (start, end)
    }

    /// The same for the words.
    fn words(&self) -> (usize, usize) {
        let (before, rest) = self.text.split_at(self.at);
        let gap = rest.len() - rest.trim_start().len();
        let end = rest[gap..].find(' ').map_or(self.text.len(), |i| self.at + gap + i);
        (before.trim_end().rfind(' ').map_or(0, |i| i + 1), end)
    }

    fn add(&mut self, text: &str) {
        self.text.insert_str(self.at, text);
        self.at += text.len();
    }

    fn cut(&mut self, from: usize, to: usize) {
        self.text.replace_range(from..to, "");
        self.at = from;
    }

    /// What a key does to it. Any other key does nothing.
    pub fn press(&mut self, key: &Key) {
        let at = self.at;
        match key {
            Key::Char(c) if printable(*c) => self.add(c.encode_utf8(&mut [0; 4])),
            Key::Paste(text) => self.add(&pasted(text)),
            Key::Backspace => self.cut(self.letters().0, at),
            Key::Delete => self.cut(at, self.letters().1),
            Key::DeleteWord => self.cut(self.words().0, at),
            Key::DeleteBefore => self.cut(0, at),
            Key::DeleteBehind => self.text.truncate(at),
            Key::Clear => self.clear(),
            Key::Left => self.at = self.letters().0,
            Key::Right => self.at = self.letters().1,
            Key::WordLeft => self.at = self.words().0,
            Key::WordRight => self.at = self.words().1,
            Key::Home => self.at = 0,
            Key::End => self.at = self.text.len(),
            _ => {}
        }
    }

    /// The text in lines of at most `room` columns, with nothing hidden in it, and where in them the cursor is.
    pub fn lines(&self, room: usize) -> (Vec<String>, (i32, i32)) {
        let lines = broken(&visible(&self.text), room);
        let mut left = visible(&self.text[..self.at]).len();
        for (y, line) in lines.iter().enumerate() {
            if left < line.len() || y + 1 == lines.len() {
                let x = wide(&line[..left.min(line.len())]);
                return (lines, (y as i32, x));
            }
            left -= line.len();
        }
        (lines, (0, 0))
    }

    /// Draw it behind a label, in one line that ends before column `end`; returns where it ends. What stands around the cursor is in
    /// sight. `hints`: what can be typed there, the longest that fits.
    pub fn draw(&self, c: &mut Canvas, y: i32, x: i32, label: &str, hints: &[&str], end: i32) -> i32 {
        c.put_bold(y, x, label, Color::Head);
        let x = x + wide(label) + 1;
        let room = (end - x - 1).max(1);
        if let Some(hint) = hints.iter().find(|hint| self.is_empty() && wide(hint) <= room) {
            c.put(y, x + 1, hint, Color::Dim);
            c.cursor(y, x);
            return x + 1 + wide(hint);
        }
        let (before, rest) = (visible(&self.text[..self.at]), visible(&self.text[self.at..]));
        let most = if wide(&before) + wide(&rest) <= room || rest.is_empty() { room } else { room * 3 / 4 };
        let mut used = 0;
        let fits = before.char_indices().rev().take_while(|(_, c)| {
            used += width_of(*c) as i32;
            used <= most
        });
        let before = &before[fits.last().map_or(before.len(), |(at, _)| at)..];
        let at = x + wide(before);
        let rest = clip(&rest, (x + room - at).max(0) as usize);
        c.put_bold(y, x, before, Color::Head);
        c.put_bold(y, at, &rest, Color::Head);
        c.cursor(y, at);
        at + wide(&rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with a bar where the cursor is.
    fn after(field: &mut Field, keys: &[Key]) -> String {
        keys.iter().for_each(|key| field.press(key));
        format!("{}|{}", &field.text[..field.at], &field.text[field.at..])
    }

    #[test]
    fn keys_that_every_text_field_has() {
        let mut field = Field::from("run the tests");
        for (keys, expected) in [
            (&[Key::Left, Key::Left, Key::Char('X')][..], "run the tesX|ts"),
            (&[Key::WordLeft, Key::WordLeft, Key::Delete], "run |he tesXts"),
            (&[Key::WordRight, Key::DeleteWord], "run | tesXts"),
            (&[Key::Home, Key::Left, Key::Backspace, Key::WordRight], "run|  tesXts"),
            (&[Key::DeleteBehind, Key::Right, Key::Delete, Key::Paste(" a\tb\n".into())], "run a b |"),
            (&[Key::Left, Key::DeleteBefore, Key::End, Key::Up], " |"),
        ] {
            assert_eq!(after(&mut field, keys), expected);
        }
    }

    #[test]
    fn a_mark_stays_with_its_letter() {
        let mut field = Field::from("ae\u{301}b");
        assert_eq!(after(&mut field, &[Key::Left, Key::Left]), "a|e\u{301}b");
        assert_eq!(after(&mut field, &[Key::Right, Key::Backspace]), "a|b");
    }

    #[test]
    fn where_the_cursor_stands() {
        let mut field = Field::from("one two 店舗");
        assert_eq!(field.lines(8), (vec!["one two ".into(), "店舗".into()], (1, 4)));
        field.press(&Key::WordLeft);
        assert_eq!(field.lines(8).1, (1, 0));
        field.press(&Key::Left);
        assert_eq!(field.lines(8).1, (0, 7));
        // What cannot be drawn is spelled out: nothing is sent that was not seen.
        assert_eq!(Field::from("🇹🇷").lines(40), (vec!["\\u1f1f9\\u1f1f7".into()], (0, 14)));
        assert_eq!(Field::default().lines(40), (vec!["".into()], (0, 0)));
    }

    #[test]
    fn a_long_text_shows_what_is_around_the_cursor() {
        let mut field = Field::from("abcdefghijklmnopqrstuvwxyz");
        let mut draw = |keys: &[Key]| {
            keys.iter().for_each(|key| field.press(key));
            let mut c = Canvas::new(1, 30);
            let end = field.draw(&mut c, 0, 2, "Find:", &["a name or something longer", "a name"], 20);
            (c.grid.text(0).trim_end().to_owned(), c.grid.cursor, end)
        };
        assert_eq!(draw(&[]), ("  Find: pqrstuvwxyz".into(), Some((0, 19)), 19));
        assert_eq!(draw(&[Key::Home]), ("  Find: abcdefghij…".into(), Some((0, 8)), 19));
        assert_eq!(draw(&[Key::Clear]), ("  Find:  a name".into(), Some((0, 8)), 15));
    }
}
