//! Running other programs. None of them gets the keyboard, and none can hold whodo up forever.

use std::io::{self, ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub struct Done {
    pub well: bool,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

/// Bytes; no program that whodo asks says more.
const MOST: usize = 100_000_000;

/// Run a program to its end, or stop it after `seconds`. What it leaves running in the background, with its output still
/// open, is not waited for.
pub fn run_for(seconds: u64, command: &mut Command) -> io::Result<Done> {
    run_with(seconds, command, Stdio::null())
}

/// The same with something to read.
pub fn run_with(seconds: u64, command: &mut Command, input: Stdio) -> io::Result<Done> {
    let mut child = command.stdin(input).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut done = Done { well: false, out: vec![], err: vec![] };
    let mut buffer = vec![0; 65536];
    let mut status = None;
    loop {
        let over = status.is_some(); // then this round reads what it said last
        let fd = |pipe: Option<i32>| libc::pollfd { fd: pipe.unwrap_or(-1), events: libc::POLLIN, revents: 0 };
        let mut ready = [fd(out.as_ref().map(AsRawFd::as_raw_fd)), fd(err.as_ref().map(AsRawFd::as_raw_fd))];
        let open = out.is_some() || err.is_some();
        // SAFETY: two valid entries; the pipes stay open during the call, and -1 is skipped.
        let said = unsafe { libc::poll(ready.as_mut_ptr(), 2, if open { 20 } else { 2 }) };
        if ready[0].revents != 0 && !take(&mut out, &mut buffer, &mut done.out) {
            out = None;
        }
        if ready[1].revents != 0 && !take(&mut err, &mut buffer, &mut done.err) {
            err = None;
        }
        if status.is_none() {
            status = child.try_wait()?;
        }
        if let Some(status) = status.filter(|_| over && said == 0 || !open) {
            done.well = status.success();
            return Ok(done);
        }
        if Instant::now() > end || done.out.len() + done.err.len() > MOST {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ErrorKind::TimedOut.into());
        }
    }
}

/// Read what is there; false at the end.
fn take(pipe: &mut Option<impl Read>, buffer: &mut [u8], to: &mut Vec<u8>) -> bool {
    match pipe.as_mut().map(|pipe| pipe.read(buffer)) {
        Some(Ok(n @ 1..)) => {
            to.extend_from_slice(&buffer[..n]);
            true
        }
        Some(Err(e)) if e.kind() == ErrorKind::Interrupted => true,
        _ => false,
    }
}

/// Start a program and see for a while whether it fails; one that goes on is left alone.
pub fn starts(command: &mut Command, seconds: u64) -> bool {
    let Ok(mut child) = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        if let Ok(Some(status)) = child.try_wait() {
            return status.success();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::spawn(move || child.wait());
    true
}

/// What a program prints; nothing if it cannot be run.
pub fn output(program: &str, args: &[&str]) -> String {
    run_for(40, Command::new(program).args(args)).map(|done| String::from_utf8_lossy(&done.out).into_owned()).unwrap_or_default()
}

/// Start a program and leave it to itself.
pub fn start(program: &str, args: &[&str]) -> io::Result<()> {
    let mut child = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Set where whodo began anew by itself: nobody started it just now.
pub const AGAIN: &str = "WHODO_AGAIN";

/// whodo itself once more. After an update Linux still names the file that ran, which Homebrew has removed; the name that
/// whodo was started with leads to the new one. That name stays, for the next time.
pub fn again() -> Command {
    let name = std::env::args_os().next().unwrap_or_else(|| "whodo".into());
    let file = std::env::current_exe().ok().filter(|file| file.exists());
    let mut whodo = Command::new(file.as_deref().map_or(name.as_os_str(), Path::as_os_str));
    whodo.arg0(name);
    whodo
}

/// A word as a shell takes it literally.
pub fn quoted(word: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !word.is_empty() && word.chars().all(safe) { word.into() } else { format!("'{}'", word.replace('\'', "'\"'\"'")) }
}

/// Where a program is found on this PATH.
pub fn which(program: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(program))
        .find(|path| path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_end_one_way_or_the_other() {
        let run = |seconds, script: &str| run_for(seconds, Command::new("/bin/sh").args(["-c", script]));
        let done = run(9, "echo out; echo err >&2; exit 3").unwrap();
        assert_eq!((done.well, &done.out[..], &done.err[..]), (false, &b"out\n"[..], &b"err\n"[..]));
        assert!(run(9, "head -c 1000000 /dev/zero").is_ok_and(|done| done.well && done.out.len() == 1_000_000));
        assert_eq!(run(1, "exec sleep 9").err().map(|e| e.kind()), Some(ErrorKind::TimedOut));
        let since = Instant::now();
        let done = run(9, "sleep 5 & echo out").unwrap(); // what stays behind keeps the output open
        assert!((0..50).all(|_| run(9, "echo out").unwrap().out == b"out\n"));
        assert!(done.well && done.out == b"out\n" && since.elapsed().as_secs() < 4);
        assert!(starts(Command::new("/bin/sleep").arg("30"), 0) && !starts(&mut Command::new("/usr/bin/false"), 5));
        assert_eq!(output("/no/such/program", &[]), "");
        assert_eq!(output("/bin/cat", &[]), ""); // it gets no keyboard
    }
}
