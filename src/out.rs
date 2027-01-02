//! What the commands without a screen print. A reader that goes away, like `head`, must not end them in the middle of something.

use std::io::{self, ErrorKind, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::{config, tf};

/// Whether something of the answer could not be written although somebody may still read it, as on a full disk.
static FAILED: AtomicBool = AtomicBool::new(false);

/// A line of the answer.
pub fn say(text: impl AsRef<str>) {
    let mut out = io::stdout();
    if let Err(e) = writeln!(out, "{}", text.as_ref()).and_then(|()| out.flush())
        && e.kind() != ErrorKind::BrokenPipe
        && !FAILED.swap(true, Ordering::Relaxed)
    {
        note(format!("whodo: {}", tf!("Could not write the output: %s", config::reason(&e))));
    }
}

/// A line beside the answer: what whodo is at, or what is wrong.
pub fn note(text: impl AsRef<str>) {
    let _ = writeln!(io::stderr(), "{}", text.as_ref());
}

/// The exit code after all that: half an answer must not pass for a whole one.
pub fn ended(code: i32) -> i32 {
    if FAILED.load(Ordering::Relaxed) { 1 } else { code }
}
