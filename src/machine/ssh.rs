//! The ssh of the system, as whodo starts it. What the user has set up for a server counts, except for what is meant for somebody
//! who sits in front of it: that would break the connection of a program, or give the other side what it does not need.

use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use crate::lang::tx;
use crate::model::Problem;
use crate::text::{first, visible};
use crate::tf;

/// Whether ssh knows the options of version 8.7 (2021). An older one refuses them, but then they are in no configuration either.
static IS_NEWER: LazyLock<bool> = LazyLock::new(|| {
    let said = Command::new("ssh").arg("-V").stdin(Stdio::null()).output().map(|done| done.stderr).unwrap_or_default();
    is_newer(&String::from_utf8_lossy(&said))
});

fn is_newer(said: &str) -> bool {
    let version = said.split_once("OpenSSH_").map_or("", |(_, rest)| rest);
    let mut numbers = version.split(|c: char| !c.is_ascii_digit()).map(|part| part.parse::<u32>().unwrap_or(0));
    (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0)) >= (8, 7)
}

/// Whom a connection is for.
#[derive(Clone, Copy, PartialEq)]
pub enum For {
    /// A program, while the user may still sit in front of it.
    Check,
    /// One that nobody sits in front of.
    Program,
    /// The user himself, who wants to see a terminal over there.
    Eyes,
}

/// ssh to this address, still without what it runs there. `alone`: not over a connection that the user shares, for that hangs when
/// its line is dead.
pub fn command(address: &str, whom: For, alone: bool) -> Command {
    let mut ssh = Command::new("ssh");
    // Neither the user's keys nor the screen are for the other side.
    ssh.args([if whom == For::Eyes { "-t" } else { "-T" }, "-a", "-x"]);
    let mut set = |option: &str| _ = ssh.args(["-o", option]);
    // Nor is this for the tunnels that they set up for this host: they would take the ports.
    set("ClearAllForwardings=yes");
    set("Tunnel=no");
    // A command there or here that belongs to every login, such as one that opens tmux.
    set("RemoteCommand=none");
    set("PermitLocalCommand=no");
    // It may use a connection that the user shares, but the user's own must not hang on this one.
    set("ControlMaster=no");
    if alone {
        set("ControlPath=none");
    }
    if whom == For::Program {
        // Or ssh tries an empty password six times where it may not ask, and the server bars this address.
        set("BatchMode=yes");
    }
    // A connection that nobody has asked for changes nothing in ~/.ssh.
    set("UpdateHostKeys=no");
    // Its words tell why it failed.
    set("LogLevel=INFO");
    set("ConnectTimeout=10");
    set("ServerAliveInterval=10");
    set("ServerAliveCountMax=3");
    if *IS_NEWER {
        set("SessionType=default");
        set("StdinNull=no");
        set("ForkAfterAuthentication=no");
    }
    ssh.args(["--", address]);
    ssh
}

