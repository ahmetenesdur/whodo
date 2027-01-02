//! The program from outside.

use std::fs;
use std::io::{BufRead, BufReader};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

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
    assert!(text(&home.run(&["--demo", "--json", "--help"]).stdout).contains("--add-machine"));
    fs::remove_file(file).unwrap();
    fs::create_dir(file).unwrap();
    for args in [&["--init-config"][..], &["--machines"], &[]] {
        let done = home.run(args);
        assert!(!done.status.success() && text(&done.stderr).contains("It is a folder"), "{args:?} {}", text(&done.stderr));
    }
}

#[test]
fn a_demo_without_a_terminal_is_a_list() {
    let home = Home::new("demo");
    let list = |args: &[&str]| {
        let done = home.run(args);
        assert!(done.status.success() && done.stderr.is_empty(), "{}", text(&done.stderr));
        text(&done.stdout)
    };
    let one = list(&["--demo"]);
    let line = one.lines().find(|line| line.starts_with("NEEDS YOU")).unwrap();
    assert!(line.contains("  Release notes for 2.4  ") && line.contains("  CPU "), "{line}");
    // What stands between is that of the user's region.
    assert!(line.rsplit_once("$0").is_some_and(|(_, cents)| cents.ends_with("84") && cents.chars().count() == 3), "{line}");
    assert!(one.contains("Note: Tax rules for 2027: Has a question: Should") && one.contains("\nMAY NEED YOU  "), "{one}");
    assert!(list(&["--machines", "--demo"]).contains(" · studio"));
    // Whose agents are missing is told, too.
    assert!(list(&["--machines", "--demo"]).contains("\nNote: old-laptop: not reachable"), "{}", list(&["--machines", "--demo"]));
    // On top of something else there is no place for a list. What would print one shows the same agents.
    for (args, other) in
        [(&["--popup", "--demo"][..], "whodo --demo | cat"), (&["--popup", "--demo", "--machines"], "whodo --demo --machines | cat")]
    {
        let said = text(&home.run(args).stderr);
        assert!(said.contains("not a terminal") && said.contains(&format!("For a plain list: {other}\n")), "{said}");
    }
    let at = serde_json::from_str::<serde_json::Value>(&list(&["--demo", "--json"])).unwrap()["at"].as_i64().unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    assert!((now - at).abs() < 60, "{at} {now}");
}

const LAB: &str = "# mine\n[load.x]\nmatch = a\nname = one\n\n[machine.Lab]\nssh = nobody.invalid\n";

impl Home {
    fn config(&self, text: &str) -> PathBuf {
        let file = self.0.join(".config/whodo/config.ini");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        file
    }
}

