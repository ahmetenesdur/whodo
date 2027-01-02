//! ~/.config/whodo/config.ini: other machines, and names for the jobs of the user's own projects.

use std::fs;
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::lang::{lang, tx};
use crate::out::{note, say};
use crate::{paths, tf};

pub static FILE: LazyLock<PathBuf> = LazyLock::new(|| paths::base("XDG_CONFIG_HOME", ".config").join("config.ini"));
const EXAMPLE: &str = include_str!("example.ini");
const KEYS: [(&str, &[&str]); 3] = [
    ("load", &["match", "name", "name.tr", "about", "about.tr"]),
    ("wait", &["match", "name", "name.tr"]),
    ("machine", &["ssh", "name", "may-be-off", "watch-only"]),
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// Any of these texts in a command line makes the rule apply.
    #[serde(rename = "match")]
    pub signs: Vec<String>,
    pub name: String,
    pub about: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MachineRule {
    pub name: String,
    pub ssh: String,
    /// Nobody has to worry when it does not answer.
    #[serde(default)]
    pub may_be_off: bool,
    /// Its agents get no message and no answer from here.
    #[serde(default)]
    pub watch_only: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    pub load: Vec<Rule>,
    pub wait: Vec<Rule>,
    pub machine: Vec<MachineRule>,
    /// Not from the file: find out only who needs the user, and look less often.
    #[serde(default)]
    pub frugal: bool,
}

static RULES: OnceLock<Rules> = OnceLock::new();

/// The rules of this run; none until they are set.
pub fn rules() -> &'static Rules {
    static NONE: Rules = Rules { load: vec![], wait: vec![], machine: vec![], frugal: false };
    RULES.get().unwrap_or(&NONE)
}

pub fn set(rules: Rules) {
    let _ = RULES.set(rules);
}

/// The first rule that matches a command line.
pub fn rule_for<'a>(rules: &'a [Rule], args: &str) -> Option<&'a Rule> {
    rules.iter().find(|rule| rule.signs.iter().any(|sign| args.contains(sign.as_str())))
}

/// When the user's file was changed last, and when it had been when this program read it.
pub fn changed() -> Option<SystemTime> {
    FILE.metadata().and_then(|about| about.modified()).ok()
}
static KNOWN: OnceLock<Option<SystemTime>> = OnceLock::new();

/// Whether the file is another one since this program goes by it.
pub fn is_changed() -> bool {
    KNOWN.get().is_some_and(|known| *known != changed())
}

/// Go by the user's file from now on.
pub fn load(frugal: bool) -> Result<(), String> {
    KNOWN.get_or_init(changed); // before it is read: a change meanwhile is one
    set(Rules { frugal, ..read()? });
    Ok(())
}

/// The rules in the user's file; a missing one is fine.
pub fn read() -> Result<Rules, String> {
    parse(&held(&FILE)?, Rules::default())
}

/// What a file holds: nothing if it is not there.
fn held(path: &Path) -> Result<String, String> {
    let read = || {
        let (mut file, mut text) = (fs::File::open(path)?, String::new());
        let _ = file.lock_shared(); // another whodo may be writing
        file.read_to_string(&mut text).map(|_| text)
    };
    read().or_else(|e: io::Error| match e.kind() {
        ErrorKind::NotFound => Ok(String::new()),
        ErrorKind::IsADirectory => Err(tx("It is a folder. Move it away, then run: whodo --init-config").into()),
        ErrorKind::PermissionDenied => Err(tx("whodo is not allowed to read it").into()),
        ErrorKind::InvalidData => Err(tx("It is no text in UTF-8").into()),
        _ => Err(reason(&e)),
    })
}

/// What the user's file holds, and what it would hold after a change. `change` gets what is there now, for that may be newer than
/// what this program knows, and can refuse; whodo never writes what it could not read.
pub fn changed_by(change: impl Fn(&str) -> Result<String, String>) -> Result<(String, String), String> {
    let old = held(&FILE)?;
    let new = change(&old)?;
    parse(&new, Rules::default()).map(|_| (old, new))
}

