//! macOS: `ps` for all processes, since only it may see those of other users, and the kernel itself for the rest.

use std::ffi::{CStr, c_char, c_int, c_long, c_uint, c_void};
use std::mem::{size_of, zeroed};
use std::ptr;
use std::sync::LazyLock;

use super::rest::{Waker, of_mac};
use super::{Proc, Procs, plain_args};
use crate::lang::tx;
use crate::model::Rest;
use crate::run;

pub fn processes(known: &[i32]) -> Procs {
    // The finished children of known processes are counted before ps looks, so that a child ending in between is missed
    // for one round instead of counted twice.
    let seen: std::collections::HashMap<i32, (f64, f64)> = known.iter().map(|pid| (*pid, usage(*pid))).collect();
    let list = run::output("/bin/ps", &["-Awwo", "pid=,ppid=,pcpu=,time=,etime=,rss=,args="]);
    list.lines().filter_map(|line| one(line, &seen)).collect()
}

fn one(line: &str, seen: &std::collections::HashMap<i32, (f64, f64)>) -> Option<(i32, Proc)> {
    let mut rest = line.trim_start();
    let mut next = || {
        let (word, after) = rest.split_once(char::is_whitespace)?;
        rest = after.trim_start();
        Some(word)
    };
    let (pid, ppid, cpu, spent, age, rss) = (next()?.parse().ok()?, next()?.parse().ok()?, next()?, next()?, next()?, next()?);
    let args = rest.trim_end();
    if args.is_empty() {
        return None;
    }
    let (reaped, memory) = seen.get(&pid).copied().unwrap_or_else(|| usage(pid));
    let mem = if memory > 0.0 { memory } else { rss.parse::<f64>().ok()? / 1_048_576.0 };
    let cpu = cpu.replace(',', ".").parse().ok()?;
    Some((pid, Proc { ppid, cpu, spent: clock(spent)?, age: clock(age)?, reaped, mem, args: plain_args(args) }))
}

/// Seconds in ps's `[days-][hours:]minutes:seconds`.
fn clock(text: &str) -> Option<f64> {
    let (days, rest) = text.split_once('-').unwrap_or(("0", text));
    let mut total = 0.0;
    for part in rest.split(':') {
        total = total * 60.0 + part.replace(',', ".").parse::<f64>().ok()?;
    }
    Some(total + days.parse::<f64>().ok()? * 86400.0)
}

/// (CPU seconds of its finished children and theirs, GB as Activity Monitor counts them); zeros for other users.
fn usage(pid: i32) -> (f64, f64) {
    static SECONDS: LazyLock<f64> = LazyLock::new(|| {
        #[repr(C)]
        struct Timebase {
            numer: u32,
            denom: u32,
        }
        unsafe extern "C" {
            fn mach_timebase_info(info: *mut Timebase) -> c_int;
        }
        let mut base = Timebase { numer: 1, denom: 1 };
        // SAFETY: fills in the struct it gets.
        unsafe { mach_timebase_info(&mut base) };
        base.numer as f64 / base.denom.max(1) as f64 / 1e9
    });
    // SAFETY: flavor 1 fills in a rusage_info_v1, for which any bytes are valid.
    let info = unsafe {
        let mut info = zeroed::<libc::rusage_info_v1>();
        if libc::proc_pid_rusage(pid, 1, (&raw mut info).cast()) != 0 {
            return (0.0, 0.0);
        }
        info
    };
    // The footprint is memory of its own, without what others share.
    ((info.ri_child_user_time + info.ri_child_system_time) as f64 * *SECONDS, info.ri_phys_footprint as f64 / 1_073_741_824.0)
}

