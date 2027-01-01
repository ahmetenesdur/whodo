//! Reaching out of the screen: Paseo's commands, links, and the terminal an agent runs in.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, ErrorKind, Seek, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{LazyLock, OnceLock};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::{list, parse, str_of};
use crate::lang::tx;
use crate::paths::HOME;
use crate::run::{output, run_for, run_with, starts, which};
use crate::sys::{MAC, variable};
use crate::tf;

/// What came of an order to an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Failed,
    /// It was given, but the answer never came: it may have been carried out.
    Unknown,
}

/// Whether this is one of the orders that whodo gives. The far end carries out no other one, whoever is on the other side.
pub fn is_order(command: &[String]) -> bool {
    let is_id = |word: &&str| !word.is_empty() && !word.starts_with('-');
    match command.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["paseo", "permit", "allow" | "deny", agent, request] => [agent, request].iter().all(is_id),
        ["paseo", "permit", "allow", agent, request, input] => [agent, request].iter().all(is_id) && input.starts_with("--input="),
        ["paseo", "send", "--no-wait", "--behavior", "steer" | "queue", text, agent] => text.starts_with("--prompt=") && is_id(&agent),
        ["paseo", "stop", agent] => is_id(&agent),
        ["opencode", ..] => true, // that is no command, and its server is told nothing else anyway
        _ => false,
    }
}

/// Run a paseo command that changes something, or tell the server of OpenCode.
pub fn act(command: &[String]) -> Outcome {
    let Some((program, args)) = command.split_first() else { return Outcome::Failed };
    if program == "opencode" {
        return crate::opencode::act(args);
    }
    // Everybody on the computer can read the arguments of a program, so a message is its input.
    const PROMPT: &str = "--prompt=";
    let input = match args.iter().find_map(|arg| arg.strip_prefix(PROMPT)).map(letter) {
        None => Stdio::null(),
        Some(Ok(letter)) => letter.into(),
        Some(Err(_)) => return Outcome::Failed,
    };
    let args = args.iter().map(|arg| if arg.starts_with(PROMPT) { "--prompt-file=/dev/stdin" } else { arg });
    match run_with(30, Command::new(program).args(args).env_remove("PASEO_HOST"), input) {
        Ok(done) if done.well => Outcome::Done,
        Err(e) if e.kind() == ErrorKind::TimedOut => Outcome::Unknown,
        _ => Outcome::Failed,
    }
}

/// A text as an open file without a name: only whoever gets it can read it, and it is gone with its last reader.
fn letter(text: &str) -> io::Result<File> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let path = std::env::temp_dir().join(format!("whodo-{}-{now}", std::process::id()));
    let mut file = File::options().read(true).write(true).create_new(true).mode(0o600).open(&path)?;
    std::fs::remove_file(&path)?;
    file.write_all(text.as_bytes())?;
    file.rewind()?;
    Ok(file)
}

/// Open a link in its app; whether that worked. xdg-open may last as long as the app, so it is not stopped.
pub fn open(link: &str) -> bool {
    starts(Command::new(if MAC { "open" } else { "xdg-open" }).arg(link), 10)
}

// Asks Terminal or iTerm2 for the tab with a terminal; macOS lets the user agree to that once.
const TERMINAL: &str = r#"on run a
tell application "Terminal"
repeat with w in windows
repeat with t in tabs of w
if tty of t is item 1 of a then
set selected of t to true
set index of w to 1
activate
return "found"
end if
end repeat
end repeat
end tell
end run"#;
const ITERM: &str = r#"on run a
tell application "iTerm2"
repeat with w in windows
repeat with t in tabs of w
repeat with s in sessions of t
if tty of s is item 1 of a then
select w
tell t to select
tell s to select
activate
return "found"
end if
end repeat
end repeat
end repeat
end tell
end run"#;

