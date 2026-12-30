//! The little of HTTP that whodo needs to ask a program on this computer: Docker's engine at its socket, OpenCode's server at its
//! port.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use memchr::memmem::find;
use serde_json::Value;

use crate::json;

/// Bytes; no answer is longer.
const MOST: usize = 32 << 20;

/// A connection, on which one question follows the other.
pub struct Talk {
    stream: UnixStream,
    /// What each question begins with, behind its first line.
    about: String,
    /// What has come and was not looked at yet.
    pub left: Vec<u8>,
    /// What was asked for and has not been answered yet, and since when.
    pub owed: Option<(String, Instant)>,
}

impl Talk {
    /// `patience`: how long a question may take to be taken in.
    pub fn at_socket(path: &Path, patience: Duration) -> io::Result<Talk> {
        Talk::with(crate::direct::connected(path)?, "Host: localhost\r\n".into(), patience)
    }

    /// The same at a port of this computer. `key`: what opens it.
    pub fn at_port(port: u16, key: &str, patience: Duration) -> io::Result<Talk> {
        let stream = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), patience)?;
        stream.set_nodelay(true)?;
        let about = format!("Host: 127.0.0.1:{port}\r\nAuthorization: Basic {key}\r\n");
        Talk::with(OwnedFd::from(stream).into(), about, patience) // once it is open, one is read from like the other
    }

    fn with(stream: UnixStream, about: String, patience: Duration) -> io::Result<Talk> {
        stream.set_write_timeout(Some(patience))?;
        Ok(Talk { stream, about: about + "User-Agent: whodo\r\n", left: vec![], owed: None })
    }

    pub fn ask(&mut self, path: &str) -> io::Result<()> {
        self.owed = Some((path.into(), Instant::now()));
        self.stream.write_all(format!("GET {path} HTTP/1.1\r\n{}\r\n", self.about).as_bytes())
    }

    /// Whether an answer has been due for longer than this.
    pub fn waits(&self, time: Duration) -> bool {
        self.owed.as_ref().is_some_and(|(_, since)| since.elapsed() > time)
    }

    /// Ask, unless that was done before, and wait for the whole answer; None if the other side says no.
    pub fn answer(&mut self, path: &str, end: Instant) -> io::Result<Option<Value>> {
        if self.owed.is_none() {
            self.ask(path)?;
        }
        let (status, said) = self.heard(end)?;
        if is_yes(status) { json::parse(&said).map(Some).ok_or_else(odd) } else { Ok(None) }
    }

    /// Have something done; whether the other side says that it is.
    pub fn tell(&mut self, path: &str, what: &Value, end: Instant) -> io::Result<bool> {
        let (what, about) = (what.to_string(), &self.about);
        let head = format!("POST {path} HTTP/1.1\r\n{about}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n", what.len());
        self.stream.write_all((head + &what).as_bytes())?;
        Ok(is_yes(self.heard(end)?.0))
    }

    /// The next answer: its status, and what it says.
    pub fn heard(&mut self, end: Instant) -> io::Result<(u16, Vec<u8>)> {
        loop {
            if let Some((length, status, said)) = whole(&self.left)? {
                self.left.drain(..length);
                self.owed = None;
                return Ok((status, said));
            }
            if self.left.len() > MOST {
                return Err(odd());
            }
            self.read_on(end)?;
        }
    }

    /// Whether events come within this time.
    pub fn news(&mut self, wait: Duration) -> io::Result<bool> {
        self.left.clear();
        match self.read_on(Instant::now() + wait) {
            // An engine that is about to stop says that there will be no more, before it ends the connection.
            Ok(()) if self.left.ends_with(b"0\r\n\r\n") => Err(ErrorKind::UnexpectedEof.into()),
            Ok(()) => Ok(true),
            Err(e) if is_late(&e) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Wait for more, until then.
    pub fn read_on(&mut self, end: Instant) -> io::Result<()> {
        let mut buffer = [0; 16384];
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            // A Mac refuses this once the other end is closed; then nothing has to be waited for.
            let _ = self.stream.set_read_timeout(Some(left));
            match self.stream.read(&mut buffer) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    self.left.extend_from_slice(&buffer[..n]);
                    return Ok(());
                }
                // On Linux a wait with an end is over as soon as any program that whodo has started ends.
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

/// The first answer in these bytes, if it is there to its end: how long it is, its status, and what it says.
fn whole(all: &[u8]) -> io::Result<Option<(usize, u16, Vec<u8>)>> {
    let Some((head, mut at)) = head(all)? else { return Ok(None) };
    let mut said = vec![];
    let status = status_of(&head);
    if status == 204 {
        // Done, and there is nothing to say.
    } else if head.contains("\r\ntransfer-encoding: chunked") {
        loop {
            let Some(end) = find(&all[at..], b"\r\n") else { return Ok(None) };
            let size = std::str::from_utf8(&all[at..at + end]).ok().and_then(|size| usize::from_str_radix(size, 16).ok());
            let size = size.filter(|size| *size <= MOST && said.len() + size <= MOST).ok_or_else(odd)?;
            let from = at + end + 2;
            let Some(part) = all.get(from..from + size + 2) else { return Ok(None) }; // behind each part a line ends
            said.extend_from_slice(&part[..size]);
            at = from + size + 2;
            if size == 0 {
                break;
            }
        }
    } else {
        let length: Option<usize> = head.split("\r\n").find_map(|line| line.strip_prefix("content-length: ")?.parse().ok());
        let length = length.filter(|length| *length <= MOST).ok_or_else(odd)?;
        let Some(part) = all.get(at..at + length) else { return Ok(None) };
        said.extend_from_slice(part);
        at += length;
    }
    Ok(Some((at, status, said)))
}

/// The head of an answer in small letters, and where what it says begins.
pub fn head(all: &[u8]) -> io::Result<Option<(String, usize)>> {
    match find(all, b"\r\n\r\n") {
        Some(at) if all.starts_with(b"HTTP/1.1 ") => Ok(Some((String::from_utf8_lossy(&all[..at]).to_ascii_lowercase(), at + 4))),
        None if all.len() < 1 << 16 => Ok(None),
        _ => Err(odd()),
    }
}

/// From `http/1.1 200 ok`; 0 for anything else.
pub fn status_of(head: &str) -> u16 {
    head.split(' ').nth(1).and_then(|status| status.parse().ok()).unwrap_or(0)
}

pub fn is_yes(status: u16) -> bool {
    (200..300).contains(&status)
}

/// This is no answer that anybody here understands.
pub fn odd() -> io::Error {
    ErrorKind::InvalidData.into()
}

/// Nothing has come in time.
pub fn is_late(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::os::unix::net::UnixListener;

    use serde_json::json;

    use super::*;
    use crate::logs::tests::Folder;

    const PATIENCE: Duration = Duration::from_secs(5);

    #[test]
    fn an_answer_to_its_end() {
        let said = |answer: &str| whole(answer.as_bytes()).ok();
        let told = |length: usize, status: u16, said: &str| Some(Some((length, status, said.as_bytes().to_vec())));
        let plain = "HTTP/1.1 200 OK\r\nServer: x\r\nContent-Length: 3\r\n\r\n[1]";
        let parts = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n[1\r\n1\r\n]\r\n0\r\n\r\n";
        for answer in [plain, parts] {
            assert_eq!(said(&format!("{answer}HTTP/1.1 200")), told(answer.len(), 200, "[1]"));
            assert!((0..answer.len()).all(|end| said(&answer[..end]) == Some(None) || end < 9), "{answer}");
        }
        let no = "HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(said(no), told(no.len(), 404, "{}"));
        // Without a word, and without a length that would say so.
        let done = "HTTP/1.1 204 No Content\r\nVary: Origin\r\n\r\n";
        assert_eq!(said(&format!("{done}HTTP/1.1 200")), told(done.len(), 204, ""));
        for odd in [
            "SSH-2.0-OpenSSH_9.9\r\n\r\n",
            "HTTP/1.1 200 OK\r\n\r\n[1]",
            "HTTP/1.1 200 OK\r\nContent-Length: 99999999999\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n-1\r\n",
        ] {
            assert_eq!(said(odd), None, "{odd}");
        }
    }

    #[test]
    fn it_waits_on_when_a_signal_comes() {
        use std::os::unix::thread::JoinHandleExt;
        extern "C" fn nothing(_: libc::c_int) {}
        // SAFETY: nobody else here uses this signal, and the function does nothing.
        unsafe { libc::signal(libc::SIGUSR2, nothing as *const () as libc::sighandler_t) };
        let folder = Folder::new();
        let path = folder.0.join("d.sock");
        let engine = UnixListener::bind(&path).unwrap();
        let asking =
            std::thread::spawn(move || Talk::at_socket(&path, PATIENCE).unwrap().answer("/containers/json", Instant::now() + PATIENCE));
        let mut from = engine.accept().unwrap().0;
        let _ = from.read(&mut [0; 2000]);
        for part in ["HTTP/1.1 200 OK\r\n", "Content-Length: 3\r\n\r\n[1", "]"] {
            for _ in 0..3 {
                std::thread::sleep(Duration::from_millis(10));
                // SAFETY: the thread is there until it is joined.
                unsafe { libc::pthread_kill(asking.as_pthread_t() as _, libc::SIGUSR2) };
            }
            from.write_all(part.as_bytes()).unwrap();
        }
        assert_eq!(asking.join().unwrap().unwrap(), Some(json!([1])));
    }

    #[test]
    fn what_is_to_be_done_is_told_at_a_port() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let telling = std::thread::spawn(move || {
            let mut talk = Talk::at_port(port, "a2V5", PATIENCE).unwrap();
            let end = Instant::now() + PATIENCE;
            let done = talk.tell("/one", &json!({"text": "çığ"}), end).unwrap();
            (done, talk.tell("/two", &json!({}), end).unwrap(), talk.answer("/three", end).unwrap())
        });
        let mut from = server.accept().unwrap().0;
        let mut hear = |end: &str, answer: &str| {
            let (mut all, mut some) = (vec![], [0; 500]);
            while !all.ends_with(end.as_bytes()) {
                let n = from.read(&mut some).unwrap();
                assert!(n > 0);
                all.extend_from_slice(&some[..n]);
            }
            from.write_all(answer.as_bytes()).unwrap();
            String::from_utf8(all).unwrap()
        };
        let first = hear("\r\n\r\n{\"text\":\"çığ\"}", "HTTP/1.1 204 No Content\r\n\r\n");
        assert!(first.starts_with("POST /one HTTP/1.1\r\nHost: 127.0.0.1:"), "{first}");
        assert!(first.contains("\r\nAuthorization: Basic a2V5\r\n") && first.contains("\r\nContent-Length: 17\r\n"), "{first}"); // bytes
        hear("{}", "HTTP/1.1 404 Not Found\r\nContent-Length: 15\r\n\r\n{\"message\":\"x\"}");
        hear("\r\n\r\n", "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]");
        assert_eq!(telling.join().unwrap(), (true, false, Some(json!([]))));
    }
}