/// Whole-machine counters since boot: user, system, idle, nice. They start over at 2^32.
pub fn cpu_ticks() -> [u64; 4] {
    unsafe extern "C" {
        fn mach_host_self() -> c_uint;
        fn host_statistics(host: c_uint, flavor: c_int, info: *mut c_uint, count: *mut c_uint) -> c_int;
    }
    static HOST: LazyLock<c_uint> = LazyLock::new(|| unsafe { mach_host_self() });
    let (mut ticks, mut count) = ([0; 4], 4);
    // SAFETY: flavor 3, HOST_CPU_LOAD_INFO, writes at most `count` numbers.
    unsafe { host_statistics(*HOST, 3, ticks.as_mut_ptr(), &mut count) };
    ticks.map(u64::from)
}

/// Whether the system is just stopping the service of this process, so that a connection would start it again: only on Linux.
pub fn is_ending(_: i32) -> bool {
    false
}

/// Whether /tmp is emptied when the computer starts: macOS always does that.
pub fn empties_tmp() -> bool {
    true
}

pub fn open_files(pids: &[i32]) -> Vec<(i32, String)> {
    pids.iter().flat_map(|&pid| files_of(pid).into_iter().map(move |path| (pid, path))).collect()
}

fn files_of(pid: i32) -> Vec<String> {
    const LIST: c_int = 1; // PROC_PIDLISTFDS
    const PATH: c_int = 2; // PROC_PIDFDVNODEPATHINFO
    const VNODE: u32 = 1; // PROX_FDTYPE_VNODE
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Fd {
        fd: i32,
        kind: u32,
    }
    #[repr(C, align(8))]
    struct Place {
        about: [u8; 24 + 152], // proc_fileinfo, vnode_info
        path: [u8; 1024],
    }
    let one = size_of::<Fd>() as c_int;
    // SAFETY: every call gets a buffer together with its size, and what comes back is plain numbers and bytes.
    unsafe {
        let need = libc::proc_pidinfo(pid, LIST, 0, ptr::null_mut(), 0);
        if need <= 0 {
            return vec![];
        }
        let mut fds = vec![Fd { fd: 0, kind: 0 }; (need / one) as usize + 16];
        let got = libc::proc_pidinfo(pid, LIST, 0, fds.as_mut_ptr().cast(), fds.len() as c_int * one);
        fds.truncate((got.max(0) / one) as usize);
        let mut found = vec![];
        for fd in fds.iter().filter(|fd| fd.kind == VNODE) {
            let mut place = zeroed::<Place>();
            let size = size_of::<Place>() as c_int;
            if libc::proc_pidfdinfo(pid, fd.fd, PATH, (&raw mut place).cast(), size) == size
                && let Ok(path) = CStr::from_bytes_until_nul(&place.path)
                && !path.is_empty()
            {
                found.push(path.to_string_lossy().into_owned());
            }
        }
        found
    }
}

/// How many words a process of this user was started with, and these and its environment, each ended by a zero.
fn start_of(pid: i32) -> Option<(usize, Vec<u8>)> {
    let mut which = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size = 0;
    // SAFETY: the first call asks for the size, the second gets a buffer that large.
    let all = unsafe {
        if libc::sysctl(which.as_mut_ptr(), 3, ptr::null_mut(), &mut size, ptr::null_mut(), 0) != 0 {
            return None;
        }
        let mut all = vec![0u8; size];
        if libc::sysctl(which.as_mut_ptr(), 3, all.as_mut_ptr().cast(), &mut size, ptr::null_mut(), 0) != 0 {
            return None;
        }
        all.truncate(size);
        all
    };
    // The number of arguments, the program's path, zeros, the arguments, the environment.
    let count = u32::from_ne_bytes(all.get(..4)?.try_into().ok()?) as usize;
    let rest = &all[4..];
    let path = rest.iter().position(|b| *b == 0)?;
    let start = path + rest[path..].iter().position(|b| *b != 0)?;
    Some((count, rest[start..].to_owned()))
}

/// An environment variable of a process of this user. macOS keeps that of its own programs to itself.
pub fn variable(pid: i32, name: &str) -> Option<String> {
    let (count, all) = start_of(pid)?;
    let found = all.split(|b| *b == 0).skip(count).find_map(|v| v.strip_prefix(name.as_bytes())?.strip_prefix(b"="))?;
    Some(String::from_utf8_lossy(found).into_owned()).filter(|v| !v.is_empty())
}

