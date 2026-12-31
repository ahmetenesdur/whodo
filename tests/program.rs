//! The program from outside.

use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!("whodo-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Home(path)
    }

    fn program(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), format!("#!/bin/sh\n{text}\n")).unwrap();
        fs::set_permissions(self.0.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut whodo = Command::new(env!("CARGO_BIN_EXE_whodo"));
        whodo.args(args).stdin(Stdio::null()).env_clear().env("HOME", &self.0).env("WHODO_LANG", "en");
        whodo.env("PATH", format!("{}:/usr/bin:/bin", self.0.display())).output().unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_closed_paseo_is_told_from_a_broken_one() {
    let home = Home::new("closed");
    for (script, expected) in
        [("echo DAEMON_NOT_RUNNING >&2; exit 1", "Paseo is not running. Open the Paseo app"), ("echo boom >&2; exit 1", "not responding")]
    {
        home.program("paseo", script);
        let done = home.run(&[]);
        assert_eq!((done.status.code(), done.stdout.len()), (Some(1), 0));
        assert!(text(&done.stderr).contains(expected), "{}", text(&done.stderr));
    }
    fs::remove_file(home.0.join("paseo")).unwrap();
    assert!(text(&home.run(&[]).stderr).contains("Nothing to watch yet"));
}

#[test]
fn a_list_for_scripts() {
    let home = Home::new("list");
    home.program("paseo", r#"[ "$1" = ls ] && echo '[{"id":"p1","name":"Pay\u001b[2J","status":"idle","provider":"omp/a","cwd":"/w/shop","thinking":"high"}]'"#);
    let done = home.run(&[]);
    let list = text(&done.stdout);
    assert!(done.status.success() && list.contains("IDLE") && list.contains("Pay\\x1b[2J") && !list.contains('\x1b'), "{list}");
    let all: serde_json::Value = serde_json::from_slice(&home.run(&["--json"]).stdout).unwrap();
    assert_eq!((all["agents"][0]["group"].as_str(), all["agents"][0]["project"].as_str()), (Some("idle"), Some("Shop")));
}

#[test]
fn options() {
    let home = Home::new("options");
    assert!(text(&home.run(&["--version"]).stdout).starts_with(concat!("whodo ", env!("CARGO_PKG_VERSION"))));
    assert!(text(&home.run(&["--help"]).stdout).contains("--add-machine"));
    let wrong = home.run(&["--foo"]);
    assert_eq!((wrong.status.code(), text(&wrong.stderr).lines().count()), (Some(2), 2));
    assert_eq!(home.run(&["--init-config"]).status.code(), Some(0));
    let file: &Path = &home.0.join(".config/whodo/config.ini");
    assert!(fs::read_to_string(file).unwrap().contains("[machine.server]"));
    fs::write(file, "[lod.x]").unwrap();
    assert!(text(&home.run(&["--init-config"]).stdout).contains("not changed"));
    let done = home.run(&[]);
    assert!(done.status.code() == Some(2) && text(&done.stderr).contains("[lod.x]"));
    let demo = home.run(&["--demo"]); // no terminal
    assert!(demo.status.code() == Some(1) && text(&demo.stderr).contains("not a terminal"));
    assert!(text(&home.run(&["--demo", "--json", "--help"]).stdout).contains("--add-machine"));
}

#[test]
fn a_reader_that_goes_away_ends_it_quietly() {
    let mut whodo = Command::new(env!("CARGO_BIN_EXE_whodo"));
    let mut child = whodo.args(["--demo", "--json"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap(); // like `head -1`
    drop(out);
    let done = child.wait_with_output().unwrap();
    assert_eq!((line.as_str(), text(&done.stderr).as_str()), ("{\n", ""));
}

#[test]
fn watching_ends_with_whoever_started_it() {
    let home = Home::new("watch");
    let path = format!("{}:/usr/bin:/bin", home.0.display());
    let mut whodo = Command::new(env!("CARGO_BIN_EXE_whodo"));
    whodo.arg("--watch").env_clear().env("HOME", &home.0).env("PATH", path).env("SHELL", "/bin/sh");
    let mut child = whodo.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    assert!(line.starts_with("{\"v\":1,\"needs\":["), "{line}");
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
}

#[test]
fn after_an_update_whodo_begins_anew_as_the_new_one() {
    let home = Home::new("update");
    let link = home.0.join("whodo");
    fs::copy(env!("CARGO_BIN_EXE_whodo"), home.0.join("old")).unwrap();
    symlink("old", &link).unwrap();
    home.program("new", r#"echo "the new one: $*""#);
    home.program("shell", "echo WHODO_PATH=$PATH"); // whodo asks the user's own where programs are
    let path = format!("{}:/usr/bin:/bin", home.0.display());
    let mut whodo = Command::new("whodo"); // by its name, as from a shell
    whodo.arg("--watch").env_clear().env("HOME", &home.0).env("PATH", path).env("SHELL", home.0.join("shell"));
    let mut child = whodo.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap);
    let config = home.0.join(".config/whodo/config.ini");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    assert!(lines.next().unwrap().starts_with("{\"v\":1"));
    fs::write(&config, "").unwrap(); // it begins anew, still as the old one
    assert!(lines.next().unwrap().starts_with("{\"v\":1"));
    // What Homebrew does.
    fs::remove_file(&link).unwrap();
    symlink("new", &link).unwrap();
    fs::remove_file(home.0.join("old")).unwrap();
    fs::write(&config, "\n").unwrap();
    assert_eq!(lines.find(|line| !line.starts_with('{')).as_deref(), Some("the new one: --watch"));
    child.wait().unwrap();
}
