//! ~/.config/whodo/config.ini: other machines, and names for the jobs of the user's own projects.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::sync::{LazyLock, OnceLock};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::lang::{lang, tx};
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
    match fs::read_to_string(&*FILE) {
        Ok(text) => parse(&text, Rules::default()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Rules::default()),
        Err(e) => Err(e.to_string()),
    }
}

struct Section {
    title: String,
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
            found.push(Section { title: title.into(), values: vec![] });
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

/// Add what a configuration says to these rules. A mistake is told with its place.
pub fn parse(text: &str, mut rules: Rules) -> Result<Rules, String> {
    let mut found = sections(text)?;
    // As in other ini files, [DEFAULT] holds for every section that says nothing else.
    let common = found.iter().position(|s| s.title == "DEFAULT").map_or(vec![], |at| found.remove(at).values);
    for Section { title, mut values } in found {
        values.extend(common.iter().filter(|(key, _)| !values.iter().any(|(own, _)| own == key)).cloned().collect::<Vec<_>>());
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

/// The same text without the section of a machine. What stands right above the next section belongs to that one.
pub fn without(text: &str, machine: &str) -> String {
    let name_of = |section: &Section| {
        let label = section.title.strip_prefix("machine.")?;
        let own = section.values.iter().find(|(key, value)| key == "name" && !value.is_empty());
        Some(own.map_or(label, |(_, value)| value).to_owned())
    };
    let found = sections(text).unwrap_or_default();
    let Some(title) = found.iter().find(|section| name_of(section).as_deref() == Some(machine)).map(|section| &section.title) else {
        return text.into();
    };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let is_title = |line: &str| line.trim_start_matches('\u{feff}').trim().starts_with('[');
    let is_it = |line: &str| {
        line.trim_start_matches('\u{feff}').trim().strip_prefix('[').is_some_and(|rest| rest.starts_with(&format!("{title}]")))
    };
    let Some(start) = lines.iter().position(|line| is_it(line)) else { return text.into() };
    let mut end = lines[start + 1..].iter().position(|line| is_title(line)).map_or(lines.len(), |at| start + 1 + at);
    if end < lines.len() {
        while end > start + 1 && lines[end - 1].trim().starts_with('#') {
            end -= 1;
        }
    }
    let (before, after) = (lines[..start].concat(), lines[end..].concat());
    if after.trim().is_empty() && !before.trim().is_empty() { before.trim_end().to_owned() + "\n" } else { before + &after }
}

/// An error of the system without the number behind it.
pub fn reason(e: &std::io::Error) -> String {
    let text = e.to_string();
    text.split(" (os error").next().unwrap_or_default().to_owned()
}

/// `whodo --init-config`; returns the exit code.
pub fn write_example() -> i32 {
    let folder = FILE.parent().unwrap_or(&FILE);
    let made = fs::create_dir_all(folder)
        .and_then(|()| fs::File::options().write(true).create_new(true).open(&*FILE))
        .and_then(|mut file| file.write_all(EXAMPLE.as_bytes()));
    let place = FILE.display().to_string();
    match made {
        Ok(()) => println!("{}", tf!("Written: %s", place)),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            println!("{}\n\n{EXAMPLE}", tf!("Already exists, not changed: %s", place) + ". " + tx("What it can have in it:"));
        }
        Err(e) => {
            eprintln!("{}", tf!("Could not write %s: %s", place, reason(&e)));
            return 1;
        }
    }
    0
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
        let rest = without(text, "one");
        assert_eq!(rest, "# mine\n[load.x]\nmatch = a\nname = one\n\n# the big one\n[machine.b]\nname = two\nssh = b\n");
        assert_eq!(without(&rest, "two"), "# mine\n[load.x]\nmatch = a\nname = one\n\n# the big one\n");
        // Its label is not its name where it has another one.
        assert_eq!([without(text, "b"), without(text, "x"), without("", "x")], [text, text, ""]);
        assert_eq!(without("[machine.a]\nssh = a", "a"), "");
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
