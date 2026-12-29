//! Linux: nearly everything is in /proc.

use std::fs;
use std::io::Write;
use std::sync::LazyLock;

use super::rest::{Linux, Waker, of_linux};
use super::{Proc, Procs, plain_args};
use crate::model::Rest;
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

/// When this computer goes to sleep, and what keeps it awake.
pub fn rest() -> (Rest, Vec<Waker>) {
    let entries = |folder: &str| crate::paths::entries(folder);
    let has = |folder: &str, start: &str| {
        entries(folder).iter().any(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(start)))
    };
    // SAFETY: only asks for a number.
    let own = format!("/run/user/{}", unsafe { libc::getuid() });
    let desktop = setting(&["XDG_CURRENT_DESKTOP"]);
    let battery = entries("/sys/class/power_supply").into_iter().find_map(|folder| {
        let read = |name: &str| fs::read_to_string(folder.join(name)).ok().map(|text| text.trim().to_owned());
        let number = |name: &str| read(name)?.parse::<f64>().ok();
        let drains = read("type")? == "Battery" && read("scope").as_deref() != Some("Device") && read("status")? == "Discharging";
        let hours = |left: &str, rate: &str| Some(number(left)? / number(rate).filter(|rate| *rate > 0.0)?);
        let hours = hours("energy_now", "power_now").or_else(|| hours("charge_now", "current_now"));
        drains.then(|| Some((number("capacity")? as i64, hours.map(|hours| (60.0 * hours) as i64))))?
    });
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
        desktop: desktop.is_some() || has("/tmp/.X11-unix", "X") || has(&own, "wayland-"),
        desktop_idle: gnome,
        battery,
    })
}

pub fn notify(text: &str) {
    let screen = ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()));
    if screen && run::start("notify-send", &["--app-name=whodo", "--", text]).is_ok() {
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
