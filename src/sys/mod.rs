//! What only the operating system knows. Both halves have the same functions.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;

pub mod rest;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(not(target_os = "macos"))]
mod linux;
#[cfg(not(target_os = "macos"))]
pub use linux::*;

pub const MAC: bool = cfg!(target_os = "macos");

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proc {
    pub ppid: i32,
    /// Percent of one core.
    pub cpu: f64,
    /// CPU seconds of its own.
    pub spent: f64,
    /// Seconds since it began.
    pub age: f64,
    /// CPU seconds of its finished children and theirs.
    pub reaped: f64,
    /// GB.
    pub mem: f64,
    pub args: String,
}

pub type Procs = IndexMap<i32, Proc>;

/// The children of every process.
pub fn kids(procs: &Procs) -> HashMap<i32, Vec<i32>> {
    let mut found: HashMap<i32, Vec<i32>> = HashMap::new();
    for (pid, p) in procs {
        found.entry(p.ppid).or_default().push(*pid);
    }
    found
}

/// A process and all that it started.
pub fn tree(pid: i32, kids: &HashMap<i32, Vec<i32>>) -> Vec<i32> {
    let (mut out, mut stack, mut seen) = (vec![], vec![pid], HashSet::new());
    while let Some(pid) = stack.pop() {
        if seen.insert(pid) {
            out.push(pid);
            stack.extend(kids.get(&pid).into_iter().flatten());
        }
    }
    out
}

pub fn cores() -> f64 {
    // SAFETY: only asks for a number.
    static CORES: LazyLock<f64> = LazyLock::new(|| (unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }).max(1) as f64);
    *CORES
}

/// The number of the user that a file belongs to; a process has a folder in /proc on Linux.
pub fn owner(path: impl AsRef<std::path::Path>) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().map(|about| about.uid())
}

/// Whether a process belongs to this user. A Mac does not tell anybody the arguments of another one's.
pub fn is_own(pid: i32) -> bool {
    // SAFETY: only asks for a number.
    if MAC { !arguments(pid).is_empty() } else { owner(format!("/proc/{pid}")) == Some(unsafe { libc::geteuid() }) }
}

/// (free, whole) bytes of the disk with a path.
pub fn disk(path: &std::path::Path) -> (f64, f64) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return (0.0, 0.0) };
    // SAFETY: a zeroed statvfs is valid, and the path is a C string that outlives the call.
    unsafe {
        let mut s = std::mem::zeroed::<libc::statvfs>();
        match libc::statvfs(path.as_ptr(), &mut s) {
            0 => (s.f_bavail as f64 * s.f_frsize as f64, s.f_blocks as f64 * s.f_frsize as f64),
            _ => (0.0, 0.0),
        }
    }
}

/// Whether an open file of this program is one end of a connection to another program.
pub fn is_pipe(file: i32) -> bool {
    // SAFETY: a zeroed stat is valid and fstat fills it in.
    unsafe {
        let mut about = std::mem::zeroed::<libc::stat>();
        libc::fstat(file, &mut about) == 0 && matches!(about.st_mode & libc::S_IFMT, libc::S_IFIFO | libc::S_IFSOCK)
    }
}

/// Whether somebody still reads from an open file of this program; a file or a terminal always counts.
pub fn is_read(file: i32) -> bool {
    let mut about = libc::pollfd { fd: file, events: libc::POLLOUT, revents: 0 };
    // SAFETY: one valid entry, and no waiting.
    unsafe { libc::poll(&mut about, 1, 0) < 1 || about.revents & (libc::POLLHUP | libc::POLLERR) == 0 }
}

/// CPU seconds that this program took, with its finished children.
pub fn time_used() -> f64 {
    let seconds = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    let of = |whom: libc::c_int| {
        // SAFETY: a zeroed rusage is valid and getrusage fills it in.
        let used = unsafe {
            let mut used = std::mem::zeroed::<libc::rusage>();
            libc::getrusage(whom, &mut used);
            used
        };
        seconds(used.ru_utime) + seconds(used.ru_stime)
    };
    of(libc::RUSAGE_SELF) + of(libc::RUSAGE_CHILDREN)
}

