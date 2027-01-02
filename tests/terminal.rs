//! The screen in a terminal of its own, which answers nothing by itself.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

struct Terminal {
    ours: File,
    theirs: OwnedFd,
    /// How it was before whodo began.
    before: (u64, u64, u64, u64),
    whodo: Child,
    shown: String,
}

fn modes(fd: i32) -> (u64, u64, u64, u64) {
    // SAFETY: filled by the call before it is read.
    unsafe {
        let mut modes = std::mem::zeroed::<libc::termios>();
        assert_eq!(libc::tcgetattr(fd, &mut modes), 0);
        (modes.c_iflag as u64, modes.c_oflag as u64, modes.c_cflag as u64, modes.c_lflag as u64)
    }
}

impl Terminal {
    fn new(args: &[&str]) -> Terminal {
        Terminal::with(args, &[])
    }

    fn with(args: &[&str], variables: &[(&str, &str)]) -> Terminal {
        let (mut ours, mut theirs) = (0, 0);
        let mut size = libc::winsize { ws_row: 30, ws_col: 100, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: the descriptors are written by the call, and owned by nobody else.
        let (ours, theirs) = unsafe {
            // Linux only reads the size, macOS wants to be able to write it.
            let size = &raw mut size;
            assert_eq!(libc::openpty(&mut ours, &mut theirs, std::ptr::null_mut(), std::ptr::null_mut(), size), 0);
            (File::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs))
        };
        let before = modes(theirs.as_raw_fd());
        let mut whodo = Command::new(env!("CARGO_BIN_EXE_whodo"));
        whodo.args(args).env_clear().env("TERM", "xterm-256color").env("PATH", "/usr/bin:/bin").env("WHODO_LANG", "en");
        whodo.env("HOME", std::env::temp_dir().join("whodo-nobody")).envs(variables.iter().copied());
        let side = || theirs.try_clone().unwrap();
        whodo.stdin(side()).stdout(side()).stderr(side());
        let whodo = whodo.spawn().unwrap();
        Terminal { ours, theirs, before, whodo, shown: String::new() }
    }

    /// Take what it has written. A program cannot even end while nobody does.
    fn take(&mut self) {
        let mut ready = libc::pollfd { fd: self.ours.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid entry.
        if unsafe { libc::poll(&mut ready, 1, 20) } > 0 {
            let mut buffer = [0; 65536];
            let n = self.ours.read(&mut buffer).unwrap_or(0);
            self.shown += &String::from_utf8_lossy(&buffer[..n]);
        }
    }

    /// Wait until it has shown these words; how long that took.
    fn shows(&mut self, words: &str) -> Duration {
        let began = Instant::now();
        while !self.shown.contains(words) {
            assert!(began.elapsed() < Duration::from_secs(20), "no {words} in {:?}", self.shown);
            self.take();
        }
        began.elapsed()
    }

    fn types(&mut self, keys: &str) {
        self.ours.write_all(keys.as_bytes()).unwrap();
    }

    /// What it ends with, if it does.
    fn ends(&mut self) -> Option<i32> {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(20) {
            self.take();
            if let Ok(Some(status)) = self.whodo.try_wait() {
                return status.code();
            }
        }
        None
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.whodo.kill();
        self.ends();
    }
}

/// Whether these bytes end with neither half a letter nor half a sequence.
#[cfg(target_os = "macos")]
fn is_whole(bytes: &[u8]) -> bool {
    let Ok(mut text) = std::str::from_utf8(bytes) else { return false };
    while let Some(begin) = text.find('\x1b') {
        text = &text[begin + 1..];
        let end = match text.chars().next() {
            Some('[') => text[1..].find(|c| matches!(c, '@'..='~')).map(|end| end + 2),
            Some(']') => text.find(['\x07', '\\']).map(|end| end + 1),
            _ => None,
        };
        let Some(end) = end else { return false };
        text = &text[end..];
    }
    true
}

/// Paseo copies the screen just when whodo draws it anew for another size, and cannot while it has read half a sequence. Only a Mac lets
/// whodo wait until all was read.
#[cfg(target_os = "macos")]
#[test]
fn paseo_never_reads_half_a_sequence() {
    let mut terminal = Terminal::with(&["--demo"], &[("PASEO_TERMINAL_ID", "1")]);
    terminal.shows("Release notes for 2.4");
    for (ws_row, ws_col) in [(41, 67), (52, 105), (38, 44), (50, 140)].into_iter().cycle().take(40) {
        let size = libc::winsize { ws_row, ws_col, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: only reads the size, and only tells whodo of it.
        unsafe {
            assert_eq!(libc::ioctl(terminal.ours.as_raw_fd(), libc::TIOCSWINSZ, &size), 0);
            assert_eq!(libc::kill(terminal.whodo.id() as i32, libc::SIGWINCH), 0);
        }
        let (began, mut all) = (Instant::now(), Vec::new());
        while !all.ends_with(b"\x1b[?2026l") || all.len() < 2000 {
            assert!(began.elapsed() < Duration::from_secs(20), "no new picture in {}", String::from_utf8_lossy(&all));
            let mut buffer = [0; 65536];
            let n = terminal.ours.read(&mut buffer).unwrap();
            assert!(is_whole(&buffer[..n]), "{:?}", String::from_utf8_lossy(&buffer[..n]));
            all.extend_from_slice(&buffer[..n]);
        }
    }
    terminal.types("q");
    assert_eq!(terminal.ends(), Some(0));
}

#[test]
fn a_terminal_that_answers_nothing_waits_for_nothing() {
    let mut terminal = Terminal::new(&["--demo"]);
    terminal.shows("\x1b]11;?"); // whodo asks for its background
    let took = terminal.shows("Release notes for 2.4");
    assert!(took < Duration::from_secs(2), "{took:?}"); // it used to be as long by itself
    terminal.types("q");
    assert_eq!(terminal.ends(), Some(0));
}

#[test]
fn whoever_ends_it_early_gets_his_terminal_back() {
    for (keys, code) in [("q", 0), ("\x03", 0)] {
        let mut terminal = Terminal::new(&["--demo"]);
        terminal.shows("\x1b[?1049h");
        terminal.types(keys); // before there is anything else to see
        assert_eq!(terminal.ends(), Some(code), "{keys:?}");
        terminal.shows("\x1b[?1049l");
        assert_eq!(modes(terminal.theirs.as_raw_fd()), terminal.before, "{keys:?}");
    }
}

#[test]
fn an_answer_on_its_way_is_not_forgotten() {
    let mut terminal = Terminal::new(&["--demo"]);
    terminal.shows("Release notes for 2.4");
    terminal.types("a");
    terminal.shows("yes, allow");
    std::thread::sleep(Duration::from_millis(700));
    terminal.types("y\x03");
    assert_eq!(terminal.ends(), Some(0));
    // The demo may have answered in time.
    terminal.shows("\x1b[?1049l");
    if !terminal.shown.contains("Allowed: ") {
        terminal.shows("No confirmation yet from Release notes for 2.4");
    }
}
