//! Downloads with curl, which every system here already has: it resumes, retries and knows proxies.

use sha2::{Digest, Sha256, Sha512};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const CANCELLED: &str = "cancelled";
/// SourceForge sends a web page in place of the file to a name that looks like a browser.
const AGENT: &str = concat!("Kennel/", env!("CARGO_PKG_VERSION"));

/// A command that opens no console window on Windows.
pub fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    #[cfg(target_os = "linux")]
    outside_appimage(&mut c);
    c
}

/// An AppImage points library and theme folders at itself. Programs of the system must not see that.
#[cfg(target_os = "linux")]
fn outside_appimage(c: &mut Command) {
    let Ok(own) = std::env::var("APPDIR") else { return };
    for (key, value) in std::env::vars() {
        if value.contains(&own) {
            let rest: Vec<&str> = value.split(':').filter(|p| !p.contains(&own)).collect();
            if rest.is_empty() { c.env_remove(&key) } else { c.env(&key, rest.join(":")) };
        }
    }
}

/// The hash of a file as text; the length of `like` says which kind.
fn hash(path: &Path, like: &str, cancel: &AtomicBool) -> Result<String, String> {
    fn run<D: Digest>(mut file: File, cancel: &AtomicBool) -> Result<String, String> {
        let mut digest = D::new();
        let mut buf = vec![0; 1 << 20];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            match file.read(&mut buf).map_err(|e| e.to_string())? {
                0 => return Ok(digest.finalize().iter().map(|b| format!("{b:02x}")).collect()),
                n => digest.update(&buf[..n]),
            }
        }
    }
    let file = File::open(path).map_err(|e| e.to_string())?;
    if like.len() == 128 { run::<Sha512>(file, cancel) } else { run::<Sha256>(file, cancel) }
}

fn length(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn part(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    target.with_file_name(name)
}

/// How large a file on a server is, if the server says.
pub fn size(url: &str) -> Option<u64> {
    let out = quiet("curl").args(["--disable", "--silent", "--head", "--fail", "--location", "--proto-redir", "=https", "--max-time", "20", "--user-agent", AGENT, "--", url]).output().ok()?;
    let head = String::from_utf8_lossy(&out.stdout).to_lowercase();
    head.lines().filter_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok()).next_back()
}

/// Files that are being downloaded now. Two machines can want the same disc.
static BUSY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

struct Turn<'a>(&'a Path);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        BUSY.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| p != self.0);
    }
}

enum End {
    Done,
    /// The server can only send the whole file.
    FromStart,
    Failed { text: String, again: bool },
}

