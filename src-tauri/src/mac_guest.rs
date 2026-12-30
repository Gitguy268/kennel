//! macOS in a machine. A small helper program does the work with Apple's own framework, which only
//! exists on a Mac; see helper/main.swift.

use crate::Res;
use crate::download::{CANCELLED, fetch, quiet, size};
use crate::machine::Machine;
use crate::qmp;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn helper() -> Res<PathBuf> {
    let path = if cfg!(debug_assertions) { concat!(env!("CARGO_MANIFEST_DIR"), "/bin").into() } else { std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("../Resources") };
    let path = path.join("kennel-macos");
    if path.exists() { Ok(path) } else { Err("The part of Kennel that runs macOS is missing. Install Kennel again.".into()) }
}

/// Downloads the newest macOS this Mac can run, unless there is a restore image already, and installs it.
pub fn prepare(m: &mut Machine, folder: &Path, downloads: &Path, save: impl Fn(&Machine) -> Res<()>, cancel: &AtomicBool, step: impl Fn(&str, u64, u64)) -> Res<()> {
    let helper = helper()?;
    if m.disc.is_none() {
        step("Asking Apple for the newest macOS", 0, 0);
        let out = quiet(&helper).arg("latest").output().map_err(|e| e.to_string())?;
        let found: Value = serde_json::from_slice(&out.stdout).map_err(|_| format!("Apple did not answer. {}", String::from_utf8_lossy(&out.stderr).trim()))?;
        let url = found["url"].as_str().unwrap_or_default();
        let name = url.rsplit('/').next().filter(|n| n.ends_with(".ipsw")).ok_or("Apple gave no download link.")?;
        let target = downloads.join(name);
        let label = format!("Downloading macOS {} from Apple", found["version"].as_str().unwrap_or_default());
        let total = size(url).unwrap_or(26_000_000_000);
        fetch(url, None, &target, cancel, |done| step(&label, done.unwrap_or(0), total))?;
        m.disc = Some(target);
        save(m)?;
    }
    step("Installing macOS", 0, 0);
    let mut child = quiet(&helper)
        .arg("install")
        .arg(folder)
        .arg(m.disc.as_ref().unwrap())
        .args([m.cpus.to_string(), m.memory.to_string(), m.disk.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let (send, progress) = std::sync::mpsc::channel();
    std::thread::spawn(move || lines.map_while(Result::ok).for_each(|l| drop(send.send(l))));
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CANCELLED.into());
        }
        if let Ok(line) = progress.recv_timeout(Duration::from_millis(200))
            && let Ok(v) = serde_json::from_str::<Value>(&line)
        {
            step("Installing macOS", v["done"].as_u64().unwrap_or(0), v["total"].as_u64().unwrap_or(0));
        }
    }
    let mut said = String::new();
    let _ = child.stderr.take().unwrap().read_to_string(&mut said);
    if child.wait().is_ok_and(|s| s.success()) { Ok(()) } else { Err(format!("macOS could not be installed. {}", said.trim())) }
}

pub fn start(m: &Machine, folder: &Path, socket: &Path) -> Res<()> {
    let log = std::fs::File::create(folder.join("log.txt")).map_err(|e| e.to_string())?;
    let mut command = quiet(helper()?);
    command.arg("run").arg(folder).arg(socket).arg(&m.name).args([m.cpus.to_string(), m.memory.to_string(), (m.clipboard as u8).to_string()]);
    command.arg(if m.user.is_empty() { "User" } else { &m.user }).stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    qmp::remember(socket, child.id())?;
    let end = Instant::now() + Duration::from_secs(60);
    while Instant::now() < end {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            return Err(std::fs::read_to_string(folder.join("log.txt")).unwrap_or_default().trim().to_string());
        }
        if qmp::ask(socket, "query-status", serde_json::json!({})).is_ok() {
            std::thread::spawn(move || child.wait());
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("macOS did not start within a minute.".into())
}
