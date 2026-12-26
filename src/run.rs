//! Running other programs. None of them gets the keyboard, and none can hold whodo up forever.

use std::io::{self, ErrorKind, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

pub struct Done {
    pub well: bool,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

fn collect(pipe: Option<impl Read + Send + 'static>, to: mpsc::Sender<(bool, Vec<u8>)>, is_out: bool) {
    let Some(mut pipe) = pipe else { return };
    thread::spawn(move || {
        let mut all = vec![];
        let _ = pipe.read_to_end(&mut all);
        let _ = to.send((is_out, all));
    });
}

/// Run a program to its end, or stop it after `seconds`.
pub fn run_for(seconds: u64, command: &mut Command) -> io::Result<Done> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (to, from) = mpsc::channel();
    collect(child.stdout.take(), to.clone(), true);
    collect(child.stderr.take(), to, false);
    let end = std::time::Instant::now() + Duration::from_secs(seconds);
    let mut done = Done { well: false, out: vec![], err: vec![] };
    loop {
        match from.recv_timeout(end.saturating_duration_since(std::time::Instant::now())) {
            Ok((true, all)) => done.out = all,
            Ok((false, all)) => done.err = all,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ErrorKind::TimedOut.into());
            }
        }
    }
    // It closed its output, so it is ending, unless it went on in the background.
    loop {
        if let Some(status) = child.try_wait()? {
            done.well = status.success();
            return Ok(done);
        }
        if std::time::Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(2));
    }
}

/// What a program prints; nothing if it cannot be run.
pub fn output(program: &str, args: &[&str]) -> String {
    run_for(40, Command::new(program).args(args)).map(|done| String::from_utf8_lossy(&done.out).into_owned()).unwrap_or_default()
}

/// Start a program and leave it to itself.
pub fn start(program: &str, args: &[&str]) -> io::Result<()> {
    let mut child = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    thread::spawn(move || child.wait());
    Ok(())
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
        assert_eq!(output("/no/such/program", &[]), "");
        assert_eq!(output("/bin/cat", &[]), ""); // it gets no keyboard
    }
}