/// Show a pane of the Rex terminal: is it in sight now, and where it is or why not. None without Rex. What the Rex server
/// focuses is not what its app shows; only the app can change that, if its user turned on Remote Control.
fn go_to_rex(block: &str) -> Option<(bool, String)> {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^block:[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$").unwrap());
    if !BLOCK.is_match(block) {
        return None;
    }
    let folder = "Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex";
    let own = std::env::var_os("REX_BIN_DIR").map(|folder| std::path::Path::new(&folder).join("rex"));
    let rex = which("rex").or(own.filter(|p| p.is_file())).or_else(|| Some(HOME.join(folder)).filter(|p| p.is_file()))?;
    let ask = |args: &[&str]| run_for(8, Command::new(&rex).args(["--timeout", "5s"]).args(args)).ok().filter(|done| done.well);
    let look = |args: &[&str]| -> Value { ask(&[args, &["--json"]].concat()).and_then(|done| parse(&done.out)).unwrap_or_default() };
    ask(&["focus", block, "-s", block])?; // the pane within its tab
    let session = look(&["session", "inspect", block]);
    let window = look(&["block", "inspect", block]);
    let place = [format!("session_id={}", str_of(&session, "session_id")), format!("window_id={}", str_of(&window["block"], "window_id"))];
    let clients = look(&["client", "ls"]);
    let mut apps: Vec<&Value> = list(&clients["clients"]).filter(|c| c["info"]["kind"] == "app").collect();
    // The app whodo is looked at in; there may be one on a phone too.
    if let Ok(mine) = std::env::var("REX_BLOCK") {
        let mine = look(&["session", "inspect", &mine]);
        let own: Vec<&Value> =
            apps.iter().copied().filter(|c| list(&c["session_ids"]).any(|id| *id == mine["session_id"] && id.is_string())).collect();
        if !own.is_empty() {
            apps = own;
        }
    }
    let switched =
        apps.iter().filter(|c| ask(&["-C", str_of(c, "client_id"), "do", "session.select", &place[0], &place[1]]).is_some()).count();
    if switched > 0 {
        return Some((true, tf!("Rex, session %s", Some(str_of(&session, "label")).filter(|l| !l.is_empty()).unwrap_or("?"))));
    }
    Some((false, tx("Rex. To switch to its tab with p, turn on Remote Control in Rex under Settings > General").into()))
}

/// Show a pane of the Tern terminal; its command only gives a pane the focus. `socket`: where the server of the pane listens.
fn go_to_tern(pane: &str, socket: Option<String>) -> Option<(bool, String)> {
    if pane.is_empty() || !pane.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Not the program its environment names: that is for the agent to choose.
    let app = std::path::PathBuf::from("/Applications/Tern.app/Contents/MacOS/tern");
    let tern = which("tern").or_else(|| Some(app).filter(|p| p.is_file()))?;
    let mut command = Command::new(tern);
    // Of several windows the command takes the one with this pane.
    command.args(["focus", pane]).env("TERN_PANE", pane);
    if let Some(socket) = socket {
        command.env("TERN_DAEMON_SOCKET", socket);
    }
    run_for(8, &mut command).is_ok_and(|done| done.well).then(|| (true, "Tern".into()))
}

/// Bring the terminal of a process to the front: did it work, where the process is, in words, and its pane in tmux.
pub fn go_to(pid: i32) -> (bool, String, Option<String>) {
    let mut pane = None;
    let found = find(pid, &mut pane);
    let (there, place) = found.unwrap_or_else(|| (false, tx("a terminal that has since closed").into())); // it has just ended
    (there, place, pane)
}

/// The terminal in which tmux has laid whodo over the user's work.
static CLIENT: OnceLock<String> = OnceLock::new();

/// Remember that terminal. tmux takes the one that was used last for it, which is right only now: it does not count the keys
/// that whodo gets there.
pub fn note_client() {
    if is_set("TMUX") {
        let _ = CLIENT.set(output("tmux", &["display-message", "-p", "#{client_name}"]).trim().into());
    }
}

/// The last thing that whodo does over the user's work, once it has led him to a pane. From tmux 3.9 on it is in a pane itself,
/// and no other one of that window can be selected until it is gone.
pub fn step_aside(pane: &str) {
    if let Some(own) = std::env::var("TMUX_PANE").ok().filter(|own| !own.is_empty()) {
        let then = format!("kill-pane -t {own} ; select-pane -t {pane}");
        output("tmux", &["if-shell", "-F", "-t", &own, "#{pane_modal_flag}", &then]);
    }
}

pub fn is_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// What a variable of tmux says about its server: where that listens.
fn socket_of(tmux: &str) -> Option<String> {
    Some(tmux.split_once(',')?.0.to_owned()).filter(|socket| !socket.is_empty())
}

/// The name of a server that was started with `tmux -L`, if it listens in this folder of tmux.
fn label_of(socket: &str, folder: &Path) -> Option<String> {
    let socket = Path::new(socket);
    let is_there = socket.parent()?.canonicalize().ok()? == folder.canonicalize().ok()?;
    socket.file_name().filter(|_| is_there).map(|name| name.to_string_lossy().into_owned())
}

/// The words that lead tmux to the server which the variable of a process names; none for the one that it asks anyway. No other
/// place counts: a process says what it likes, and whoever talks to a server of tmux runs what that tells him to.
fn server_of(tmux: &str) -> Vec<String> {
    let own = std::env::var("TMUX").ok().and_then(|tmux| socket_of(&tmux));
    let Some(socket) = socket_of(tmux).filter(|socket| Some(socket) != own.as_ref()) else { return vec![] };
    let base = std::env::var_os("TMUX_TMPDIR").filter(|base| !base.is_empty()).unwrap_or_else(|| "/tmp".into());
    // SAFETY: only tells who runs this. That the folder is his alone is what tmux makes sure of.
    let folder = Path::new(&base).join(format!("tmux-{}", unsafe { libc::getuid() }));
    label_of(&socket, &folder).map_or(vec![], |label| vec!["-L".into(), label])
}

/// A pane of tmux.
struct Pane {
    /// The words that lead tmux to its server.
    server: Vec<String>,
    id: String,
    session: String,
    /// `SESSION:WINDOW`, as its user knows it.
    name: String,
}

impl Pane {
    /// That of a process with this terminal.
    fn of(pid: i32, tty: &str) -> Option<Pane> {
        which("tmux")?;
        let server = variable(pid, "TMUX").map_or(vec![], |tmux| server_of(&tmux));
        let mut pane = Pane { server, id: String::new(), session: String::new(), name: String::new() };
        let all = pane.ask(&["list-panes", "-a", "-F", "#{pane_tty} #{pane_id} #{session_id} #{session_name}:#{window_index}"]);
        let found = all.lines().find_map(|line| line.strip_prefix("/dev/")?.strip_prefix(tty)?.strip_prefix(' '))?;
        let mut words = found.splitn(3, ' ').map(str::to_owned);
        (pane.id, pane.session, pane.name) = (words.next()?, words.next()?, words.next()?);
        Some(pane)
    }

    fn command(&self) -> Command {
        let mut tmux = Command::new("tmux");
        tmux.args(&self.server);
        tmux
    }

    fn ask(&self, args: &[&str]) -> String {
        run_for(40, self.command().args(args)).map(|done| String::from_utf8_lossy(&done.out).into_owned()).unwrap_or_default()
    }

    /// Make it the one that its session shows; whether it is that now.
    fn select(&self) -> bool {
        let does = |what: &str| run_for(40, self.command().args([what, "-t", &self.id])).is_ok_and(|done| done.well);
        does("select-window") && does("select-pane")
    }

    /// The keys before every command in its session.
    fn prefix(&self) -> String {
        self.ask(&["display-message", "-p", "-t", &self.id, "#{prefix}"]).trim().into()
    }

    /// The processes in whose terminals its session is shown now.
    fn clients(&self) -> Vec<i32> {
        let clients = self.ask(&["list-clients", "-t", &self.session, "-F", "#{client_pid}"]);
        clients.split_whitespace().filter_map(|pid| pid.parse().ok()).collect()
    }
}

/// The parent, the terminal and the program of a process.
type Row = (i32, String, String);

fn rows() -> HashMap<i32, Row> {
    let mut rows = HashMap::new();
    for line in output("ps", &["-Ao", "pid=,ppid=,tty=,comm="]).lines() {
        let mut words = line.split_whitespace();
        let (Some(pid), Some(parent), Some(tty)) = (words.next(), words.next(), words.next()) else { continue };
        let command = words.collect::<Vec<_>>().join(" ");
        if let (Ok(pid), Ok(parent)) = (pid.parse(), parent.parse()) {
            rows.insert(pid, (parent, tty.into(), command));
        }
    }
    rows
}

/// What ps calls the first terminal after a restart of a Mac is not its name.
fn terminal_of(pid: i32, rows: &HashMap<i32, Row>) -> Option<String> {
    rows.get(&pid).map(|row| crate::sys::terminal(pid).unwrap_or_else(|| row.1.clone()))
}

fn above(pid: i32, rows: &HashMap<i32, Row>) -> impl Iterator<Item = i32> {
    std::iter::successors(Some(pid), |pid| rows.get(pid).map(|row| row.0)).take(64)
}

/// Where somebody at another computer finds the terminal of a process here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// The ports that his own ends of the SSH connections have in which it is shown now.
    pub ports: Vec<u16>,
    /// Its pane in tmux, as its user knows it, and the keys before every command of that tmux; empty without tmux.
    pub pane: String,
    pub prefix: String,
    /// The process has ended meanwhile.
    pub is_over: bool,
}

