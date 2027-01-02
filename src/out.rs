//! What the commands without a screen print. A reader that goes away, like `head`, must not end them in the middle of something.

use std::io::{self, Write};

/// A line of the answer; false once nobody reads it any more.
pub fn say(text: impl AsRef<str>) -> bool {
    writeln!(io::stdout(), "{}", text.as_ref()).is_ok()
}

/// A line beside the answer: what whodo is at, or what is wrong.
pub fn note(text: impl AsRef<str>) {
    let _ = writeln!(io::stderr(), "{}", text.as_ref());
}