/// The same, and write it. If somebody else saves the file meanwhile, the change is made to what he has written.
pub fn change(change: impl Fn(&str) -> Result<String, String>) -> Result<(), String> {
    for _ in 0..9 {
        let (old, new) = changed_by(&change)?;
        match replace(&FILE, &old, &new) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(e) => return Err(tf!("Could not write %s: %s", FILE.display().to_string(), reason(&e))),
        }
    }
    Err(tf!("Nothing was written: something else changes %s all the time", FILE.display().to_string()))
}

/// A copy of a text beside the file that is to get it: so there is room for it, and it is not lost if the power goes in the middle of
/// that. It goes with this value.
struct Copy(PathBuf);

impl Copy {
    fn of(text: &str, path: &Path) -> io::Result<Copy> {
        let folder = path.parent().unwrap_or(path);
        fs::create_dir_all(folder)?;
        let mode = if path.exists() { 0o600 } else { 0o666 }; // others may not be allowed to read that one
        let mut number = 0;
        loop {
            let beside = folder.join(format!(".config.ini.{}.{number}", std::process::id()));
            match fs::File::options().write(true).create_new(true).mode(mode).open(&beside) {
                Ok(mut file) => {
                    let copy = Copy(beside);
                    file.write_all(text.as_bytes())?;
                    return file.sync_all().map(|()| copy);
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists && number < 99 => number += 1, // whoever that belongs to
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Write a file. False, and nothing is written, if it holds something else than `old` by now. It stays the same file: with its links,
/// its owner, its rights, and whatever else the user has given it.
fn replace(path: &Path, old: &str, new: &str) -> io::Result<bool> {
    let copy = match Copy::of(new, path) {
        Err(e) if e.kind() == ErrorKind::PermissionDenied => None, // the folder is not his, but the file may be
        copy => Some(copy?),
    };
    let mut file = match fs::File::options().read(true).write(true).create(old.is_empty()).truncate(false).open(path) {
        Err(e) if e.kind() == ErrorKind::NotFound && !old.is_empty() => return Ok(false), // somebody has taken it away
        file => file?,
    };
    let _ = file.lock(); // another whodo may be at it; where a file system has no locks, that has to do
    let mut now = String::new();
    file.read_to_string(&mut now)?;
    // An editor may have put another file in its place.
    let place = |about: io::Result<fs::Metadata>| about.map(|about| (about.dev(), about.ino()));
    if now != old || place(fs::metadata(path))? != place(file.metadata())? {
        return Ok(false);
    }
    let length = old.len().max(new.len());
    let mut write = |text: &str| {
        // Whoever reads it meanwhile finds empty lines behind the new text, and no rest of the old one.
        file.rewind()?;
        file.write_all((text.to_owned() + &"\n".repeat(length - text.len())).as_bytes())?;
        file.set_len(text.len() as u64)?;
        file.sync_all()
    };
    let Err(e) = write(new) else { return Ok(true) };
    match (write(old), copy) {
        // The disk takes nothing any more, and nobody knows what is in the file now.
        (Err(_), Some(copy)) => {
            let kept = std::mem::ManuallyDrop::new(copy);
            Err(io::Error::other(tf!("%s. What was to be in it is here: %s", reason(&e), kept.0.display().to_string())))
        }
        _ => Err(e),
    }
}

/// Write a file that is not there, and never over one that somebody else has made a moment ago.
fn create(path: &Path, text: &str) -> io::Result<()> {
    if fs::symlink_metadata(path).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    let copy = Copy::of(text, path)?;
    // At once, for somebody may read it or write into it a moment later.
    fs::hard_link(&copy.0, path).or_else(|e| match e.kind() {
        ErrorKind::AlreadyExists => Err(e),
        _ if fs::symlink_metadata(path).is_ok() => Err(ErrorKind::AlreadyExists.into()),
        _ => fs::rename(&copy.0, path), // a file system without links
    })
}

struct Section {
    title: String,
    /// The line that it begins with, from 0.
    line: usize,
    values: Vec<(String, String)>,
}

/// The sections of an ini file. An indented line goes on with the value above it; `#` starts a comment line.
fn sections(text: &str) -> Result<Vec<Section>, String> {
    let mut found: Vec<Section> = vec![];
    let mut indent = None; // of the last setting; None where nothing can go on
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let words = line.trim();
        if words.is_empty() || words.starts_with('#') {
            continue;
        }
        let place = line.len() - line.trim_start().len();
        if indent.is_some_and(|indent| place > indent) {
            if let Some((_, value)) = found.last_mut().and_then(|s| s.values.last_mut()) {
                value.push('\n');
                value.push_str(words);
            }
            continue;
        }
        if let Some(title) = words.strip_prefix('[').and_then(|rest| Some(rest.rsplit_once(']')?.0)) {
            if found.iter().any(|s| s.title == title) {
                return Err(tf!("line %d: '%s' appears twice", i + 1, words));
            }
            found.push(Section { title: title.into(), line: i, values: vec![] });
            indent = None;
            continue;
        }
        let (Some(section), Some((key, value))) = (found.last_mut(), words.split_once('=').filter(|(key, _)| !key.trim().is_empty()))
        else {
            return Err(tf!("line %d: expected a [section] or name = value", i + 1));
        };
        if section.values.iter().any(|(known, _)| known == key.trim()) {
            return Err(tf!("line %d: '%s' appears twice", i + 1, key.trim()));
        }
        section.values.push((key.trim().into(), value.trim().into()));
        indent = Some(place);
    }
    Ok(found)
}

/// As in other ini files, what [DEFAULT] says holds for every section that says nothing else.
fn completed(mut found: Vec<Section>) -> Vec<Section> {
    let common = found.iter().position(|s| s.title == "DEFAULT").map_or(vec![], |at| found.remove(at).values);
    for section in &mut found {
        let is_new = |(key, _): &&(String, String)| !section.values.iter().any(|(own, _)| own == key);
        let more: Vec<_> = common.iter().filter(is_new).cloned().collect();
        section.values.extend(more);
    }
    found
}

/// Add what a configuration says to these rules. A mistake is told with its place.
pub fn parse(text: &str, mut rules: Rules) -> Result<Rules, String> {
    for Section { title, values, .. } in completed(sections(text)?) {
        let (kind, label) = title.split_once('.').unwrap_or((&title, ""));
        let Some((_, keys)) = KEYS.iter().find(|(name, _)| *name == kind && !label.is_empty()) else {
            return Err(tf!("[%s]: use [load.NAME], [wait.NAME] or [machine.NAME]", &title));
        };
        let value = |key: &str| values.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v.trim());
        if let Some((key, _)) = values.iter().find(|(key, _)| !keys.contains(&key.as_str())) {
            return Err(tf!("[%s]: unknown setting '%s'; valid settings: %s", &title, key, keys.join(", ")));
        }
        let needed: &[&str] = if kind == "machine" { &["ssh"] } else { &["match", "name"] };
        if let Some(key) = needed.iter().find(|key| value(key).is_empty()) {
            return Err(tf!("[%s]: '%s' is missing", &title, *key));
        }
        if kind == "machine" {
            let ssh = value("ssh");
            let name = if value("name").is_empty() { label } else { value("name") };
            // No address has such signs, and the user's own configuration may hand it to a shell.
            let is_odd = |c: char| c.is_whitespace() || c.is_control() || "$`\"'\\;&|<>(){}*?!#".contains(c);
            if ssh.starts_with('-') || ssh.contains(is_odd) {
                return Err(tf!(
                    "[%s]: '%s' takes one name or address, as in ssh NAME. Ports and keys belong in ~/.ssh/config",
                    &title,
                    "ssh"
                ));
            }
            let is_set = |key: &str| match value(key) {
                "yes" => Ok(true),
                "no" | "" => Ok(false),
                _ => Err(tf!("[%s]: '%s' takes yes or no", &title, key)),
            };
            let (may_be_off, watch_only) = (is_set("may-be-off")?, is_set("watch-only")?);
            if crate::canvas::wide(name) > 40 {
                return Err(tf!("[%s]: the name is too long; at most 40 columns", &title)); // questions show all of it
            }
            // This computer's name, in every language: the user may change it any time.
            if ["here", "burada"].contains(&name) || rules.machine.iter().any(|m| m.name == name) {
                return Err(tf!("[%s]: another machine is already called '%s'", &title, name));
            }
            rules.machine.push(MachineRule { name: name.into(), ssh: ssh.into(), may_be_off, watch_only });
            continue;
        }
        let local = |key: &str| {
            let own = value(&format!("{key}.{}", lang().code()));
            if own.is_empty() { value(key).to_owned() } else { own.to_owned() }
        };
        let signs = value("match").lines().map(|sign| sign.trim().to_owned()).filter(|sign| !sign.is_empty()).collect();
        let rule = Rule { signs, name: local("name"), about: local("about") };
        if kind == "load" { rules.load.push(rule) } else { rules.wait.push(rule) }
    }
    Ok(rules)
}

/// The same text without the section of a machine, if it has one. What stands right above the next section belongs to that one.
pub fn without(text: &str, machine: &str) -> Option<String> {
    let name_of = |section: &Section| {
        let label = section.title.strip_prefix("machine.")?;
        let own = section.values.iter().find(|(key, value)| key == "name" && !value.trim().is_empty());
        Some(own.map_or(label, |(_, value)| value.trim()).to_owned())
    };
    let all = sections(text).ok()?;
    let begins: Vec<usize> = all.iter().map(|section| section.line).collect();
    let start = completed(all).iter().find(|section| name_of(section).as_deref() == Some(machine))?.line;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut end = begins.into_iter().find(|line| *line > start).unwrap_or(lines.len());
    if end < lines.len() {
        while end > start + 1 && lines[end - 1].trim().starts_with('#') {
            end -= 1;
        }
    }
    let (before, after) = (lines[..start].concat(), lines[end..].concat());
    Some(if after.trim().is_empty() && !before.trim().is_empty() { before.trim_end().to_owned() + "\n" } else { before + &after })
}

/// An error of the system without the number behind it.
pub fn reason(e: &io::Error) -> String {
    let text = e.to_string();
    text.split(" (os error").next().unwrap_or_default().to_owned()
}

/// `whodo --init-config`; returns the exit code.
pub fn write_example() -> i32 {
    let place = FILE.display().to_string();
    let why = match create(&FILE, EXAMPLE) {
        Ok(()) => {
            say(tf!("Written: %s", place));
            return 0;
        }
        Err(_) if FILE.is_dir() => tx("It is a folder. Move it away, then run: whodo --init-config").to_owned(),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            say(tf!("Already exists, not changed: %s", place) + ". " + tx("What it can have in it:") + "\n\n" + EXAMPLE.trim_end());
            return 0;
        }
        Err(e) => reason(&e),
    };
    note(format!("whodo: {}", tf!("Could not write %s: %s", place, why)));
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Rules, String> {
        crate::lang::set(crate::lang::Lang::En);
        parse(text, Rules::default())
    }

    #[test]
    fn the_example_works_once_uncommented() {
        assert_eq!(read(EXAMPLE), Ok(Rules::default()));
        let mut kept = String::new();
        let mut inside = false;
        for line in EXAMPLE.lines() {
            inside = line.starts_with("# [") || inside && line.starts_with("# ");
            if inside {
                kept += line.trim_start_matches('#').strip_prefix(' ').unwrap_or("");
                kept.push('\n');
            }
        }
        let rules = read(&kept).unwrap();
        assert_eq!((rules.load.len(), rules.machine[0].ssh.as_str()), (1, "me@server.example.com"));
        assert_eq!(rules.wait[0].signs, ["scripts/take-turn.sh", "/flock"]);
        assert_eq!(rule_for(&rules.wait, "bash /usr/bin/flock x").unwrap().name, "Waiting to run tests");
        assert!(rule_for(&rules.wait, "bash").is_none());
    }

    #[test]
    fn what_other_ini_files_allow() {
        let rules = read("[DEFAULT]\nname = Build\n[load.a] # local\nmatch = x\n[load.b]\nmatch = y\nname = Other\n").unwrap();
        assert_eq!((rules.load[0].name.as_str(), rules.load[1].name.as_str()), ("Build", "Other"));
    }

    #[test]
    fn a_machine_is_taken_out_and_nothing_else() {
        let text = "# mine\n[load.x]\nmatch = a\nname = one\n\n[machine.one]\nssh = me@one # not a comment\n\n# the big one\n[machine.b]\nname = two\nssh = b\n";
        let rest = without(text, "one").unwrap();
        assert_eq!(rest, "# mine\n[load.x]\nmatch = a\nname = one\n\n# the big one\n[machine.b]\nname = two\nssh = b\n");
        assert_eq!(without(&rest, "two").unwrap(), "# mine\n[load.x]\nmatch = a\nname = one\n\n# the big one\n");
        // Its label is not its name where it has another one.
        assert_eq!([without(text, "b"), without(text, "x"), without("", "x")], [None, None, None]);
        assert_eq!(without("[machine.a]\nssh = a", "a").as_deref(), Some(""));
        // The name that all sections have, as far as they have no other.
        let text = "[DEFAULT]\nname = Lab\n[machine.box]\nssh = a\n";
        assert_eq!(without(text, "Lab").as_deref(), Some("[DEFAULT]\nname = Lab\n"));
        assert_eq!(without(text, "box"), None);
        // What only looks like a section belongs to the value above it.
        let text = "[load.a]\nname = A\nmatch = x\n  [machine.box]\n  y\n[DEFAULT]\n[machine.box]\nssh = a\n  [z]\n[load.b]\nname = B\nmatch = z\n";
        let rest = "[load.a]\nname = A\nmatch = x\n  [machine.box]\n  y\n[DEFAULT]\n[load.b]\nname = B\nmatch = z\n";
        assert_eq!(without(text, "box").as_deref(), Some(rest));
    }

    /// A folder for files that are written, gone once the test has ended.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            crate::lang::set(crate::lang::Lang::En);
            let folder = std::env::temp_dir().join(format!("whodo-{name}-{}", std::process::id()));
            fs::create_dir_all(folder.join("deep")).unwrap();
            Folder(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_file_stays_the_same_file() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = Folder::new("config");
        let (file, link) = (folder.0.join("deep/real.ini"), folder.0.join("link.ini"));
        // Two links to where nothing is yet.
        symlink("between.ini", &link).unwrap();
        symlink("deep/real.ini", folder.0.join("between.ini")).unwrap();
        let rights = |mode| fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        let holds = |text: &str| fs::read_to_string(&file).unwrap() == text;
        assert!(replace(&link, "", "one and more").unwrap() && holds("one and more"));
        rights(0o640);
        let before = fs::metadata(&file).unwrap();
        fs::hard_link(&file, folder.0.join("other.ini")).unwrap();
        assert!(replace(&link, "one and more", "two").unwrap() && holds("two") && link.is_symlink());
        let after = fs::metadata(&file).unwrap();
        assert_eq!((after.ino(), after.mode(), after.gid()), (before.ino(), before.mode(), before.gid()));
        assert_eq!(fs::read_to_string(folder.0.join("other.ini")).unwrap(), "two");
        // Somebody else has saved it meanwhile.
        assert!(!replace(&link, "one and more", "three").unwrap() && holds("two"));
        // Nothing stops the one who may do everything.
        // SAFETY: only tells who this is.
        let is_root = unsafe { libc::geteuid() } == 0;
        for mode in [0o400, 0o464, 0o442].into_iter().filter(|_| !is_root) {
            rights(mode);
            assert!(replace(&link, "two", "three").is_err() && holds("two"), "{mode:o}");
        }
        rights(0o600);
        // A new one never takes the place of one that is there.
        assert_eq!(create(&file, "four").unwrap_err().kind(), ErrorKind::AlreadyExists);
        let new = folder.0.join("new/a.ini");
        assert!(holds("two") && create(&new, "five").is_ok() && fs::read_to_string(&new).unwrap() == "five");
        let about = fs::metadata(&new).unwrap();
        assert_eq!((about.nlink(), fs::read_dir(folder.0.join("new")).unwrap().count()), (1, 1));
        // One that somebody has taken away is not made again.
        fs::remove_file(&new).unwrap();
        assert!(!replace(&new, "five", "six").unwrap() && !new.exists());
        assert!(held(&folder.0).unwrap_err().contains("folder") && held(&folder.0.join("none")).unwrap().is_empty());
        fs::write(folder.0.join("odd"), [0xff, 0xfe]).unwrap();
        assert!(held(&folder.0.join("odd")).unwrap_err().contains("UTF-8"));
        // No copy is left behind.
        let names = |folder: PathBuf| fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name()).collect::<Vec<_>>();
        assert!(names(folder.0.clone()).iter().all(|name| !name.to_string_lossy().starts_with('.')));
        // And nothing that somebody else has put there is taken away.
        let taken = folder.0.join(format!(".config.ini.{}.0", std::process::id()));
        fs::write(&taken, "mine").unwrap();
        assert!(replace(&link, "two", "three").unwrap() && holds("three") && fs::read_to_string(&taken).unwrap() == "mine");
    }

    /// Whoever reads it at any moment reads something whole.
    #[test]
    fn a_file_that_gets_shorter_is_never_half_of_both() {
        let folder = Folder::new("shorter");
        let file = folder.0.join("config.ini");
        let (long, short) = ("[machine.a]\nssh = a\n[machine.b]\nssh = b\n", "[machine.b]\nssh = b\n");
        fs::write(&file, long).unwrap();
        let is_over = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !is_over.load(std::sync::atomic::Ordering::Relaxed) {
                    let text = held(&file).unwrap();
                    assert!(text == long || text.trim_end() == short.trim_end(), "{text:?}");
                }
            });
            for _ in 0..30 {
                assert!(replace(&file, long, short).unwrap() && replace(&file, short, long).unwrap());
            }
            is_over.store(true, std::sync::atomic::Ordering::Relaxed);
        });
    }

    /// Two that change it at the same moment both find their change in it.
    #[test]
    fn nobody_writes_over_what_another_one_has_written() {
        let folder = Folder::new("two");
        let file = folder.0.join("config.ini");
        let add = |line: String| {
            loop {
                let old = held(&file).unwrap();
                if replace(&file, &old, &format!("{old}{line}\n")).unwrap() {
                    return;
                }
            }
        };
        std::thread::scope(|scope| {
            for who in 0..4 {
                let add = &add;
                scope.spawn(move || (0..25).for_each(|i| add(format!("{who} {i}"))));
            }
        });
        let text = held(&file).unwrap();
        let mut lines: Vec<&str> = text.lines().collect();
        lines.sort_unstable();
        lines.dedup();
        assert_eq!((lines.len(), text.lines().count()), (100, 100));
    }

    #[test]
    fn what_a_machine_may_be() {
        let of = |more: &str| read(&format!("[machine.x]\nssh = a\n{more}")).map(|rules| rules.machine[0].clone());
        let rule = of("may-be-off = yes\nwatch-only = yes").unwrap();
        assert!(rule.may_be_off && rule.watch_only && of("may-be-off = no") == of(""));
        assert!(of("watch-only = maybe").unwrap_err().contains("'watch-only' takes yes or no"));
    }

    #[test]
    fn mistakes_are_named() {
        for (text, expected) in [
            ("match = x", "line 1"),
            ("[load.x]\nmatch x", "line 2"),
            ("[load.x]\nname = a\nname = b", "'name' appears twice"),
            ("[load.x]\nmatch = a\nname = b\n[load.x]", "twice"),
            ("[lod.x]", "[lod.x]"),
            ("[load]", "[load]"),
            ("[load.x]\nname = a", "'match' is missing"),
            ("[load.x]\nmatch = a\nname =", "'name' is missing"),
            ("[load.x]\nmatch = a\nnam = b", "'nam'"),
            ("[wait.x]\nmatch = a\nname = b\nabout = c", "'about'"),
            ("[machine.x]", "'ssh' is missing"),
            ("[machine.x]\nssh = -oProxyCommand=boom", "takes one name"),
            ("[machine.x]\nssh = a b", "takes one name"),
            ("[machine.x]\nssh = me@x$(id)y", "takes one name"),
            ("[machine.x]\nssh = a\nname = aaaaaaaaaabbbbbbbbbbccccccccccddddddddddx", "too long"),
            ("[machine.here]\nssh = a", "'here'"),
            ("[machine.x]\nssh = a\n[machine.y]\nssh = b\nname = x\n", "'x'"),
        ] {
            let said = read(text).unwrap_err();
            assert!(said.contains(expected), "{said}");
        }
    }
}