#[test]
fn a_slip_of_the_finger_changes_nothing() {
    let home = Home::new("slip");
    home.program("ssh", "exit 255");
    let file = home.config("[machine.--help]\nssh = nobody.invalid\n");
    let before = fs::read_to_string(&file).unwrap();
    assert!(text(&home.run(&["--remove-machine", "--help"]).stdout).contains("--add-machine"));
    for args in [
        &["--remove-machine", "--dry-run"][..],
        &["--remove-machine"],
        &["--remove-machine", "nobody"],
        &["--add-machine", "x", "--yes"],
        &["--help=", "--remove-machine"],
        &["--remove-machine", "nobody", "--remove-machine"],
    ] {
        assert_eq!(home.run(args).status.code(), Some(2), "{args:?}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    assert!(text(&home.run(&["--remove-machine", "--", "--help"]).stdout).contains("Removed '--help'"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "");
}

#[test]
fn a_computer_is_taken_out_whoever_listens() {
    let home = Home::new("remove");
    home.program("ssh", r#"[ "$1" = -G ] && exit; echo x >> "$HOME/errands"; exit 255"#);
    let file = home.config(LAB);
    // Nobody reads what it prints, and it ends its work all the same.
    let mut whodo = Command::new(env!("CARGO_BIN_EXE_whodo"));
    whodo.args(["--remove-machine", "Lab"]).env_clear().env("HOME", &home.0).env("WHODO_LANG", "en");
    whodo.env("PATH", format!("{}:/usr/bin:/bin", home.0.display())).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = whodo.spawn().unwrap();
    drop(child.stdout.take());
    let done = child.wait_with_output().unwrap();
    assert_eq!((done.status.code(), home.0.join("errands").exists()), (Some(0), true));
    assert!(
        text(&done.stderr).contains("could not delete its helper") && text(&done.stderr).contains("-name \"far-*\""),
        "{}",
        text(&done.stderr)
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "# mine\n[load.x]\nmatch = a\nname = one\n");
    // The name that comes from the section for all.
    home.config("[DEFAULT]\nname = Lab\n[machine.box]\nssh = nobody.invalid\n");
    assert!(home.run(&["--remove-machine", "Lab"]).status.success());
    assert!(!fs::read_to_string(&file).unwrap().contains("nobody.invalid"));
}

#[test]
fn a_disk_without_room_costs_no_settings() {
    let home = Home::new("full");
    let file = home.config(LAB);
    for args in ["--remove-machine Lab", "--init-config"] {
        if args == "--init-config" {
            fs::remove_file(&file).unwrap();
        }
        // No file can become longer than nothing.
        let script = format!("trap '' XFSZ; ulimit -f 0; exec \"$WHODO\" {args}");
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", &script]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        shell
            .env_clear()
            .env("HOME", &home.0)
            .env("WHODO_LANG", "en")
            .env("PATH", "/usr/bin:/bin")
            .env("WHODO", env!("CARGO_BIN_EXE_whodo"));
        let done = shell.output().unwrap();
        assert!(!done.status.success() && text(&done.stderr).contains("Could not write"), "{}", text(&done.stderr));
        let left: Vec<_> = fs::read_dir(file.parent().unwrap()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        match args {
            "--init-config" => assert_eq!(left.len(), 0, "{left:?}"),
            _ => assert_eq!((fs::read_to_string(&file).unwrap().as_str(), left.len()), (LAB, 1)),
        }
    }
}

/// Half an answer must not pass for a whole one.
#[test]
fn an_answer_that_cannot_be_written_is_a_failure() {
    let home = Home::new("short");
    for args in ["--help", "--demo --json", "--demo", "--machines", "--tmux"] {
        let script = format!("trap '' XFSZ; ulimit -f 0; exec \"$WHODO\" {args} > answer");
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", &script]).current_dir(&home.0).stdin(Stdio::null()).stderr(Stdio::piped()).env_clear();
        shell.env("HOME", &home.0).env("WHODO_LANG", "en").env("PATH", "/usr/bin:/bin").env("WHODO", env!("CARGO_BIN_EXE_whodo"));
        let done = shell.output().unwrap();
        let said = text(&done.stderr);
        assert!(done.status.code() == Some(1) && said.contains("Could not write the output: File too large"), "{args} {said}");
        assert_eq!(said.lines().count(), 1, "{said}");
    }
}

#[test]
fn what_ssh_asks_gets_no_answer() {
    let home = Home::new("asked");
    let new = "The authenticity of host 'x (10.0.0.7)' can't be established.\nAre you sure you want to continue connecting (yes/no)? ";
    let refused = "Permission denied: nobody is there to be asked.\n";
    // The words may be those of a server, and it would get whatever is printed. Where no answer means no, ssh may go on.
    for (question, said) in
        [("--json", refused), ("--far", refused), ("", refused), (new, ""), ("Enter passphrase for key '/me/.ssh/id': ", "")]
    {
        let mut whodo = Command::new(env!("CARGO_BIN_EXE_whodo"));
        whodo.arg(question).stdin(Stdio::null()).env_clear().env("HOME", &home.0).env("PATH", "/usr/bin:/bin").env("WHODO_ASKED", "1");
        let done = whodo.output().unwrap();
        assert_eq!((done.status.code(), text(&done.stdout).as_str(), text(&done.stderr).as_str()), (Some(1), "", said), "{question}");
    }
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
    let home = Home::new("gone");
    for args in ["--help", "--version", "--tmux", "--machines", "--init-config"] {
        let mut whodo = Command::new(env!("CARGO_BIN_EXE_whodo"));
        whodo.arg(args).env_clear().env("HOME", &home.0).env("PATH", "/usr/bin:/bin").stdin(Stdio::null());
        let mut child = whodo.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        drop(child.stdout.take());
        let done = child.wait_with_output().unwrap();
        assert_eq!((done.status.code(), text(&done.stderr).as_str()), (Some(0), ""), "{args}");
    }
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

#[test]
fn the_line_for_tmux_lasts_and_follows_the_user() {
    let home = Home::new("tmux");
    let path = format!("{}:/usr/bin:/bin", home.0.display());
    // What tmux gives a program: one connection for both, and nothing to read.
    let (ours, theirs) = UnixStream::pair().unwrap();
    ours.shutdown(std::net::Shutdown::Write).unwrap();
    let mut whodo = Command::new(env!("CARGO_BIN_EXE_whodo"));
    whodo.arg("--line").env_clear().env("HOME", &home.0).env("PATH", path).env("SHELL", "/bin/sh");
    let mut child = whodo.stdin(OwnedFd::from(theirs.try_clone().unwrap())).stdout(OwnedFd::from(theirs)).spawn().unwrap();
    let mut lines = BufReader::new(ours).lines().map(Result::unwrap);
    assert_eq!(lines.next().unwrap(), "");
    assert!(lines.next().unwrap().starts_with("=^.^="));
    // Another language, by a key in another window: it begins anew, and nothing blank is seen meanwhile.
    fs::create_dir_all(home.0.join(".local/state/whodo")).unwrap();
    fs::write(home.0.join(".local/state/whodo/state.json"), r#"{"sort":0,"idle":false,"alerts":false,"lang":"tr"}"#).unwrap();
    assert!(lines.next().unwrap().contains("=^.^="));
    fs::create_dir_all(home.0.join(".config/whodo")).unwrap();
    fs::write(home.0.join(".config/whodo/config.ini"), "[lod.x]").unwrap();
    let line = lines.next().unwrap();
    assert!(line.contains("=-.-=") && line.contains("  config.ini dosyasında sorun var"), "{line}");
    assert_eq!(child.wait().unwrap().code(), Some(2));
}

#[test]
fn what_nohup_keeps_alive_stays() {
    use std::os::unix::process::CommandExt;
    for (ignored, sent) in [(libc::SIGHUP, libc::SIGHUP), (libc::SIGINT, libc::SIGINT), (libc::SIGHUP, libc::SIGTERM)] {
        let home = Home::new(&format!("nohup-{ignored}-{sent}"));
        let mut whodo = Command::new(env!("CARGO_BIN_EXE_whodo"));
        whodo.arg("--watch").env_clear().env("HOME", &home.0).env("PATH", "/usr/bin:/bin").env("SHELL", "/bin/sh");
        // SAFETY: only sets what one signal does, before the program begins.
        unsafe {
            whodo.pre_exec(move || {
                libc::signal(ignored, libc::SIG_IGN);
                Ok(())
            });
        }
        let mut child = whodo.stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap);
        assert!(lines.next().unwrap().starts_with("{\"v\":1"));
        // SAFETY: only sends a signal to a child that still runs.
        unsafe { libc::kill(child.id() as i32, sent) };
        std::thread::sleep(Duration::from_millis(700));
        let ended = child.try_wait().unwrap();
        assert_eq!(ended.is_none(), ignored == sent, "{ignored} {sent} {ended:?}");
        let _ = child.kill();
        child.wait().unwrap();
    }
}

#[test]
fn nothing_but_settings_goes_into_the_settings_of_tmux() {
    let done = Home::new("conf").run(&["--tmux"]);
    let lines = text(&done.stdout);
    assert!(done.status.success() && done.stderr.is_empty() && lines.starts_with("\n# ") && lines.contains("\nbind a "), "{lines}");
    let demo = text(&Home::new("line").run(&["--demo", "--line"]).stdout);
    assert!(demo.contains(" =o.o=") && demo.contains("  Release notes for 2.4 needs you") && demo.ends_with("#[pop-default]\n"), "{demo}");
}
