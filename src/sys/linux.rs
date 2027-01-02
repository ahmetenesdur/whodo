//! Linux: nearly everything is in /proc.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use super::rest::{Linux, Waker, of_linux};
use super::{Proc, Procs, plain_args};
use crate::model::Rest;
use crate::paths::entries;
use crate::run;

fn number(name: libc::c_int) -> f64 {
    // SAFETY: only asks for a number.
    (unsafe { libc::sysconf(name) }).max(1) as f64
}

fn text(path: String) -> Option<String> {
    Some(String::from_utf8_lossy(&fs::read(path).ok()?).into_owned())
}

/// `known`: only the Mac needs it.
pub fn processes(_known: &[i32]) -> Procs {
    let (tick, page) = (number(libc::_SC_CLK_TCK), number(libc::_SC_PAGESIZE));
    let uptime = text("/proc/uptime".into()).and_then(|t| t.split(' ').next()?.parse().ok()).unwrap_or(0.0);
    let mut pids: Vec<i32> =
        fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
    pids.sort_unstable();
    pids.into_iter().filter_map(|pid| Some((pid, one(pid, tick, page, uptime)?))).collect()
}

/// None if it ended while looking, or is hidden from this user.
fn one(pid: i32, tick: f64, page: f64, uptime: f64) -> Option<Proc> {
    let stat = text(format!("/proc/{pid}/stat"))?;
    let (head, rest) = stat.rsplit_once(')')?; // the name before it may hold anything
    let memory = text(format!("/proc/{pid}/statm"))?;
    let mut pages = memory.split_whitespace().skip(1).map(|n| n.parse::<f64>().unwrap_or(0.0));
    let (resident, shared) = (pages.next()?, pages.next()?);
    let args = text(format!("/proc/{pid}/cmdline"))?.replace('\0', " ");
    let v: Vec<&str> = rest.split_whitespace().collect(); // proc(5) counts fields from 1; v[0] is its field 3
    let ticks = |i: usize| v.get(i).and_then(|n| n.parse::<f64>().ok()).map(|n| n / tick);
    let (spent, reaped) = (ticks(11)? + ticks(12)?, ticks(13)? + ticks(14)?);
    let age = (uptime - ticks(19)?).max(0.01);
    let mut args = crate::text::joined(&args);
    if args.is_empty() {
        args = format!("[{}]{}", head.split_once('(')?.1, if v[0] == "Z" { " <defunct>" } else { "" });
    }
    Some(Proc {
        ppid: v[1].parse().ok()?,
        cpu: 100.0 * spent / age.max(1.0), // one that has just begun has no average yet
        spent,
        age,
        reaped,
        mem: (resident - shared) * page / 1_073_741_824.0,
        args: plain_args(&args),
    })
}

/// Whole-machine counters since boot: user, system, idle, nice.
pub fn cpu_ticks() -> [u64; 4] {
    let stat = text("/proc/stat".into()).unwrap_or_default();
    let v: Vec<u64> = stat.lines().next().unwrap_or("").split_whitespace().skip(1).map(|n| n.parse().unwrap_or(0)).collect();
    let at = |i: usize| v.get(i).copied().unwrap_or(0);
    [at(0), at(2) + at(5) + at(6), at(3) + at(4), at(1)]
}

pub fn open_files(pids: &[i32]) -> Vec<(i32, String)> {
    let links =
        |pid: i32| fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten().filter_map(|e| fs::read_link(e.path()).ok());
    pids.iter().flat_map(|&pid| links(pid).map(move |path| (pid, path.to_string_lossy().into_owned()))).collect()
}

/// An environment variable of a process of this user.
pub fn variable(pid: i32, name: &str) -> Option<String> {
    let all = fs::read(format!("/proc/{pid}/environ")).ok()?;
    let found = all.split(|b| *b == 0).find_map(|v| v.strip_prefix(name.as_bytes())?.strip_prefix(b"="))?;
    Some(String::from_utf8_lossy(found).into_owned()).filter(|v| !v.is_empty())
}

/// The words that a process was started with.
pub fn arguments(pid: i32) -> Vec<String> {
    let all = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let all = all.strip_suffix(b"\0").unwrap_or(&all);
    all.split(|b| *b == 0).map(|word| String::from_utf8_lossy(word).into_owned()).collect()
}

