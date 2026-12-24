//! Talks to a running machine over QMP, QEMU's control socket. One short connection per question.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(windows)]
use uds_windows::UnixStream;

/// QEMU answers one caller at a time.
static TURN: Mutex<()> = Mutex::new(());

pub struct Qmp {
    write: UnixStream,
    read: BufReader<UnixStream>,
}

impl Qmp {
    pub fn connect(socket: &Path) -> Result<Qmp, String> {
        let text = |e: std::io::Error| e.to_string();
        let write = UnixStream::connect(socket).map_err(text)?;
        write.set_read_timeout(Some(Duration::from_secs(8))).map_err(text)?;
        let read = BufReader::new(write.try_clone().map_err(text)?);
        let mut qmp = Qmp { write, read };
        qmp.line()?;
        qmp.call("qmp_capabilities", json!({}))?;
        Ok(qmp)
    }

    fn line(&mut self) -> Result<Value, String> {
        let mut line = String::new();
        if self.read.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("The machine has stopped.".into());
        }
        serde_json::from_str(&line).map_err(|e| e.to_string())
    }

    pub fn call(&mut self, command: &str, arguments: Value) -> Result<Value, String> {
        let mut text = json!({ "execute": command, "arguments": arguments }).to_string();
        text.push('\n');
        self.write.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        loop {
            let mut answer = self.line()?;
            if let Some(error) = answer.get("error") {
                return Err(error["desc"].as_str().unwrap_or("The machine refused.").to_string());
            }
            // Events come in between; they are not answers.
            if answer.get("return").is_some() {
                return Ok(answer["return"].take());
            }
        }
    }
}

pub fn ask(socket: &Path, command: &str, arguments: Value) -> Result<Value, String> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    Qmp::connect(socket)?.call(command, arguments)
}

/// Whether a machine answers on this socket. A socket file without a machine behind it refuses at once.
pub fn alive(socket: &Path) -> bool {
    UnixStream::connect(socket).is_ok()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn skips_events_and_reports_errors() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("q");
        assert!(!alive(&socket));
        let server = UnixListener::bind(&socket).unwrap();
        let worker = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            s.write_all(b"{\"QMP\":{}}\n{\"return\":{}}\n{\"event\":\"RESET\"}\n{\"return\":{\"status\":\"running\"}}\n{\"error\":{\"desc\":\"no\"}}\n").unwrap();
            s
        });
        let mut q = Qmp::connect(&socket).unwrap();
        assert_eq!(q.call("query-status", json!({})).unwrap()["status"], "running");
        assert_eq!(q.call("nope", json!({})).unwrap_err(), "no");
        drop(worker.join().unwrap());
    }
}
