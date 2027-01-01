//! Logs of agents: growing .jsonl files, read forward.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::clock;

mod claude;
mod codex;
mod omp;
pub mod opencode;
mod session;

pub use claude::{asks as claude_asks, tasks as claude_tasks, tool as claude_tool};
pub use omp::begun;
pub use session::{BACKGROUND, Command, Kind, Session, is_from_user, plain};

/// Bytes at the end of a session that tell what it is doing now: a few results with pictures in them must not hide the
/// request before them.
pub const TAIL: u64 = 2_000_000;
/// Bytes; a longer record is not one of these programs'.
pub const LINE_LIMIT: u64 = 50_000_000;

/// What wants to hear the lines of a log.
pub trait Reader {
    /// The log is new or was written anew: forget everything. Returns where to begin.
    fn reset(&mut self, path: &Path, size: u64) -> io::Result<u64>;
    fn add(&mut self, line: &[u8]);
}

/// Hears of nothing but the commands that give names to containers, and that they end. So a whole log is read soon.
pub struct Namings<'a>(pub &'a mut Session);

impl Reader for Namings<'_> {
    fn reset(&mut self, _: &Path, _: u64) -> io::Result<u64> {
        *self.0 = Session::new(self.0.kind);
        Ok(0)
    }

    fn add(&mut self, line: &[u8]) {
        let has = |word: &str| memchr::memmem::find(line, word.as_bytes()).is_some();
        let matters = has("--name") && has("docker") || self.0.naming.keys().any(|call| has(call));
        if matters && let Some(mut d) = crate::json::parse(line).filter(|d| d.is_object()) {
            // Claude Code marks what a subagent does as an aside, but in its own log that is all there is.
            d["isSidechain"] = false.into();
            self.0.hear(&d);
            // Of most of what is told there it does not hear the end.
            let s = std::mem::replace(self.0, Session::new(self.0.kind));
            (self.0.naming, self.0.containers, self.0.when, self.0.itemized) = (s.naming, s.containers, s.when, s.itemized);
        }
    }
}

/// How far a log was read.
#[derive(Debug)]
pub struct Tail {
    pub path: PathBuf,
    inode: u64,
    offset: u64,
    /// When somebody asked for it last.
    pub used: f64,
}

impl Tail {
    pub fn new(path: PathBuf) -> Tail {
        Tail { path, inode: 0, offset: 0, used: clock::mono() }
    }

    /// Hand over the lines written since the last time.
    pub fn update(&mut self, to: &mut impl Reader) -> io::Result<()> {
        self.used = clock::mono();
        let about = fs::metadata(&self.path)?;
        if !about.is_file() {
            return Err(io::Error::other("not a file")); // a pipe would never end
        }
        if about.ino() != self.inode || about.len() < self.offset {
            self.offset = to.reset(&self.path, about.len())?;
            self.inode = about.ino();
        }
        if about.len() == self.offset {
            return Ok(());
        }
        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(self.offset))?;
        let mut file = BufReader::with_capacity(128 * 1024, file);
        let mut line = vec![];
        loop {
            line.clear();
            let read = file.by_ref().take(LINE_LIMIT).read_until(b'\n', &mut line)? as u64;
            if line.ends_with(b"\n") {
                self.offset += read;
                to.add(&line);
            } else if read == LINE_LIMIT {
                self.offset += read; // too long for anything known: go past it
            } else {
                return Ok(()); // still being written
            }
        }
    }
}

/// Where to begin reading a log's end: at a whole record, and with at least one, for the last may be longer than TAIL.
fn tail_start(file: &mut File, size: u64, tail: u64) -> io::Result<u64> {
    let mut back = tail;
    while size > back {
        file.seek(SeekFrom::Start(size - back))?;
        let mut from = BufReader::new(&mut *file).take(back);
        if let Some(length) = line_length(&mut from)?
            && line_length(&mut from)?.is_some()
        {
            return Ok(size - back + length);
        }
        back *= 4;
    }
    Ok(0)
}

/// Go past the line that begins here: how long it is, if it ends. It is not kept, however long it is.
fn line_length(from: &mut impl BufRead) -> io::Result<Option<u64>> {
    let mut length = 0;
    loop {
        let bytes = from.fill_buf()?;
        if let Some(at) = memchr::memchr(b'\n', bytes) {
            from.consume(at + 1);
            return Ok(Some(length + at as u64 + 1));
        }
        let n = bytes.len();
        if n == 0 {
            return Ok(None);
        }
        length += n as u64;
        from.consume(n);
    }
}

/// Logs of a session's subagents and theirs; `base` is the session's folder.
pub fn child_logs(base: &Path) -> Vec<PathBuf> {
    let mut logs = vec![];
    let names: HashSet<PathBuf> = fs::read_dir(base).into_iter().flatten().flatten().map(|e| e.path()).collect();
    let mut found: Vec<&PathBuf> =
        names.iter().filter(|p| p.extension().is_some_and(|e| e == "jsonl") && !p.ends_with("changes.jsonl")).collect();
    found.sort();
    for path in found {
        logs.push(path.clone());
        let folder = path.with_extension("");
        // Not through a link, which may lead back here.
        if names.contains(&folder) && folder.symlink_metadata().is_ok_and(|about| about.is_dir()) {
            logs.extend(child_logs(&folder));
        }
    }
    logs
}

/// Whether a subagent's turn is open: its log does not end with a final answer, an interruption or an exit.
pub fn is_open(path: &Path) -> io::Result<bool> {
    let size = fs::metadata(path)?;
    if !size.is_file() {
        return Err(io::Error::other("not a file"));
    }
    let mut file = File::open(path)?;
    // The last record may be long.
    for bytes in [1 << 16, 1 << 20, 1 << 24] {
        let mut end = vec![];
        file.seek(SeekFrom::Start(size.len().saturating_sub(bytes)))?;
        file.by_ref().take(bytes).read_to_end(&mut end)?;
        for line in end.rsplit(|b| *b == b'\n') {
            let Some(d) = crate::json::parse(line) else { continue };
            if d["customType"] == "session_exit" {
                return Ok(false);
            }
            let msg = &d["message"];
            if crate::json::is_some(msg) {
                let why = msg["stopReason"].as_str().or(msg["stop_reason"].as_str());
                let over = matches!(why, Some("stop" | "aborted" | "end_turn" | "stop_sequence"));
                return Ok(!over && !session::words_of(&msg["content"]).starts_with("[Request interrupted"));
            }
        }
        if size.len() <= bytes {
            break;
        }
    }
    Ok(true)
}

#[cfg(test)]
pub mod tests;