/// Each connection of an ssh of this user: its process, the port at this end, and the other end.
pub fn connections_of_ssh() -> Vec<(i32, u16, String)> {
    let is_ssh = |pid: &i32| text(format!("/proc/{pid}/comm")).is_some_and(|name| name.trim() == "ssh");
    let pids: Vec<i32> =
        entries(Path::new("/proc")).iter().filter_map(|path| path.file_name()?.to_str()?.parse().ok()).filter(is_ssh).collect();
    let sockets: Vec<(u16, String, String)> = ["tcp", "tcp6"]
        .iter()
        .flat_map(|kind| text(format!("/proc/net/{kind}")).unwrap_or_default().lines().skip(1).filter_map(socket).collect::<Vec<_>>())
        .collect();
    let files = open_files(&pids).into_iter();
    files
        .filter_map(|(pid, file)| sockets.iter().find(|(.., name)| *name == file).map(|(port, there, _)| (pid, *port, there.clone())))
        .collect()
}

/// A line of `/proc/net/tcp`, if it is a connection: the port at this end, the other end, and its name among the open files.
fn socket(line: &str) -> Option<(u16, String, String)> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let port = u16::from_str_radix(words.get(1)?.rsplit(':').next()?, 16).ok()?;
    (words[3] == "01").then(|| (port, words[2].to_owned(), format!("socket:[{}]", words.get(9).unwrap_or(&""))))
}

/// The folder a process works in.
pub fn folder(pid: i32) -> Option<String> {
    Some(fs::read_link(format!("/proc/{pid}/cwd")).ok()?.to_string_lossy().into_owned())
}

/// The terminal of a process, like `pts/3`.
pub fn terminal(pid: i32) -> Option<String> {
    let device = fs::read_link(format!("/proc/{pid}/fd/0")).ok()?;
    let device = device.to_str()?.strip_prefix("/dev/")?;
    (device.starts_with("pts/") || device.starts_with("tty")).then(|| device.to_owned())
}

/// In percent.
pub fn memory_free() -> Option<i64> {
    let all = text("/proc/meminfo".into())?;
    let kb = |name: &str| all.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')?.split_whitespace().next()?.parse::<f64>().ok());
    Some((100.0 * kb("MemAvailable")? / kb("MemTotal")?).round() as i64)
}

/// Whether systemd is just stopping the service of this process, or the process has ended by now. No answer counts as no: where
/// `systemctl` cannot be asked, Docker would never be shown otherwise.
pub fn is_ending(pid: i32) -> bool {
    let groups = text(format!("/proc/{pid}/cgroup")).unwrap_or_default();
    let service = groups.lines().find_map(|line| line.rsplit('/').next().filter(|name| name.ends_with(".service")));
    service.is_some_and(|name| run::output("systemctl", &["is-active", name]).trim() == "deactivating")
        || !Path::new(&format!("/proc/{pid}")).exists()
}

/// Whether /tmp is emptied when the computer starts: it is kept in memory, or systemd is told to do so.
pub fn empties_tmp() -> bool {
    static EMPTIES: LazyLock<bool> = LazyLock::new(|| {
        let mounts = text("/proc/mounts".into()).unwrap_or_default();
        let in_memory = mounts.lines().any(|line| line.split(' ').skip(1).take(2).eq(["/tmp", "tmpfs"]));
        // A file replaces those of the same name in the folders before it. Then the first rule by the names of the files counts:
        // `D` empties it, other kinds only take away what is old.
        let folders = ["/usr/lib/tmpfiles.d", "/usr/local/lib/tmpfiles.d", "/run/tmpfiles.d", "/etc/tmpfiles.d"];
        let files = folders.iter().flat_map(entries).filter(|path| path.extension().is_some_and(|end| end == "conf"));
        let files: BTreeMap<_, _> = files.map(|path| (path.file_name().unwrap_or_default().to_owned(), path)).collect();
        let kind_in = |rules: String| {
            let mut rules = rules.lines().map(str::split_whitespace).filter_map(|mut words| Some((words.next()?, words.next()?)));
            rules.find(|(kind, path)| *path == "/tmp" && !kind.starts_with('#')).map(|(kind, _)| kind.to_owned())
        };
        in_memory
            || files
                .values()
                .filter_map(|path| text(path.display().to_string()))
                .find_map(kind_in)
                .is_some_and(|kind| kind.starts_with('D'))
    });
    *EMPTIES
}