pub fn whereabouts(pid: i32) -> Place {
    let rows = rows();
    let Some(tty) = terminal_of(pid, &rows) else { return Place { is_over: true, ..Place::default() } };
    let pane = Pane::of(pid, &tty);
    let shown_by = pane.as_ref().map_or_else(|| vec![pid], Pane::clients);
    let port = |pid: &i32| {
        // Started in such a connection, a program may go on without it.
        above(*pid, &rows).find(|pid| rows.get(pid).is_some_and(|row| row.2.contains("sshd")))?;
        variable(*pid, "SSH_CONNECTION")?.split(' ').nth(1)?.parse().ok()
    };
    Place {
        ports: shown_by.iter().filter_map(port).collect(),
        prefix: pane.as_ref().map_or(String::new(), Pane::prefix),
        pane: pane.map_or(String::new(), |pane| pane.name),
        is_over: false,
    }
}

/// Have the pane of a process shown wherever its tmux session is, unless finding it has taken too long.
pub fn select(pid: i32, is_late: impl Fn() -> bool) -> bool {
    terminal_of(pid, &rows()).and_then(|tty| Pane::of(pid, &tty)).is_some_and(|pane| !is_late() && pane.select())
}

/// The same of the tmux that whodo runs in.
pub fn prefix() -> String {
    output("tmux", &["display-message", "-p", "#{prefix}"]).trim().into()
}