/// One run of curl, adding to the end of `half`. The bytes go through Kennel, so curl stops by
/// itself when Kennel is gone and never writes next to a later run.
fn once(url: &str, half: &Path, redirects: &str, cancel: &AtomicBool, progress: &mut impl FnMut(Option<u64>)) -> Result<End, String> {
    let have = length(half);
    let mut file = File::options().create(true).append(true).open(half).map_err(|e| format!("The download can't be saved: {e}"))?;
    let mut curl = quiet("curl");
    curl.args(["--disable", "--silent", "--show-error", "--fail", "--location", "--connect-timeout", "20", "--speed-limit", "1000", "--speed-time", "45"])
        .args(["--proto-redir", redirects, "--user-agent", AGENT]);
    if have > 0 {
        curl.args(["--continue-at", &have.to_string()]);
    }
    curl.args(["--", url]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = curl.spawn().map_err(|_| "Kennel needs the program curl. Install it and try again.")?;
    let mut bytes = child.stdout.take().unwrap();
    // Counted here, because some drives tell the size of an open file a minute late.
    let count = Arc::new(AtomicU64::new(have));
    let counter = count.clone();
    let copy = std::thread::spawn(move || {
        let mut buf = vec![0; 1 << 18];
        loop {
            let n = bytes.read(&mut buf)?;
            if n == 0 {
                return file.sync_all();
            }
            file.write_all(&buf[..n])?;
            counter.fetch_add(n as u64, Ordering::Relaxed);
        }
    });
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = copy.join();
            return Err(CANCELLED.into());
        }
        progress(Some(count.load(Ordering::Relaxed)));
        if copy.is_finished()
            && let Some(status) = child.try_wait().map_err(|e| e.to_string())?
        {
            break status;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if copy.join().is_ok_and(|r| r.is_err()) {
        return Err("The disk is full, or the folder can't be written to.".into());
    }
    let mut said = String::new();
    let _ = child.stderr.take().unwrap().read_to_string(&mut said);
    let said = said.trim().lines().last().unwrap_or_default();
    Ok(match status.code() {
        Some(0) => End::Done,
        // The earlier part was already the whole file.
        Some(22) if have > 0 && said.contains("416") => End::Done,
        Some(33) => End::FromStart,
        Some(5..=7) => End::Failed { text: "No connection. Kennel goes on where it stopped when you try again.".into(), again: true },
        // Refused by the server: asking again gives the same answer.
        Some(22) if said.contains("error: 4") => End::Failed { text: format!("The server does not give this file any more.\n{said}"), again: false },
        _ => End::Failed { text: format!("The download stopped. Try again to go on where it was.\n{said}"), again: true },
    })
}

/// Fetches `url` into `target`, going on where an earlier try stopped. The file only gets its real
/// name once it is complete and its checksum is right. `progress` hears the bytes so far, and
/// `None` while the checksum is being worked out.
pub fn fetch(url: &str, expected: Option<&str>, target: &Path, cancel: &AtomicBool, mut progress: impl FnMut(Option<u64>)) -> Result<(), String> {
    if !url.starts_with("https://") && !cfg!(test) {
        return Err("Kennel only downloads over a secure connection.".into());
    }
    let half = part(target);
    let _turn = loop {
        {
            let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
            if !busy.iter().any(|p| p == target) {
                busy.push(target.into());
                break Turn(target);
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        progress(Some(length(&half)));
        std::thread::sleep(Duration::from_millis(200));
    };
    if target.exists() {
        return Ok(());
    }
    fs::create_dir_all(target.parent().unwrap()).map_err(|e| format!("The downloads folder can't be made: {e}"))?;
    // A mirror may hand over to a plain connection only when a checksum guards the result.
    let redirects = if expected.is_some() { "=https,http" } else { "=https" };
    let mut tries = 0;
    loop {
        let before = length(&half);
        match once(url, &half, redirects, cancel, &mut progress)? {
            End::Done => break,
            End::FromStart => fs::remove_file(&half).map_err(|e| e.to_string())?,
            End::Failed { text, again } => {
                tries = if length(&half) > before { 0 } else { tries + 1 };
                if !again || tries > 5 {
                    return Err(text);
                }
                for _ in 0..(5 << tries) {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(CANCELLED.into());
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
    if let Some(expected) = expected {
        progress(None);
        if !hash(&half, expected, cancel)?.eq_ignore_ascii_case(expected) {
            let _ = fs::remove_file(&half);
            return Err("The file does not match its checksum, so Kennel threw it away. Try again.".into());
        }
    }
    fs::rename(&half, target).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    /// Serves `body` with ranges, and says which ranges were asked for.
    fn serve(body: &'static [u8], times: usize) -> (String, std::thread::JoinHandle<Vec<usize>>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a.iso", server.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            (0..times)
                .map(|_| {
                    let (mut s, _) = server.accept().unwrap();
                    let mut from = 0;
                    for line in BufReader::new(s.try_clone().unwrap()).lines() {
                        let line = line.unwrap().to_lowercase();
                        if let Some(r) = line.strip_prefix("range: bytes=") {
                            from = r.trim_end_matches('-').parse().unwrap();
                        }
                        if line.is_empty() {
                            break;
                        }
                    }
                    if from >= body.len() {
                        write!(s, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    } else {
                        let status = if from > 0 { "206 Partial Content" } else { "200 OK" };
                        write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{}\r\nConnection: close\r\n\r\n", body.len() - from, body.len() - 1, body.len()).unwrap();
                        s.write_all(&body[from..]).unwrap();
                    }
                    from
                })
                .collect()
        });
        (url, worker)
    }

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn goes_on_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a.iso");
        fs::write(part(&target), b"a").unwrap();
        let (url, worker) = serve(b"abc", 1);
        fetch(&url, Some(ABC), &target, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"abc");
        assert_eq!(worker.join().unwrap(), [1]);
    }

    #[test]
    fn a_finished_part_only_needs_its_check() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a.iso");
        fs::write(part(&target), b"abc").unwrap();
        let (url, _worker) = serve(b"abc", 1);
        fetch(&url, Some(ABC), &target, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(target.exists());
    }

    #[test]
    fn two_machines_share_one_download() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a.iso");
        // The server answers once; a second download would hang.
        let (url, worker) = serve(b"abc", 1);
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| fetch(&url, Some(ABC), &target, &AtomicBool::new(false), |_| {}).unwrap());
            }
        });
        assert_eq!(worker.join().unwrap(), [0]);
        assert_eq!(fs::read(&target).unwrap(), b"abc");
    }

    #[test]
    fn a_wrong_file_is_thrown_away() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a.iso");
        let (url, _worker) = serve(b"abd", 1);
        assert!(fetch(&url, Some(ABC), &target, &AtomicBool::new(false), |_| {}).unwrap_err().contains("checksum"));
        assert!(!target.exists() && !part(&target).exists());
    }

    #[test]
    fn cancelling_keeps_the_part() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a.iso");
        fs::write(part(&target), b"a").unwrap();
        let (url, _worker) = serve(b"abc", 1);
        assert_eq!(fetch(&url, Some(ABC), &target, &AtomicBool::new(true), |_| {}).unwrap_err(), CANCELLED);
        assert!(part(&target).exists());
    }
}
