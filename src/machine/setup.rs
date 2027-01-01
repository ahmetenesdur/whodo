//! `whodo --add-machine`, `--machines` and `--remove-machine`: what one does with other computers outside of the screen.

use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::ssh::For;
use super::{Machine, helper, ssh};
use crate::canvas::wide;
use crate::config::{self, FILE, MachineRule, Rules, reason, rules};
use crate::lang::tx;
use crate::model::{MachineLook, Problem};
use crate::paths::HOME;
use crate::run::{quoted, run_for};
use crate::{clock, tf};

/// Wait until it is clear how a computer is; a slow line takes its time for the program.
fn settled(machine: &mut Machine) -> MachineLook {
    let end = clock::mono() + 300.0;
    loop {
        let look = machine.look();
        if !look.is_connecting() || clock::mono() > end {
            return look;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Check a computer step by step and write it to the configuration; says what to do when something is missing. Returns the exit
/// code.
pub fn add(address: &str, name: &str) -> i32 {
    // As people write it, and as ssh reads it.
    let has_port = |address: &str| address.rsplit_once(':').is_some_and(|(host, port)| !host.contains(':') && is_number(port));
    let address = &if has_port(address) { format!("ssh://{address}") } else { address.to_owned() };
    let mut name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        // me@web.example.com:22 -> web, but a whole IP address
        let host = address.trim_start_matches("ssh://").rsplit('@').next().unwrap_or("");
        let host = host.rsplit_once(':').filter(|(_, port)| is_number(port)).map_or(host, |(host, _)| host);
        let is_ip = host.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b':');
        name = if is_ip { host } else { host.split('.').next().unwrap_or(host) }.into();
    }
    if let Some(known) = rules().machine.iter().find(|m| ssh::is_same(&m.ssh, address)) {
        println!("{}", tf!("This machine has already been added as '%s'", &known.name));
        return 0;
    }
    if rules().machine.iter().any(|m| m.name == name) {
        eprintln!(
            "whodo: {}",
            tf!("Another machine is called '%s' already. Give this one a name: whodo --add-machine %s NAME", &name, address)
        );
        return 2;
    }
    let section = format!("[machine.{name}]\nssh = {address}\n");
    if name.contains(['[', ']']) {
        eprintln!("whodo: {}", tx("a name has no [ or ] in it"));
        return 2;
    }
    let before = fs::read_to_string(&*FILE).unwrap_or_default();
    let gap = if before.is_empty() {
        ""
    } else if before.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let addition = format!("{gap}{section}");
    if let Err(why) = config::parse(&(before + &addition), Rules::default()) {
        eprintln!("whodo: {why}");
        return 2;
    }
    let failed = |why: &str| {
        eprintln!("{}", tf!("Not added. %s: %s", &name, why));
        1
    };
    println!("{}", tf!("Connecting to %s…", address));
    // With the terminal, so that ssh can ask whether to trust a computer it does not know.
    let mut first = before_him(address);
    first.args(["exit 0"]).stdin(Stdio::inherit()).stdout(Stdio::null()).stderr(Stdio::piped());
    match first.output() {
        Err(e) => return failed(&reason(&e)),
        Ok(done) if !done.status.success() => {
            let said = String::from_utf8_lossy(&done.stderr);
            // Later the same words more often mean that this computer is offline, so only this check blames the address.
            let lost = said.contains("Could not resolve");
            return failed(&if lost {
                tf!("cannot find a computer at this address: %s", address)
            } else {
                ssh::problem(&said, address).text()
            });
        }
        Ok(_) => println!("✓ {}", tx("SSH lets you in")),
    }
    if !checks_keys(address) {
        println!("! {}", tx("Your ssh takes any computer for this one: StrictHostKeyChecking is off for it"));
    }
    super::end_by_signal();
    let look = settled(&mut Machine::new(&MachineRule { name: name.clone(), ssh: address.clone(), ..MachineRule::default() }).start());
    match (&look.look, &look.problem) {
        (Some(s), _) => println!("✓ {}", tf!("Connected. Agents: %d", s.agents.len())),
        (_, Some(Problem::Empty(what))) if what == tx("Paseo is not running") => {
            println!("○ {}", tx("Paseo is not running there; its agents will appear once it is"))
        }
        // It was let in a moment ago, when it could ask the user something.
        (_, Some(Problem::Barred(what, _))) if what == tx("refused the login") => {
            return failed(tx("SSH asks for something each time, like the passphrase of your key. Add the key to your ssh-agent: ssh-add"));
        }
        (_, None | Some(Problem::Connecting)) => return failed(tx("it took too long to answer")),
        (_, Some(problem)) => return failed(&problem.text()),
    }
    let place = FILE.display().to_string();
    let write = || -> io::Result<()> {
        fs::create_dir_all(FILE.parent().unwrap_or(&FILE))?;
        fs::File::options().append(true).create(true).open(&*FILE)?.write_all(addition.as_bytes())
    };
    if let Err(e) = write() {
        eprintln!("{}", tf!("Could not write %s: %s", place, reason(&e)));
        return 1;
    }
    println!("✓ {}", tf!("Added as '%s' to %s", &name, place));
    println!("{}", tx("Open whodo to see it. One that is already open shows it in a moment."));
    0
}

/// ssh for somebody who sits in front of the terminal and can be asked there, if anybody does.
fn before_him(address: &str) -> Command {
    if !io::stdin().is_terminal() {
        return ssh::silently(address, false);
    }
    let mut ssh = ssh::command(address, For::Check, false);
    ssh.env("SSH_ASKPASS_REQUIRE", "never"); // no window for it
    ssh
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Whether ssh makes sure that a computer is the one it was the last time.
fn checks_keys(address: &str) -> bool {
    !ssh::settings_of(address).iter().any(|line| ["stricthostkeychecking false", "stricthostkeychecking no"].contains(&line.as_str()))
}

/// The same without an address: offer the names that ssh knows.
pub fn offer() -> i32 {
    let known: Vec<&str> = rules().machine.iter().map(|m| m.ssh.as_str()).collect();
    let mut names = hosts(&HOME.join(".ssh/config"), 3);
    names.retain(|name| !known.contains(&name.as_str()));
    if names.is_empty() || !io::stdin().is_terminal() {
        eprintln!("whodo: {}", tx("the address is missing, as in: whodo --add-machine me@server"));
        return 2;
    }
    println!("{}", tx("Your ssh knows these computers:"));
    for (i, name) in names.iter().enumerate() {
        println!("{:>3}  {name}", i + 1);
    }
    print!("{} ", tx("Which one? Its number, or another address:"));
    let mut answer = String::new();
    if io::stdout().flush().and_then(|()| io::stdin().lock().read_line(&mut answer)).is_err() || answer.trim().is_empty() {
        return 2;
    }
    let answer = answer.trim();
    let chosen = answer.parse::<usize>().ok().and_then(|number| names.get(number.checked_sub(1)?));
    add(chosen.map_or(answer, String::as_str), "")
}

/// The names in a configuration of ssh and in what it includes, without patterns and without those that only Git goes to.
fn hosts(file: &Path, depth: usize) -> Vec<String> {
    let (mut found, mut block): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for line in fs::read_to_string(file).unwrap_or_default().lines() {
        let mut words =
            line.split(|c: char| c.is_whitespace() || c == '=').filter(|word| !word.is_empty()).map(|word| word.trim_matches('"'));
        let Some(key) = words.next().map(str::to_lowercase) else { continue };
        match key.as_str() {
            "host" => {
                found.append(&mut block);
                let is_name = |word: &&str| !word.contains(['*', '?', '!']);
                block = words.take_while(|word| !word.starts_with('#')).filter(is_name).map(str::to_owned).collect();
            }
            "match" => found.append(&mut block),
            "user" if words.next() == Some("git") => block.clear(),
            "include" if depth > 0 => {
                found.append(&mut block);
                let base = file.parent().filter(|_| depth == 3).map_or_else(|| HOME.join(".ssh"), Path::to_path_buf);
                let place = |word: &str| word.strip_prefix("~/").map_or_else(|| base.join(word), |rest| HOME.join(rest));
                found.extend(words.flat_map(|word| matching(&place(word))).flat_map(|file| hosts(&file, depth - 1)));
            }
            _ => {}
        }
    }
    found.append(&mut block);
    let mut seen = std::collections::HashSet::new();
    let of_git = ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org", "git.sr.ht", "ssh.dev.azure.com", "ssh.github.com"];
    found.retain(|name| !of_git.contains(&name.as_str()) && seen.insert(name.clone()));
    found
}

/// The files of a pattern with `*` in its last part.
fn matching(pattern: &Path) -> Vec<std::path::PathBuf> {
    let name = pattern.file_name().unwrap_or_default().to_string_lossy();
    let Some((start, end)) = name.split_once('*') else { return vec![pattern.to_path_buf()] };
    let files = pattern.parent().and_then(|folder| fs::read_dir(folder).ok()).into_iter().flatten().flatten().map(|file| file.path());
    let fits = |path: &std::path::PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        !name.starts_with('.') && name.len() >= start.len() + end.len() && name.starts_with(start) && name.ends_with(end)
    };
    let mut files: Vec<_> = files.filter(fits).collect();
    files.sort();
    files
}

/// `whodo --machines`: how each of them is. The exit code tells whether all of them can be seen.
pub fn list() -> i32 {
    let rules = &rules().machine;
    if rules.is_empty() {
        println!("{}", tx("No other computer yet. Add one with: whodo --add-machine me@server"));
        return 0;
    }
    super::end_by_signal();
    let mut machines: Vec<Machine> = rules.iter().map(|rule| Machine::new(rule).start()).collect();
    let room = rules.iter().map(|rule| wide(&rule.name)).max().unwrap_or(0);
    let mut is_well = true;
    for (rule, machine) in rules.iter().zip(&mut machines) {
        let look = settled(machine);
        is_well &= !look.is_missed();
        let (mark, mut text) = match (&look.look, &look.problem) {
            (Some(s), None) => ("✓", tf!("Connected. Agents: %d", s.agents.len())),
            (_, Some(Problem::Gone(what, _))) if rule.may_be_off => ("○", what.clone() + ", " + tx("but you have said that it may be off")),
            (_, Some(Problem::Empty(what))) => ("○", what.clone()),
            (_, problem) => ("!", problem.as_ref().map_or_else(String::new, Problem::text)),
        };
        if rule.watch_only {
            text += &format!(" · {}", tx("watch only"));
        }
        let gap = " ".repeat((room - wide(&rule.name)) as usize);
        println!("{mark} {}{gap}  {text}", rule.name);
    }
    i32::from(!is_well)
}

/// `whodo --remove-machine`: out of the configuration, and nothing of whodo stays over there.
pub fn remove(name: &str) -> i32 {
    let rules = &rules().machine;
    let Some(rule) = rules.iter().find(|m| m.name == name) else {
        let names: Vec<&str> = rules.iter().map(|m| m.name.as_str()).collect();
        let names = if names.is_empty() { "–".into() } else { names.join(", ") };
        eprintln!("whodo: {}", tf!("No machine is called '%s'. There are: %s", name, names));
        return 2;
    };
    let place = FILE.display().to_string();
    let text = fs::read_to_string(&*FILE).unwrap_or_default();
    if let Err(e) = fs::write(&*FILE, config::without(&text, name)) {
        eprintln!("{}", tf!("Could not write %s: %s", place, reason(&e)));
        return 1;
    }
    println!("✓ {}", tf!("Removed '%s' from %s", name, place));
    if let Some(other) = rules.iter().find(|m| m.name != name && ssh::is_same(&m.ssh, &rule.ssh)) {
        println!("○ {}", tf!("'%s' is the same computer, so whodo's helper stays there", &other.name));
        return 0;
    }
    let errand = format!("exec sh -c {}", quoted(helper::CLEAN));
    let done = run_for(40, ssh::silently(&rule.ssh, false).arg(&errand));
    if done.is_ok_and(|done| done.well) {
        println!("✓ {}", tx("Nothing of whodo is left over there"));
    } else {
        println!("○ {}", tx("whodo could not delete its helper there. If it is still there, this does:"));
        println!("  ssh {} 'rm -rf ~/.local/share/whodo ~/.cache/whodo'", quoted(&rule.ssh));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_that_ssh_knows() {
        let folder = std::env::temp_dir().join(format!("whodo-hosts-{}", std::process::id()));
        fs::create_dir_all(folder.join("config.d")).unwrap();
        let write = |name: &str, text: &str| fs::write(folder.join(name), text).unwrap();
        write(
            "config",
            "Include config.d/*.conf\n# Host commented\nHost dev-01 dev-02\n  HostName 10.0.0.7\nHost *.example.com !x *\n  User me\n\
             Host=studio # mine\n\thostname = s\nHost github.com\n  User git\nHost work-git\n  HostName git.work\n  User git\nHost dev-01\n\
             Match host x\n  User y\nHost \"last\"\n",
        );
        write("config.d/a.conf", "host box\n");
        write("config.d/b.txt", "host not-this\n");
        assert_eq!(hosts(&folder.join("config"), 3), ["box", "dev-01", "dev-02", "studio", "last"]);
        assert!(hosts(&folder.join("none"), 3).is_empty());
        fs::remove_dir_all(folder).unwrap();
    }
}