/// A command line with every way to start omp written as `omp`. Linux often runs it as `bun /usr/local/bin/omp`, and Tern
/// brings one of its own, on the Mac in a folder with a space in its name.
pub fn plain_args(args: &str) -> String {
    static OMP: LazyLock<Regex> = LazyLock::new(|| {
        let folder = r"(?:\S*/Library/Application Support/)?(?:\S*/)?";
        let omp = r"(?:\S*/)?omp(?:/versions/[^/\s]+)?|\S*/pi-coding-agent/dist/cli\.js";
        Regex::new(&format!(r"^{folder}(?:bun(?:\.exe)? )?(?:{omp})(?P<rest> |$)")).unwrap()
    });
    OMP.replace(args, "omp$rest").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_start_omp() {
        for (args, expected) in [
            ("omp --mode rpc-ui", "omp --mode rpc-ui"),
            ("/opt/homebrew/bin/omp", "omp"),
            ("bun /usr/local/bin/omp -p", "omp -p"),
            ("/a/bun.exe /b/@oh-my-pi/pi-coding-agent/dist/cli.js __omp_worker_daemon", "omp __omp_worker_daemon"),
            ("/Users/me/Library/Application Support/Tern/omp/bin/omp --restore /a b.jsonl", "omp --restore /a b.jsonl"),
            ("/Users/me/Library/Application Support/Tern/omp/versions/19.8.15 __omp_worker_daemon", "omp __omp_worker_daemon"),
            ("/home/me/.local/share/tern/omp/versions/19.8.15", "omp"),
            ("/Users/me/Library/Application Support/Other/run omp", "/Users/me/Library/Application Support/Other/run omp"),
            ("vim /Users/me/Library/Application Support/Tern/omp", "vim /Users/me/Library/Application Support/Tern/omp"),
            ("bun /home/me/omp.ts", "bun /home/me/omp.ts"),
            ("cat /usr/local/bin/omp", "cat /usr/local/bin/omp"),
        ] {
            assert_eq!(plain_args(args), expected);
        }
    }

    #[test]
    fn this_process_is_seen() {
        let me = std::process::id() as i32;
        let mut child = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let id = child.id() as i32;
        let procs = processes(&[]);
        assert_eq!((procs[&id].ppid, procs[&id].args.ends_with("sleep 30")), (me, true));
        assert!(procs[&me].mem > 0.0 && procs[&me].age >= 0.0 && tree(me, &kids(&procs)).contains(&id));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(folder(me).as_deref(), std::env::current_dir().unwrap().canonicalize().unwrap().to_str());
        assert!(cpu_ticks().iter().sum::<u64>() > 0);
        assert!(memory_free().is_none_or(|free| (0..=100).contains(&free)));
        let (free, whole) = disk(std::path::Path::new("/"));
        assert!(0.0 < free && free <= whole);
    }

    #[test]
    fn open_files_and_environment() {
        let folder = std::env::temp_dir().canonicalize().unwrap().join(format!("whodo-files-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("held");
        let id = "01a2b3a6-fe7e-727d-8b76-732b8c883830";
        let mut child = std::process::Command::new("/usr/bin/tail")
            .args(["-f", "/dev/null"])
            .env("PASEO_AGENT_ID", id)
            .stdin(std::fs::File::create(&path).unwrap())
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        let mut seen = false;
        for _ in 0..100 {
            seen = open_files(&[pid]).iter().any(|(p, file)| *p == pid && file == path.to_str().unwrap());
            if seen && variable(pid, "PASEO_AGENT_ID").as_deref() == Some(id) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let found = variable(pid, "PASEO_AGENT_ID");
        child.kill().unwrap();
        child.wait().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        assert!(seen);
        if !MAC {
            assert_eq!(found.as_deref(), Some(id)); // macOS hides the environment of its own programs
        }
    }
}
