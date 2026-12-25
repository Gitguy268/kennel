//! Talks to a running machine over QMP, QEMU's control socket. One short connection per question.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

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
        // Only one caller can wait in line. A Mac refuses the next one, Windows says that a queue is full (10055).
        let full = |e: &std::io::Error| e.kind() == ErrorKind::ConnectionRefused || (cfg!(windows) && e.raw_os_error() == Some(10055));
        let end = Instant::now() + Duration::from_secs(8);
        let write = loop {
            match UnixStream::connect(socket) {
                Err(e) if full(&e) && Instant::now() < end => std::thread::sleep(Duration::from_millis(30)),
                other => break other.map_err(text)?,
            }
        };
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

fn started(pid: u32) -> Option<u64> {
    let pid = Pid::from_u32(pid);
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, ProcessRefreshKind::nothing());
    system.process(pid).map(|p| p.start_time())
}

/// Writes down which program runs the machine of this socket.
pub fn remember(socket: &Path, pid: u32) -> Result<(), String> {
    std::fs::write(socket.with_extension("pid"), format!("{pid} {}", started(pid).unwrap_or(0))).map_err(|e| e.to_string())
}

/// Whether the machine of this socket is on. Asking the machine itself won't do: one that is busy for
/// a moment would look as if it is off. The start time tells it from a later program with its number.
pub fn alive(socket: &Path) -> bool {
    let text = std::fs::read_to_string(socket.with_extension("pid")).unwrap_or_default();
    let Some((pid, start)) = text.split_once(' ') else { return false };
    let (Ok(pid), Ok(start)) = (pid.parse(), start.parse::<u64>()) else { return false };
    started(pid).is_some_and(|s| s.abs_diff(start) <= 2)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn a_machine_is_on_while_its_program_runs() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("q");
        assert!(!alive(&socket));
        let mut program = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        remember(&socket, program.id()).unwrap();
        assert!(alive(&socket));
        // Another program got the same number after a restart of the computer.
        std::fs::write(socket.with_extension("pid"), format!("{} 1000", program.id())).unwrap();
        assert!(!alive(&socket));
        remember(&socket, program.id()).unwrap();
        program.kill().unwrap();
        program.wait().unwrap();
        assert!(!alive(&socket));
    }

    #[test]
    fn skips_events_and_reports_errors() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("q");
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