/// When this computer goes to sleep, and what keeps it awake.
pub fn rest() -> (Rest, Vec<Waker>) {
    // What sends a computer to sleep, by the first 15 letters of its name. It may belong to the desktop of somebody else, or to
    // the screen on which people log in.
    const SLEEPERS: [&str; 11] = [
        "gsd-power",
        "csd-power",
        "org_kde_powerde",
        "xfce4-power-man",
        "mate-power-mana",
        "lxqt-powermanag",
        "cosmic-idle",
        "swayidle",
        "hypridle",
        "xautolock",
        "xidlehook",
    ];
    let sleeper = |process: PathBuf| fs::read_to_string(process.join("comm")).is_ok_and(|name| SLEEPERS.contains(&name.trim()));
    // The computer around a container, WSL or a machine like those of UTM, Parallels, VMware and VirtualBox has a mind of its own.
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().to_lowercase();
    let is_guest = ["/.dockerenv", "/run/.containerenv"].iter().any(|file| Path::new(file).exists())
        || ["microsoft", "orbstack"].iter().any(|name| kernel.contains(name))
        || ["apple", "parallels", "oracle", "vmware", "qemu", "lxc", "lxc-libvirt", "systemd-nspawn", "openvz", "docker", "podman", "wsl"]
            .contains(&run::output("systemd-detect-virt", &[]).trim());
    let desktop = setting(&["XDG_CURRENT_DESKTOP"]);
    let battery = battery();
    // Only GNOME tells after how long it sends the computer to sleep.
    let gnome = desktop.as_deref().filter(|name| name.contains("GNOME")).and_then(|_| {
        let of = if battery.is_some() { "battery" } else { "ac" };
        let get = |key: String| run::output("gsettings", &["get", "org.gnome.settings-daemon.plugins.power", &key]);
        match get(format!("sleep-inactive-{of}-type")).trim().trim_matches('\'') {
            "" => None,
            "nothing" | "blank" => Some(0),
            _ => get(format!("sleep-inactive-{of}-timeout")).split_whitespace().last()?.parse().ok(),
        }
    });
    of_linux(&Linux {
        settings: &run::output("loginctl", &["show-session"]),
        inhibitors: &run::output("systemd-inhibit", &["--list", "--no-pager", "--no-legend"]),
        lid: !entries("/proc/acpi/button/lid").is_empty(),
        desktop: desktop.is_some() || is_guest || entries("/proc").into_iter().any(sleeper),
        desktop_idle: gnome,
        battery,
    })
}

/// How full all batteries are together, in percent, and for how many minutes, if the computer runs on them.
fn battery() -> Option<(i64, Option<i64>)> {
    let (mut drains, mut now, mut full, mut rate, mut told) = (false, 0.0, 0.0, 0.0, None);
    for folder in entries("/sys/class/power_supply") {
        let read = |name: &str| fs::read_to_string(folder.join(name)).map(|text| text.trim().to_owned()).unwrap_or_default();
        // Of energy and charge a battery has one.
        let number = |one: &str, other: &str| read(one).parse().or_else(|_| read(other).parse()).unwrap_or(0.0_f64);
        if read("type") == "Battery" && read("scope") != "Device" {
            drains |= read("status") == "Discharging";
            now += number("energy_now", "charge_now");
            full += number("energy_full", "charge_full");
            rate += number("power_now", "current_now");
            told = told.or(read("capacity").parse().ok());
        }
    }
    let percent = if full > 0.0 { Some((100.0 * now / full) as i64) } else { told }; // some tell only that
    percent.filter(|_| drains).map(|percent| (percent, (rate > 0.0 && now > 0.0).then_some((60.0 * now / rate) as i64)))
}

pub fn notify(title: &str, text: &str) {
    let screen = ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()));
    if screen && run::start("notify-send", &["--app-name=whodo", "--", title, text]).is_ok() {
        return;
    }
    // A server: the bell reaches the terminal on the user's side.
    let mut out = std::io::stdout();
    let _ = out.write_all(b"\x07").and_then(|()| out.flush());
}

fn setting(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
}

pub fn language() -> Option<String> {
    setting(&["LC_ALL", "LC_MESSAGES", "LANG"])
}

/// (decimal, thousands) of the user's region. The C library this program is built with knows no regions, so the common
/// ones are here.
pub fn separators() -> (String, String) {
    static REGION: LazyLock<String> = LazyLock::new(|| setting(&["LC_ALL", "LC_NUMERIC", "LANG"]).unwrap_or_default());
    let region = REGION.split(['.', '@']).next().unwrap_or("");
    let (decimal, thousands) = match (region, region.split('_').next().unwrap_or("")) {
        ("de_CH" | "de_LI" | "fr_CH" | "it_CH", _) => (".", "’"),
        ("es_MX" | "es_US" | "es_PR" | "es_DO" | "es_GT" | "es_HN" | "es_NI" | "es_PA" | "es_PE" | "es_SV", _) => (".", ","),
        ("en_ZA", _) => (",", " "),
        (
            _,
            "tr" | "de" | "es" | "it" | "nl" | "pt" | "id" | "da" | "el" | "ro" | "hr" | "sl" | "sr" | "vi" | "ca" | "gl" | "is" | "az",
        ) => (",", "."),
        (
            _,
            "fr" | "ru" | "uk" | "pl" | "cs" | "sk" | "sv" | "nb" | "nn" | "no" | "fi" | "hu" | "bg" | "lt" | "lv" | "et" | "be" | "kk",
        ) => (",", " "),
        _ => (".", ","),
    };
    (decimal.into(), thousands.into())
}