/// The words that a process of this user was started with.
pub fn arguments(pid: i32) -> Vec<String> {
    let Some((count, all)) = start_of(pid) else { return vec![] };
    all.split(|b| *b == 0).take(count).map(|word| String::from_utf8_lossy(word).into_owned()).collect()
}

/// Each connection of an ssh of this user: its process, the port at this end, and the other end.
pub fn connections_of_ssh() -> Vec<(i32, u16, String)> {
    let said = run::output("/usr/sbin/lsof", &["-nP", "-a", "-c", "ssh", "-iTCP", "-sTCP:ESTABLISHED", "-Fpn"]);
    let (mut all, mut pid) = (vec![], 0);
    for line in said.lines() {
        if let Some(number) = line.strip_prefix('p') {
            pid = number.parse().unwrap_or(0);
        } else if let Some((here, there)) = line.strip_prefix('n').and_then(|ends| ends.split_once("->"))
            && let Some(port) = here.rsplit(':').next().and_then(|port| port.parse().ok())
        {
            all.push((pid, port, there.into()));
        }
    }
    all
}

/// The folder a process works in.
pub fn folder(pid: i32) -> Option<String> {
    const FOLDERS: c_int = 9; // PROC_PIDVNODEPATHINFO: the working folder, then the root
    #[repr(C, align(8))]
    struct Places {
        about: [u8; 152], // vnode_info
        path: [u8; 1024],
        root: [u8; 152 + 1024],
    }
    let size = size_of::<Places>() as c_int;
    // SAFETY: the buffer is as large as said, and any bytes are valid in it.
    let places = unsafe {
        let mut places = zeroed::<Places>();
        if libc::proc_pidinfo(pid, FOLDERS, 0, (&raw mut places).cast(), size) != size {
            return None;
        }
        places
    };
    let path = CStr::from_bytes_until_nul(&places.path).ok()?;
    (!path.is_empty()).then(|| path.to_string_lossy().into_owned())
}

/// The terminal of a process, like `ttys003`.
pub fn terminal(pid: i32) -> Option<String> {
    unsafe extern "C" {
        /// `devname` has one buffer for all threads.
        fn devname_r(device: libc::dev_t, kind: libc::mode_t, name: *mut c_char, room: c_int) -> *mut c_char;
    }
    let size = size_of::<libc::proc_bsdinfo>() as c_int;
    // SAFETY: the buffer is a proc_bsdinfo, for which any bytes are valid; devname_r writes a C string that fits, or returns null.
    unsafe {
        let mut info = zeroed::<libc::proc_bsdinfo>();
        if libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) != size || info.e_tdev == u32::MAX {
            return None;
        }
        let device = info.e_tdev as libc::dev_t;
        let mut room = [0; 64];
        let name = devname_r(device, libc::S_IFCHR, room.as_mut_ptr(), room.len() as c_int);
        let name = (!name.is_null()).then(|| CStr::from_ptr(name).to_string_lossy().into_owned()).filter(|name| name.starts_with("tty"));
        // macOS keeps a list of these names, and the first terminal after a restart is in it as `stdin`.
        name.or_else(|| {
            use std::os::unix::fs::MetadataExt;
            let name = format!("ttys{:03}", libc::minor(device));
            let about = std::fs::metadata(format!("/dev/{name}")).ok()?;
            (about.rdev() as libc::dev_t == device).then_some(name)
        })
    }
}

/// In percent, as `memory_pressure -Q` tells it.
pub fn memory_free() -> Option<i64> {
    let (mut level, mut size) = (0i32, size_of::<i32>());
    // SAFETY: the buffer is as large as said.
    let failed = unsafe { libc::sysctlbyname(c"kern.memorystatus_level".as_ptr(), (&raw mut level).cast(), &mut size, ptr::null_mut(), 0) };
    (failed == 0).then_some(level as i64)
}