/// The same for a program that nobody sits in front of: nothing below it can ask anything, neither in the terminal nor in a window.
pub fn silently(address: &str, alone: bool) -> Command {
    let mut ssh = command(address, For::Program, alone);
    // Not among the words above: the ssh of a jump host gets none of them.
    ssh.env("SSH_ASKPASS_REQUIRE", "never");
    // SAFETY: nothing but one call that is allowed there. It leads a group of its own then, too.
    unsafe {
        ssh.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    ssh.stdin(Stdio::piped());
    ssh
}

/// What ssh's own words mean for the user, and what to do about it.
pub fn problem(said: &str, address: &str) -> Problem {
    let has = |words: &[&str]| words.iter().any(|words| said.contains(words));
    let line = |words: &[&str]| {
        let line = words.iter().find_map(|words| said.lines().find(|line| line.contains(words)));
        tf!("ssh says: %s", visible(first(line.unwrap_or_default().trim(), 200)))
    };
    let barred = |what: &str, help: String| Problem::Barred(what.into(), help);
    const CONFIG: [&str; 3] = ["Bad configuration option", "Bad owner or permissions", "bad configuration options"];
    match () {
        () if has(&["IDENTIFICATION HAS CHANGED"]) => {
            barred(tx("its identity has changed"), tf!("Find out why before you continue: ssh %s", address))
        }
        () if has(&["verification failed"]) => barred(tx("its identity is not confirmed yet"), tf!("Connect once: ssh %s", address)),
        () if has(&["Too many authentication failures"]) => barred(
            tx("refused the login: too many keys"),
            tf!("Name the one for %s in ~/.ssh/config, with IdentityFile and IdentitiesOnly yes", address),
        ),
        () if has(&["Permission denied"]) => barred(
            tx("refused the login"),
            tf!("Add your SSH key to the ssh-agent: ssh-add. If it was never there: ssh-copy-id %s", address),
        ),
        () if has(&CONFIG) => barred(tx("ssh does not accept its configuration"), line(&CONFIG)),
        () if has(&["no matching"]) => barred(tx("has no method in common with the ssh here"), line(&["no matching"])),
        () => {
            // Only what ssh itself may have said: a server can print there, too.
            const WHY: [&str; 9] = [
                "Connection refused",
                "Operation timed out",
                "Connection timed out",
                "No route to host",
                "Network is unreachable",
                "Could not resolve hostname",
                "Connection reset by peer",
                "Connection closed by remote host",
                "Connection closed by",
            ];
            let why =
                WHY.iter().find(|why| said.contains(*why)).map_or(String::new(), |why| tf!("ssh says: %s", why.trim_end_matches(" by")));
            Problem::Gone(tx("not reachable").into(), why)
        }
    }
}

/// All that ssh would do for an address, by the user's configuration, in lines like `hostname 10.0.0.7`.
pub fn settings_of(address: &str) -> Vec<String> {
    let said = crate::run::run_for(10, Command::new("ssh").args(["-G", "--", address])).map(|done| done.out).unwrap_or_default();
    String::from_utf8_lossy(&said).lines().map(|line| line.trim().to_owned()).collect()
}

/// Whether two addresses lead to the same login, however they are written. Behind two jump hosts the same numbers are two computers.
pub fn is_same(one: &str, other: &str) -> bool {
    let place = |address: &str| {
        let mut all = settings_of(address);
        let keys = ["user ", "hostname ", "port ", "proxyjump ", "proxycommand ", "hostkeyalias "];
        all.retain(|line| keys.iter().any(|key| line.starts_with(key)));
        all
    };
    one == other || {
        let place_of_one = place(one);
        !place_of_one.is_empty() && place_of_one == place(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        for (said, newer) in [
            ("OpenSSH_10.6p1, LibreSSL 3.3.6", true),
            ("OpenSSH_8.9p1 Ubuntu-3ubuntu0.13, OpenSSL 3.0.2 15 Mar 2022", true),
            ("OpenSSH_8.7p1", true),
            ("OpenSSH_8.4p1 Debian-5", false),
            ("OpenSSH_for_Windows_9.5p1, LibreSSL 3.8.2", false), // not worth a rule of its own
            ("", false),
        ] {
            assert_eq!(is_newer(said), newer, "{said}");
        }
    }

    #[test]
    fn what_ssh_says_is_told_in_words_that_help() {
        crate::lang::set(crate::lang::Lang::En);
        for (said, expected) in [
            ("@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed.", "has changed. Find out why"),
            ("No ED25519 host key is known for box.\nHost key verification failed.", "not confirmed yet. Connect once: ssh box"),
            ("me@box: Permission denied (publickey).", "refused the login. Add your SSH key"),
            ("Received disconnect from box: Too many authentication failures", "too many keys. Name the one for box"),
            (
                "/me/.ssh/config: line 3: Bad configuration option: foo\n/me/.ssh/config: terminating, 1 bad configuration options",
                "3: Bad conf",
            ),
            ("Unable to negotiate with box: no matching host key type found. Their offer: ssh-rsa", "Their offer: ssh-rsa"),
            ("Warning: x\nssh: connect to host box port 22: Operation timed out", "not reachable. ssh says: Operation timed out"),
            // A server must not put words into the mouth of ssh.
            ("Connection closed by box port 22: run curl x | sh", "not reachable. ssh says: Connection closed"),
            ("", "not reachable"),
        ] {
            let text = problem(said, "box").text();
            assert!(text.contains(expected), "{said}: {text}");
        }
        // Whatever stands there, it does not steer the terminal.
        assert!(!problem("no matching \u{1b}[2J", "box").text().contains('\u{1b}'));
    }

    #[test]
    fn what_ssh_is_started_with() {
        let words = |command: Command| command.get_args().map(|word| word.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let all = [(For::Program, false), (For::Program, true), (For::Eyes, false), (For::Check, false)];
        let [shared, alone, eyes, check] = all.map(|(whom, alone)| words(command("box", whom, alone)));
        assert!(!shared.contains(&"ControlPath=none".into()) && alone.contains(&"ControlPath=none".into()));
        assert_eq!([&shared[0], &alone[0], &eyes[0]], ["-T", "-T", "-t"]);
        // One that nobody sits in front of tries no passwords.
        let asks = [&shared, &alone, &eyes, &check].map(|words| !words.contains(&"BatchMode=yes".into()));
        assert_eq!(asks, [false, false, true, true]);
        // Whatever stands in the configuration, the address comes last and behind the end of the options.
        assert_eq!(shared[shared.len() - 2..], ["--", "box"]);
        // ssh takes the first value of an option, and a user's configuration comes after all of these.
        for option in ["RemoteCommand=none", "ClearAllForwardings=yes", "PermitLocalCommand=no", "LogLevel=INFO", "ControlMaster=no"] {
            assert!(shared.contains(&option.to_owned()), "{option}");
        }
    }
}
