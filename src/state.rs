//! What whodo remembers between two starts. Two windows share it.

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::LazyLock;

use serde::Serialize;

use crate::{json, paths};

pub static FILE: LazyLock<PathBuf> = LazyLock::new(|| paths::base("XDG_STATE_HOME", ".local/state").join("state.json"));
pub const SORTS: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct State {
    pub sort: usize,
    pub idle: bool,
    pub alerts: bool,
    /// When a key was pressed last.
    pub last: f64,
    pub lang: String,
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
    })
}

/// Write down what changed. The rest is read again: another window may have changed it.
pub fn save(last: f64, change: impl FnOnce(&mut State)) {
    save_to(&FILE, last, change)
}

fn save_to(path: &std::path::Path, last: f64, change: impl FnOnce(&mut State)) {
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
    if write().is_err() {
        let _ = fs::remove_file(&part);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_windows_keep_each_others_choices() {
        let folder = std::env::temp_dir().join(format!("whodo-state-{}", std::process::id()));
        let path = folder.join("deep/state.json");
        save_to(&path, 9e9, |kept| kept.sort = 2);
        save_to(&path, 8e9, |kept| kept.alerts = true);
        assert_eq!(read(&path).unwrap(), State { sort: 2, idle: false, alerts: true, last: 9e9, lang: String::new() });
        assert_eq!(std::os::unix::fs::MetadataExt::mode(&fs::metadata(&path).unwrap()) & 0o777, 0o600); // nobody else's business
        for broken in ["", "[]", "{\"sort\": \"x\"}", "{\"sort\": -1, \"idle\": 0, \"alerts\": 0}"] {
            fs::write(&path, broken).unwrap();
            assert_eq!(read(&path), None, "{broken}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