/// What brings the user back from a tmux over there, which has this prefix. `outer`: that of the one here which shows it, if any:
/// it keeps the first for itself and passes on the second.
pub fn way_back(prefix: &str, outer: &str) -> String {
    let key = match prefix.split_once('-') {
        Some(("C", key)) => format!("Ctrl+{key}"),
        Some(("M", key)) => format!("Alt+{key}"),
        _ if prefix.is_empty() => "Ctrl+b".into(),
        _ => prefix.into(),
    };
    let is_twice = !outer.is_empty() && prefix == outer;
    if is_twice { tf!("Back to whodo: %s twice, then d", key) } else { tf!("Back to whodo: %s, then d", key) }
}

/// `whodo --visit`, started over SSH: show the pane of a process to whoever sits at the other end, and for a moment how he comes
/// back. Returns only if that cannot be.
pub fn visit(pid: i32, outer: &str) -> i32 {
    let rows = rows();
    let Some(pane) = terminal_of(pid, &rows).and_then(|tty| Pane::of(pid, &tty)) else {
        eprintln!("{}", tx("It is in no tmux any more"));
        return 3;
    };
    if !pane.select() {
        eprintln!("{}", tx("It is in no tmux any more"));
        return 3;
    }
    let mut tmux = Command::new("tmux");
    // The terminal at the other end shows every letter, whatever this computer says about that.
    tmux.arg("-u").args(&pane.server);
    // The sessions there keep the variables they have: this connection brings neither keys nor a screen.
    tmux.args(["attach-session", "-E", "-t", &pane.session]).env_remove("TMUX");
    // Before 3.2 tmux shows nothing for longer than a blink.
    if run_for(5, pane.command().args(["display-message", "-p", "-d", "1", ""])).is_ok_and(|done| done.well) {
        let text = way_back(&pane.prefix(), outer).replace('#', "##").replace('%', "%%");
        tmux.args([";", "display-message", "-d", "5000", &text]);
    }
    // This computer may not know the terminal at the other end.
    let knows = |term: &str| run_for(5, Command::new("infocmp").arg(term)).is_ok_and(|done| done.well);
    if std::env::var("TERM").is_ok_and(|term| !knows(&term)) {
        tmux.env("TERM", "xterm-256color");
    }
    eprintln!("tmux: {}", tmux.exec());
    1
}