/// When this Mac goes to sleep, and what keeps it awake.
pub fn rest() -> (Rest, Vec<Waker>) {
    let pmset = |args: &[&str]| run::output("/usr/bin/pmset", args);
    let lid = run::output("/usr/sbin/ioreg", &["-r", "-k", "AppleClamshellState", "-d", "1"]);
    of_mac(&pmset(&["-g"]), &pmset(&["-g", "assertions"]), &pmset(&["-g", "batt"]), &lid)
}

pub fn notify(text: &str) {
    let _ = run::start(
        "/usr/bin/osascript",
        // After `--` nothing is an option: a text may begin with `-e`, and that would run it.
        &[
            "-e",
            "on run a",
            "-e",
            "display notification (item 1 of a) with title (item 2 of a)",
            "-e",
            "end run",
            "--",
            text,
            tx("My agents"),
        ],
    );
}

// ---- the user's settings

type Ref = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFLocaleDecimalSeparator: Ref;
    static kCFLocaleGroupingSeparator: Ref;
    fn CFLocaleCopyCurrent() -> Ref;
    fn CFLocaleGetValue(locale: Ref, key: Ref) -> Ref;
    fn CFLocaleCopyPreferredLanguages() -> Ref;
    fn CFArrayGetCount(array: Ref) -> c_long;
    fn CFArrayGetValueAtIndex(array: Ref, index: c_long) -> Ref;
    fn CFStringGetCString(text: Ref, buffer: *mut c_char, size: c_long, encoding: u32) -> u8;
    fn CFRelease(thing: Ref);
}

/// # Safety
/// `text` is a CFString or null.
unsafe fn string(text: Ref) -> Option<String> {
    const UTF8: u32 = 0x0800_0100;
    let mut buffer = [0 as c_char; 64];
    if text.is_null() || unsafe { CFStringGetCString(text, buffer.as_mut_ptr(), buffer.len() as c_long, UTF8) } == 0 {
        return None;
    }
    // SAFETY: CFStringGetCString ended it with a zero.
    Some(unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy().into_owned())
}

pub fn language() -> Option<String> {
    // SAFETY: the array is checked before use and released once; its strings are copied before that.
    unsafe {
        let all = CFLocaleCopyPreferredLanguages();
        if all.is_null() {
            return None;
        }
        let first = if CFArrayGetCount(all) > 0 { string(CFArrayGetValueAtIndex(all, 0)) } else { None };
        CFRelease(all);
        first
    }
}

/// (decimal, thousands) from the system's region settings, as in the user's other apps.
pub fn separators() -> (String, String) {
    // SAFETY: the locale is checked before use and released once; its strings are copied before that.
    let (decimal, thousands) = unsafe {
        let here = CFLocaleCopyCurrent();
        if here.is_null() {
            return (".".into(), ",".into());
        }
        let found = (string(CFLocaleGetValue(here, kCFLocaleDecimalSeparator)), string(CFLocaleGetValue(here, kCFLocaleGroupingSeparator)));
        CFRelease(here);
        found
    };
    let thousands = thousands.unwrap_or_else(|| ",".into());
    let blank = !thousands.is_empty() && thousands.chars().all(char::is_whitespace);
    (decimal.filter(|d| !d.is_empty()).unwrap_or_else(|| ".".into()), if blank { " ".into() } else { thousands })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_of_ps() {
        for (text, seconds) in [("0:01.50", 1.5), ("12:34", 754.0), ("1:00:00", 3600.0), ("2-01:00:00", 176_400.0), ("0:01,50", 1.5)] {
            assert_eq!(clock(text), Some(seconds), "{text}");
        }
        assert_eq!(clock("-"), None);
    }

    #[test]
    fn memory_as_the_system_tells_it() {
        let told = run::output("/usr/bin/memory_pressure", &["-Q"]);
        let told: i64 = told.rsplit(' ').next().unwrap().trim().trim_end_matches('%').parse().unwrap();
        assert!((memory_free().unwrap() - told).abs() <= 3);
    }
}
