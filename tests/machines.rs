//! The real program on both ends, behind a stand-in for ssh.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use whodo::act::Outcome;
use whodo::config::MachineRule;
use whodo::lang::{self, Lang};
use whodo::machine::{Machine, PROGRAM, merged};

const PROGRAM_HERE: &str = env!("CARGO_BIN_EXE_whodo");
const PASEO: &str = r#"#!/bin/sh
echo "$MACHINE $*" >> "$FOLDER/calls"
[ -e "$FOLDER/closed-$MACHINE" ] && { echo '{"error":{"code":"DAEMON_NOT_RUNNING"}}' >&2; exit 1; }
case "$1" in
ls) echo '[{"id":"0000-same","shortId":"0000","name":"Agent of '$MACHINE'","status":"running","provider":"omp/a/b","cwd":"/shop","thinking":"high"}]' ;;
permit) [ "$2" = ls ] && echo '[]' ;;
stop) [ "$MACHINE" != two ] ;;
send) cat "${5#--prompt-file=}" > "$FOLDER/letter" ;;
esac
"#;
// Instead of connecting, runs what ssh would run over there; the greeting and the missing PATH are what real servers do.
const SSH: &str = r#"#!/bin/sh
for last; do target=$far; far=$last; done
[ "$target" = refused ] && { echo "Permission denied (publickey)." >&2; exit 255; }
[ "$target" = stranger ] && { echo "Host key verification failed." >&2; exit 255; }
[ "$target" = changed ] && { echo "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @
Host key verification failed." >&2; exit 255; }
[ "$target" = away ] && { echo "connect to host away port 22: Operation timed out" >&2; exit 255; }
[ "$target" = typo ] && { echo "ssh: Could not resolve hostname typo: Name or service not known" >&2; exit 255; }
# What it has started holds on to where it complains.
[ "$target" = clingy ] && { sleep 60 >/dev/null & echo "connect to host clingy port 22: Operation timed out" >&2; exit 255; }
echo "Welcome to $target"
export MACHINE=$target HOME="$FOLDER/home-$target"; unset XDG_CACHE_HOME XDG_DATA_HOME; mkdir -p "$HOME"
[ "$target" = readonly ] && echo x > "$HOME/.local"
[ "$target" = noexec ] && far=$(echo "$far" | sed 's/chmod 700/chmod 600/')
# A title of the window without an end of its line, as some set it in their shell's file.
[ "$target" = titled ] && printf '\033]0;me@titled\007'
exec sh -c "$far"
"#;

/// One folder for all tests, with the stand-ins first on the PATH.
fn folder() -> &'static Path {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    FOLDER.get_or_init(|| {
        // Tests have no common end, so what the last run left goes now.
        for old in fs::read_dir(std::env::temp_dir()).unwrap().flatten() {
            let name = old.file_name().into_string().unwrap_or_default();
            let pid = name.strip_prefix("whodo-machines-").and_then(|pid| pid.parse::<i32>().ok());
            if pid.is_some_and(|pid| !Command::new("kill").args(["-0", &pid.to_string()]).output().unwrap().status.success()) {
                let _ = fs::remove_dir_all(old.path());
            }
        }
        let folder = std::env::temp_dir().canonicalize().unwrap().join(format!("whodo-machines-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        // Over there whodo asks the user's shell for the PATH; that of Debian would begin a new one, without the stand-ins.
        let shell = "#!/bin/sh\necho WHODO_PATH=$PATH\n";
        for (name, text) in [("ssh", SSH), ("paseo", PASEO), ("omp", "#!/bin/sh\nexit 1\n"), ("shell", shell)] {
            fs::write(folder.join(name), text).unwrap();
            fs::set_permissions(folder.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        // SAFETY: every test comes here before it does anything else, and only one gets in.
        unsafe {
            std::env::set_var("PATH", format!("{}:{}", folder.display(), std::env::var("PATH").unwrap()));
            std::env::set_var("FOLDER", &folder);
            std::env::set_var("SHELL", folder.join("shell"));
        }
        lang::set(Lang::En);
        PROGRAM.set(PROGRAM_HERE.into()).unwrap();
        folder
    })
}

fn machine(name: &str) -> Machine {
    folder();
    Machine::new(&MachineRule { name: name.into(), ssh: name.into(), ..MachineRule::default() }).start()
}

#[track_caller]
fn until(mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(40);
    while !done() {
        assert!(Instant::now() < end, "took too long");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn calls(word: &str) -> Vec<String> {
    let all = fs::read_to_string(folder().join("calls")).unwrap_or_default();
    all.lines().filter(|line| line.contains(word)).map(str::to_owned).collect()
}

fn command(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

#[test]
fn orders_reach_only_the_machine_of_the_agent() {
    let mut machines = [machine("one"), machine("two")];
    until(|| machines.iter_mut().all(|m| m.look().look.is_some()));
    let view = merged(machines.iter_mut().map(Machine::look).collect());
    let seen: Vec<(&str, &str)> = view.now.agents.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();
    // Both have the same id in Paseo, as on a copied server.
    assert_eq!(seen, [("one/0000", "Agent of one"), ("two/0000", "Agent of two")]);
    assert_eq!(machines[0].link.act(&command(&["paseo", "stop", "0000-same"])), Outcome::Done);
    assert_eq!(machines[1].link.act(&command(&["paseo", "stop", "0000-same"])), Outcome::Failed); // it fails there, and that is told
    assert_eq!(calls("stop 0000-same"), ["one stop 0000-same", "two stop 0000-same"]);
    let text = "--prompt=$(touch x); 'a' \"b\" çığ";
    assert_eq!(machines[0].link.act(&command(&["paseo", "send", "--no-wait", "--behavior", "queue", text, "id"])), Outcome::Done);
    let sent = calls("send");
    assert!(sent.len() == 1 && sent[0] == "one send --no-wait --behavior queue --prompt-file=/dev/stdin id", "{sent:?}");
    assert_eq!(fs::read_to_string(folder().join("letter")).unwrap(), "$(touch x); 'a' \"b\" çığ");
    assert_eq!(machines[0].link.act(&command(&["touch", "x"])), Outcome::Failed); // nothing but paseo runs there
    assert_eq!(machines[0].link.act(&command(&["paseo", "run", "x"])), Outcome::Failed); // and of that only what whodo does
    assert!(calls("run").is_empty());
}

#[test]
fn what_a_line_has_held_up_is_not_done() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    folder();
    let far = Command::new(PROGRAM_HERE).arg("--far").env("MACHINE", "late").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
    let mut far = far.unwrap();
    let mut to = far.stdin.take().unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    writeln!(to, "{{}}").unwrap();
    for (id, until) in [(1, format!(r#","until":{}"#, now - 5)), (2, String::new()), (3, format!(r#","until":{}"#, now + 60))] {
        writeln!(to, r#"{{"id":{id},"command":["paseo","stop","order-{id}"]{until}}}"#).unwrap();
    }
    let lines = BufReader::new(far.stdout.take().unwrap()).lines().map(Result::unwrap);
    let mut done: Vec<String> = lines.filter(|line| line.contains("done")).take(3).collect();
    done.sort();
    assert_eq!(done, [r#"{"done":1,"well":false}"#, r#"{"done":2,"well":false}"#, r#"{"done":3,"well":true}"#]);
    assert_eq!(calls("late stop"), ["late stop order-3"]);
    far.kill().unwrap();
    far.wait().unwrap();
}

#[test]
fn a_helper_that_is_not_the_one_of_whodo_is_not_started() {
    let mut m = machine("sandbox");
    until(|| m.look().look.is_some());
    let cache = folder().join("home-sandbox/.local/share/whodo");
    let far = fs::read_dir(&cache).unwrap().next().unwrap().unwrap().path();
    let own = fs::read(&far).unwrap();
    // Somebody over there puts a program of his own in its place.
    let mark = folder().join("somebody-else-ran");
    let own_program = cache.join("other");
    fs::write(&own_program, format!("#!/bin/sh\ntouch {}\n", mark.display())).unwrap();
    fs::set_permissions(&own_program, fs::Permissions::from_mode(0o755)).unwrap();
    fs::rename(&own_program, &far).unwrap();
    assert!(Command::new("pkill").args(["-9", "-f", far.to_str().unwrap()]).status().unwrap().success());
    until(|| m.look().problem.is_some());
    m.link.retry(false);
    until(|| m.look().problem.is_none());
    assert!(!mark.exists() && fs::read(&far).unwrap() == own);
}

#[test]
fn the_program_is_brought_once_and_a_lost_connection_comes_back() {
    let mut m = machine("again");
    until(|| m.look().look.is_some());
    let cache = folder().join("home-again/.local/share/whodo");
    let names = || fs::read_dir(&cache).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
    let (before, written) = (names(), fs::metadata(cache.join(&names()[0])).unwrap());
    assert_eq!(before.len(), 1);
    assert_eq!(written.permissions().mode() & 0o777, 0o700);
    let far = cache.join(&before[0]);
    assert!(Command::new("pkill").args(["-9", "-f", far.to_str().unwrap()]).status().unwrap().success());
    until(|| m.look().problem.is_some());
    assert_eq!(m.link.act(&command(&["paseo", "stop", "id"])), Outcome::Failed);
    assert!(m.look().look.is_some()); // for a while the last known agents stay
    m.link.retry(false);
    until(|| m.look().problem.is_none());
    assert_eq!(names(), before);
    assert_eq!(fs::metadata(&far).unwrap().ino(), written.ino()); // it was still there
}

#[test]
fn a_login_that_prints_something_odd_is_no_reason_to_wait() {
    let mut m = machine("titled");
    until(|| m.look().look.is_some());
}

#[test]
fn what_nobody_has_used_for_long_is_taken_away() {
    // Where it was until 1.14, and next to the new one.
    let home = folder().join("home-old");
    let old = [".cache/whodo", ".local/share/whodo"].map(|place| home.join(place).join("far-1.13.0-abc-Linux-x86_64"));
    for file in &old {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "").unwrap();
        assert!(Command::new("touch").args(["-t", "202601010000"]).arg(file).status().unwrap().success());
    }
    let mut m = machine("old");
    until(|| m.look().look.is_some());
    assert!(old.iter().all(|file| !file.exists()) && !home.join(".cache/whodo").exists());
}

#[test]
fn problems_are_told_apart() {
    fs::write(folder().join("closed-shut"), "").unwrap();
    for (name, expected) in [
        ("shut", "Paseo is not running"),
        ("refused", "ssh-copy-id refused"),
        ("away", "not reachable"),
        ("clingy", "not reachable"),
        ("typo", "not reachable"),
        ("stranger", "Connect once: ssh stranger"),
        ("changed", "identity has changed"),
        ("readonly", "does not let whodo install or run"),
        ("noexec", "does not let whodo install or run"),
    ] {
        let mut m = machine(name);
        until(|| !m.look().is_connecting());
        let seen = m.look();
        let told = seen.problem.as_ref().unwrap().text();
        assert!(told.contains(expected) && seen.look.is_none(), "{name}: {told}");
    }
}

/// (exit code, what it said, the configuration afterwards) of whodo with a configuration of its own.
fn whodo(config: &str, args: &[&str]) -> (i32, String, Option<String>) {
    let config = folder().join(config);
    let done = Command::new(PROGRAM_HERE).args(args).env("XDG_CONFIG_HOME", &config).env("WHODO_LANG", "en").output().unwrap();
    let said = String::from_utf8_lossy(&[done.stdout, done.stderr].concat()).into_owned();
    (done.status.code().unwrap(), said, fs::read_to_string(config.join("whodo/config.ini")).ok())
}

fn add(args: &[&str]) -> (i32, String, Option<String>) {
    whodo("config", &[&["--add-machine"], args].concat())
}

#[test]
fn of_a_machine_that_is_taken_out_nothing_stays() {
    let of = |args: &[&str]| whodo("config-out", args);
    let there = folder().join("home-gone/.local/share/whodo");
    assert_eq!(of(&["--add-machine", "gone"]).0, 0);
    assert_eq!(fs::read_dir(&there).unwrap().count(), 1);
    // What cannot be deleted is not said to be gone.
    fs::create_dir_all(there.join("far-held/x")).unwrap();
    let (code, said, text) = of(&["--remove-machine", "gone"]);
    assert!(
        !said.contains("Nothing of whodo is left")
            && said.contains("'find ~/.local/share/whodo ~/.cache/whodo -maxdepth 1 -name \"far-*\" -delete'"),
        "{said}"
    );
    assert_eq!((code, text.as_deref()), (0, Some("")));
    fs::remove_dir_all(there.join("far-held")).unwrap();
    assert_eq!(of(&["--add-machine", "gone"]).0, 0);
    let (_, said, _) = of(&["--remove-machine", "gone"]);
    assert!(said.contains("Nothing of whodo is left over there") && !there.exists(), "{said}");
}

#[test]
fn adding_a_machine() {
    let file = folder().join("config/whodo/config.ini");
    let (code, _, text) = add(&["refused"]);
    assert_eq!((code, text), (1, None)); // nothing is written for a machine that does not work
    assert!(add(&["typo"]).1.contains("cannot find a computer at this address: typo"));
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "# mine\n[load.x]\nmatch = a\nname = b").unwrap(); // no line end
    let (code, said, text) = add(&["me@web.example.com"]);
    let whole = "# mine\n[load.x]\nmatch = a\nname = b\n\n[machine.web]\nssh = me@web.example.com\n";
    assert_eq!((code, text.as_deref()), (0, Some(whole)), "{said}");
    assert!(said.contains("Agents: 1"));
    assert_eq!(add(&["me@web.example.com"]).0, 0); // once is enough
    for wrong in [&["other", "web"][..], &["-oProxyCommand=boom"], &["a b"], &["x", "a]\nssh = b"], &[""]] {
        let (code, said, text) = add(wrong);
        assert_eq!((code, text.as_deref()), (2, Some(whole)), "{said}");
    }
    fs::write(folder().join("closed-me@10.0.0.7"), "").unwrap(); // Paseo may be started later
    let (_, said, text) = add(&["me@10.0.0.7", "my.server"]);
    assert!(text.unwrap().ends_with("\n\n[machine.my.server]\nssh = me@10.0.0.7\n"), "{said}");
}