/// The ssh here whose end has one of these ports, if it leads to where that of whodo does: a server can name any port.
pub fn ssh_with(ports: &[u16], own: u32) -> Option<i32> {
    let all = crate::sys::connections_of_ssh();
    let (.., place) = all.iter().find(|(pid, ..)| *pid == own as i32)?;
    all.iter().find(|(pid, port, there)| *pid != own as i32 && ports.contains(port) && there == place).map(|(pid, ..)| *pid)
}

fn find(pid: i32, pane_there: &mut Option<String>) -> Option<(bool, String)> {
    let rows = rows();
    let tty = terminal_of(pid, &rows)?;
    // Without a terminal it belongs to the app above it. That may have been started from a terminal and have its variables,
    // which then do not tell where this is.
    let mut apps = above(pid, &rows).map_while(|pid| rows.get(&pid).filter(|row| row.1.contains('?')));
    if MAC && let Some((path, app)) = apps.find_map(|(_, _, command)| app_of(command)) {
        return Some((run_for(10, Command::new("open").arg(path)).is_ok_and(|done| done.well), app.into()));
    }
    let mut place = if tty.contains('?') { tx("another program").into() } else { tf!("terminal %s", &tty) };
    let (mut inside, mut there) = (vec![pid], false);
    if let Some(pane) = Pane::of(pid, &tty) {
        // Another server of tmux shows its panes only in terminals of its own.
        let in_tmux = is_set("TMUX") && pane.server.is_empty();
        if in_tmux {
            let switch = |client: &[&str]| {
                let done = run_for(10, Command::new("tmux").args(["switch-client", "-t", &pane.id]).args(client));
                done.is_ok_and(|done| done.well)
            };
            let _ = CLIENT.get().is_some_and(|name| switch(&["-c", name])) || switch(&[]);
        }
        if !pane.select() {
            return None; // it was closed just now, and another one is in its place
        }
        inside = pane.clients();
        (there, place) = (in_tmux || !inside.is_empty(), format!("tmux {}", pane.name));
        *pane_there = in_tmux.then_some(pane.id);
    }
    for pid in &inside {
        // A terminal passes on what it was started with, so the pane of another may be there too.
        if variable(*pid, "TERM_PROGRAM").is_some_and(|name| name == "tern") {
            let Some(found) = variable(*pid, "TERN_PANE").and_then(|pane| go_to_tern(&pane, variable(*pid, "TERN_PANE_SOCKET"))) else {
                continue;
            };
            if MAC {
                output("open", &["-a", "Tern"]);
            }
            return Some(found);
        }
        if let Some(found) = variable(*pid, "REX_BLOCK").and_then(|block| go_to_rex(&block)) {
            if found.0 && MAC {
                output("open", &["-a", "Rex"]);
            }
            return Some(found);
        }
    }
    for pid in inside.into_iter().filter(|_| MAC) {
        let device = terminal_of(pid, &rows).unwrap_or_default();
        if let Some((path, app)) = above(pid, &rows).find_map(|pid| app_of(&rows.get(&pid)?.2)) {
            let script = match app.trim_end_matches(|c: char| c.is_ascii_digit()) {
                "Terminal" => Some(TERMINAL),
                "iTerm" => Some(ITERM),
                _ => None,
            };
            if let Some(script) = script
                && output("osascript", &["-e", script, &format!("/dev/{device}")]).trim() == "found"
            {
                return Some((true, format!("{app}, {place}")));
            }
            there = run_for(10, Command::new("open").arg(path)).is_ok_and(|done| done.well);
            return Some((there, format!("{app}, {place}")));
        }
    }
    Some((there, place))
}

