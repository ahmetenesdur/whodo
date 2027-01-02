//! What whodo remembers between two starts. Two windows share it.

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::LazyLock;

use serde::Serialize;

use crate::text::{shows, width_of};
use crate::{json, paths};

pub static FILE: LazyLock<PathBuf> = LazyLock::new(|| paths::base("XDG_STATE_HOME", ".local/state").join("state.json"));
pub const SORTS: usize = 4;
/// How many endings are remembered.
const READ: usize = 200;
/// How many columns a name for the cat can have, so that it fits into a sentence.
pub const LONGEST: usize = 16;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct State {
    pub sort: usize,
    pub idle: bool,
    pub alerts: bool,
    /// When a key was pressed last.
    pub last: f64,
    pub lang: String,
    /// The name that the user has given to the cat; empty: it is to have none.
    pub cat: Option<String>,
    /// What he has read of how agents ended, the latest last: numbers that stand for it, for no words of an agent are kept.
    pub read: Vec<u64>,
}

impl State {
    pub fn learned(&mut self, read: Vec<u64>) {
        self.read.extend(read);
        self.read.drain(..self.read.len().saturating_sub(READ));
    }
}

/// What of a text can be a name for the cat: the beginning, without anything that would not be seen.
pub fn name_in(text: &str) -> String {
    // The screen draws a letter with two marks on it, and none without a letter.
    let (mut name, mut used, mut marks) = (String::new(), 0, 2);
    for c in text.chars().filter(|c| shows(*c)) {
        match width_of(c) {
            _ if c == ' ' && name.is_empty() => continue,
            0 if marks == 2 => continue,
            0 => marks += 1,
            width => (used, marks) = (used + width, 0),
        }
        if used > LONGEST {
            break;
        }
        name.push(c);
    }
    name
}

pub fn load() -> State {
    read(&FILE).unwrap_or_default()
}

fn read(path: &std::path::Path) -> Option<State> {
    let kept = json::parse(&fs::read(path).ok()?)?;
    Some(State {
        sort: kept.get("sort")?.as_u64()? as usize % SORTS,
        idle: json::is_some(kept.get("idle")?),
        alerts: json::is_some(kept.get("alerts")?),
        last: kept["last"].as_f64().filter(|at| at.is_finite()).unwrap_or(0.0),
        lang: json::str_of(&kept, "lang").into(),
        cat: kept["cat"].as_str().map(name_in),
        read: json::list(&kept["read"]).filter_map(|number| number.as_u64()).collect(),
    })
}

/// Write down what changed; false if that cannot be done. The rest is read again: another window may have changed it.
pub fn save(last: f64, change: impl FnOnce(&mut State)) -> bool {
    save_to(&FILE, last, change)
}

fn save_to(path: &std::path::Path, last: f64, change: impl FnOnce(&mut State)) -> bool {
    let mut kept = read(path).unwrap_or_default();
    change(&mut kept);
    kept.last = kept.last.max(last);
    let part = path.with_extension(format!("json.{}", std::process::id()));
    // Put there at once, so a crash or a second window never leaves half a file. If it fails, the choice still holds
    // until the screen closes.
    let write = || -> std::io::Result<()> {
        fs::create_dir_all(path.parent().unwrap_or(path))?;
        let _ = fs::remove_file(&part);
        let mut file = fs::File::options().write(true).create_new(true).mode(0o600).open(&part)?;
        file.write_all(&serde_json::to_vec(&kept)?)?;
        fs::rename(&part, path)
    };
    write().inspect_err(|_| drop(fs::remove_file(&part))).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_windows_keep_each_others_choices() {
        let folder = std::env::temp_dir().join(format!("whodo-state-{}", std::process::id()));
        let path = folder.join("deep/state.json");
        assert!(save_to(&path, 9e9, |kept| kept.sort = 2));
        save_to(&path, 8e9, |kept| kept.alerts = true);
        save_to(&path, 7e9, |kept| kept.cat = Some("Luna".into()));
        save_to(&path, 7e9, |kept| kept.learned((0..READ as u64).collect()));
        save_to(&path, 7e9, |kept| kept.learned(vec![u64::MAX]));
        let numbers = (1..READ as u64).chain([u64::MAX]).collect();
        let kept = State { sort: 2, idle: false, alerts: true, last: 9e9, lang: String::new(), cat: Some("Luna".into()), read: numbers };
        assert_eq!(read(&path).unwrap(), kept);
        assert_eq!(std::os::unix::fs::MetadataExt::mode(&fs::metadata(&path).unwrap()) & 0o777, 0o600); // nobody else's business
        for broken in ["", "[]", "{\"sort\": \"x\"}", "{\"sort\": -1, \"idle\": 0, \"alerts\": 0}"] {
            fs::write(&path, broken).unwrap();
            assert_eq!(read(&path), None, "{broken}");
        }
        fs::write(folder.join("file"), "").unwrap();
        assert!(!save_to(&folder.join("file/state.json"), 1.0, |_| {})); // no folder can be there
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_name_for_the_cat_is_seen_and_fits() {
        assert_eq!(name_in(" Miss Kitty\u{202e}\u{1b}[2J"), "Miss Kitty[2J");
        assert_eq!(name_in("🇹🇷\u{200d}"), ""); // terminals disagree about flags, so they are never drawn
        assert_eq!(name_in("🇹🇷 ABCDEFGHIJKLMNOPQ"), "ABCDEFGHIJKLMNOP");
        assert_eq!(name_in(&"名".repeat(20)).chars().count(), 8);
        assert_eq!(name_in(&"e\u{302}\u{301}".repeat(20)), "e\u{302}\u{301}".repeat(16));
        assert_eq!(name_in(&("\u{301}a".to_owned() + &"\u{301}".repeat(99) + "b")), "a\u{301}\u{301}b");
    }
}