/// The app a program belongs to: its folder and its name. Not a helper without windows, and only one from where apps are
/// installed: a process chooses the name it goes by, and must not have anything else opened.
fn app_of(command: &str) -> Option<(&str, &str)> {
    let end = command.find(".app/")?;
    let (path, name) = (&command[..end + 4], command[..end].rsplit('/').next()?);
    let own = HOME.join("Applications");
    let installed =
        [Path::new("/Applications"), Path::new("/System/Applications"), &own].iter().any(|folder| Path::new(path).starts_with(folder));
    (installed && !command.contains("/Library/") && !path.contains("/../")).then_some((path, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_does_not_choose_the_server_of_tmux() {
        let base = std::env::temp_dir().join(format!("whodo-tmux-{}", std::process::id()));
        let (own, project) = (base.join("tmux-501"), base.join("project"));
        [&own, &project].iter().for_each(|folder| std::fs::create_dir_all(folder).unwrap());
        let of = |socket: std::path::PathBuf| label_of(&socket.display().to_string(), &own);
        assert_eq!(of(own.join("work")).as_deref(), Some("work"));
        assert_eq!([of(project.join("s")), of(own.join("../project/s")), of("s".into()), of("/".into())], [None, None, None, None]);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_way_back_from_there() {
        crate::lang::set(crate::lang::Lang::En);
        for (prefix, outer, expected) in [
            ("C-b", "", "Back to whodo: Ctrl+b, then d"),
            ("C-b", "C-b", "Back to whodo: Ctrl+b twice, then d"),
            ("C-a", "C-b", "Back to whodo: Ctrl+a, then d"),
            ("M-x", "C-b", "Back to whodo: Alt+x, then d"),
            ("", "", "Back to whodo: Ctrl+b, then d"),
        ] {
            assert_eq!(way_back(prefix, outer), expected);
        }
    }

    #[test]
    fn apps() {
        assert_eq!(app_of("/Applications/iTerm.app/Contents/MacOS/iTerm2"), Some(("/Applications/iTerm.app", "iTerm")));
        assert_eq!(app_of("/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal").unwrap().1, "Terminal");
        assert_eq!(app_of("/Applications/Claude.app/Contents/Library/Helper.app/Contents/MacOS/x"), None);
        // Whatever a process calls itself, nothing is opened from where it may write.
        for odd in
            ["/tmp/x/ChatGPT.app/Contents/Resources/codex", "/Applications/../tmp/ChatGPT.app/codex", "/Applicationsx/ChatGPT.app/codex"]
        {
            assert_eq!(app_of(odd), None);
        }
        assert_eq!(app_of("-zsh"), None);
    }

    #[test]
    fn rex_gets_only_real_panes() {
        assert!(go_to_rex("block:x; rm").is_none());
        assert!(go_to_rex("--help").is_none());
    }

    #[test]
    fn tern_gets_only_numbers() {
        assert!(["", "--help", "5; rm", "@focused"].iter().all(|pane| go_to_tern(pane, None).is_none()));
    }

    #[test]
    fn a_message_is_in_no_argument() {
        let script = r#"case "$*" in *secret*) exit 1 ;; esac; [ "$(cat "${1#--prompt-file=}")" = "a secret 'x' çığ" ]"#;
        let words = ["/bin/sh", "-c", script, "sh", "--prompt=a secret 'x' çığ"].map(str::to_owned);
        assert_eq!(act(&words), Outcome::Done);
    }

    #[test]
    fn only_orders_of_whodo_are_orders() {
        let is = |line: &str| is_order(&line.split(' ').map(str::to_owned).collect::<Vec<_>>());
        for good in [
            "paseo permit allow id request",
            "paseo permit deny id request",
            "paseo permit allow id request --input={}",
            "paseo send --no-wait --behavior queue --prompt=--x id",
            "paseo stop id",
            "opencode stop ses_a",
        ] {
            assert!(is(good), "{good}");
        }
        for bad in [
            "paseo run --provider=claude x",
            "paseo permit allow id --all",
            "paseo permit deny id request --input={}",
            "paseo send --no-wait --behavior interrupt --prompt=x id",
            "paseo send id --prompt=x",
            "paseo stop --all",
            "paseo stop ",
            "paseo",
            "sh -c x",
            "",
        ] {
            assert!(!is(bad), "{bad}");
        }
        assert!(!is_order(&[]));
    }

    #[test]
    fn a_command_that_fails_is_told() {
        let run = |script: &str| act(&["/bin/sh".into(), "-c".into(), script.into()]);
        assert_eq!((run("true"), run("false")), (Outcome::Done, Outcome::Failed));
        assert_eq!((act(&["/no/such".into()]), act(&[])), (Outcome::Failed, Outcome::Failed));
    }
}
