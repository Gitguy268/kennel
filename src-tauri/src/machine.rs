//! The machines: one folder each, with `machine.json` and the disk. Whether one runs is never
//! written down; its control socket tells.

use crate::download::{CANCELLED, fetch, quiet, size};
use crate::engine::{self, Engine};
use crate::qemu::{self, ARCH, HOST, Host};
use crate::{Res, catalogue, disc, mac_guest, qmp, windows};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const GB: u64 = 1 << 30;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Linux,
    Windows,
    Macos,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub id: String,
    pub name: String,
    /// Its place in the catalogue, for the picture; "own" for a file of the user.
    pub system: String,
    pub family: Family,
    pub arch: String,
    pub cpus: u32,
    /// In MB.
    pub memory: u32,
    /// In GB. The file on the real disk only grows as far as the system fills it.
    pub disk: u32,
    /// The installation disc that is in the drive.
    pub disc: Option<PathBuf>,
    /// Driver disc for Windows.
    pub drivers: Option<PathBuf>,
    pub gpu: bool,
    #[serde(default)]
    pub vulkan: bool,
    pub clipboard: bool,
    #[serde(default)]
    pub legacy: bool,
    /// The disk comes from another program, so its system may only know an ordinary SATA disk.
    #[serde(default)]
    pub sata: bool,
    /// Name of the account that Windows or macOS gets.
    #[serde(default)]
    pub user: String,
    /// What still has to happen before the first start. Gone once it has.
    pub todo: Option<Todo>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Todo {
    /// The disc to download.
    pub url: Option<String>,
    pub hash: Option<String>,
    #[serde(default)]
    pub size: u64,
    /// A disk of another program to copy.
    pub import: Option<PathBuf>,
    /// Only the first start is left. It can fail, and then nothing else has to happen again.
    #[serde(default)]
    pub ready: bool,
}

#[cfg(test)]
impl Machine {
    pub fn example() -> Machine {
        Machine {
            id: "0a1b2c3d".into(), name: "Test".into(), system: "own".into(), family: Family::Linux, arch: "arm64".into(), cpus: 2, memory: 2048, disk: 64,
            disc: None, drivers: None, gpu: true, vulkan: false, clipboard: true, legacy: false, sata: false, user: String::new(), todo: None,
        }
    }
}

/// What is going on with a machine that is being made ready.
#[derive(Clone, Default)]
pub struct Job {
    pub step: String,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
    pub cancel: Arc<AtomicBool>,
}

pub struct Kennel {
    /// Kennel's own folder: settings and the engine.
    pub data: PathBuf,
    /// Short folder for control sockets, whose names may only be about 100 letters long.
    run: PathBuf,
    jobs: Mutex<HashMap<String, Job>>,
    /// Machines that are starting or being changed right now.
    busy: Mutex<Vec<String>>,
    /// The screen of this Mac has two pixels where another has one.
    pub sharp: AtomicBool,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    pub folder: PathBuf,
}

#[derive(Clone)]
pub struct Shown {
    pub machine: Machine,
    /// "running", "setup", "starting" or "off".
    pub state: &'static str,
    pub job: Option<Job>,
    /// Bytes the disk takes on the real disk.
    pub used: u64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Writes a file so that a crash leaves either the old or the new one, never half of it.
pub fn write_whole(path: &Path, bytes: &[u8]) -> Res<()> {
    let temp = path.with_extension("new");
    let write = || {
        let mut f = fs::File::create(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&temp, path)
    };
    write().map_err(|e: std::io::Error| format!("{} could not be saved: {e}", path.display()))
}

fn free(path: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    let path = path.ancestors().find(|p| p.exists())?.canonicalize().ok()?;
    let disk = disks.iter().filter(|d| path.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().as_os_str().len());
    #[cfg(unix)]
    {
        use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
        let device = |p: &Path| fs::metadata(p).ok().map(|m| m.dev());
        // Hidden and some network drives are not in the list, and then the disk they hang on comes out.
        // On a Mac the files of the user are on a second part of the disk "/".
        let same = |mount: &Path| device(mount) == device(&path) || (mount == Path::new("/") && device(Path::new("/System/Volumes/Data")) == device(&path));
        if !disk.is_some_and(|d| same(d.mount_point())) {
            let name = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
            let mut answer = std::mem::MaybeUninit::<libc::statfs>::uninit();
            // Safety: the name ends in a zero, and the answer is only read after a success.
            let answer = unsafe { (libc::statfs(name.as_ptr(), answer.as_mut_ptr()) == 0).then(|| answer.assume_init()) }?;
            return Some(answer.f_bavail * answer.f_bsize as u64);
        }
    }
    disk.map(|d| d.available_space())
}

fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

/// Marks a machine as being worked on, so two clicks can never start one disk twice.
pub struct Hold<'a>(&'a Kennel, String);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        lock(&self.0.busy).retain(|b| *b != self.1);
    }
}

#[derive(Clone, Debug)]
pub struct Wish {
    pub name: String,
    pub system: String,
    pub family: Family,
    pub arch: String,
    pub cpus: u32,
    pub memory: u32,
    pub disk: u32,
    /// A link from the catalogue.
    pub url: Option<String>,
    /// A file of the user.
    pub file: Option<PathBuf>,
    pub user: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub name: String,
    pub cpus: u32,
    pub memory: u32,
    pub disk: u32,
    pub disc: Option<PathBuf>,
    pub gpu: bool,
    pub vulkan: bool,
    pub clipboard: bool,
}

fn sane(name: &str, cpus: u32, memory: u32, disk: u32) -> Res<String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
    if name.is_empty() {
        return Err("Give the machine a name.".into());
    }
    let (host_cpus, host_memory) = host_size();
    if !(1..=host_cpus).contains(&cpus) || !(128..=host_memory).contains(&memory) || !(1..=8192).contains(&disk) {
        return Err("This computer can't give a machine that much.".into());
    }
    Ok(name)
}

/// Processors, and memory in MB.
pub fn host_size() -> (u32, u32) {
    let memory = sysinfo::System::new().map_or(4 << 30, |mut s| {
        s.refresh_memory();
        s.total_memory()
    });
    (std::thread::available_parallelism().map_or(2, |n| n.get() as u32), (memory >> 20) as u32)
}

impl Kennel {
    pub fn new(data: PathBuf, home: &Path) -> Kennel {
        let run = home.join(".kennel");
        let _ = fs::create_dir_all(&data);
        let _ = fs::create_dir_all(&run);
        #[cfg(unix)]
        {
            // Whoever reaches a control socket controls the machine.
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&run, fs::Permissions::from_mode(0o700));
        }
        Kennel { data, run, jobs: Mutex::default(), busy: Mutex::default(), sharp: AtomicBool::new(false) }
    }

    pub fn settings(&self) -> Settings {
        let saved = fs::read(self.data.join("settings.json")).ok().and_then(|t| serde_json::from_slice(&t).ok());
        saved.unwrap_or_else(|| Settings { folder: self.run.with_file_name("Kennel") })
    }

    pub fn save_settings(&self, s: &Settings) -> Res<()> {
        write_whole(&self.data.join("settings.json"), &serde_json::to_vec_pretty(s).unwrap())
    }

    fn downloads(&self) -> PathBuf {
        self.settings().folder.join("Downloads")
    }

    /// The folder of a machine. The id comes from the window, so it may only be what Kennel makes.
    pub fn folder(&self, id: &str) -> Res<PathBuf> {
        if id.len() != 8 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("There is no such machine.".into());
        }
        Ok(self.settings().folder.join(id))
    }

    pub fn socket(&self, id: &str) -> PathBuf {
        self.run.join(id)
    }

    pub fn get(&self, id: &str) -> Res<Machine> {
        let text = fs::read(self.folder(id)?.join("machine.json")).map_err(|_| "This machine is not there. Is its drive connected?")?;
        serde_json::from_slice(&text).map_err(|e| format!("machine.json is damaged: {e}"))
    }

    fn save(&self, m: &Machine) -> Res<()> {
        write_whole(&self.folder(&m.id)?.join("machine.json"), &serde_json::to_vec_pretty(m).unwrap())
    }

    pub fn running(&self, id: &str) -> bool {
        qmp::alive(&self.socket(id))
    }

    fn hold(&self, id: &str) -> Res<Hold<'_>> {
        let mut busy = lock(&self.busy);
        if busy.iter().any(|b| b == id) {
            return Err("Kennel is still busy with this machine.".into());
        }
        busy.push(id.into());
        Ok(Hold(self, id.into()))
    }

    /// Like `hold`, for changes that need the machine to be off.
    fn hold_stopped(&self, id: &str) -> Res<Hold<'_>> {
        let hold = self.hold(id)?;
        if self.running(id) {
            return Err("Shut the machine down first.".into());
        }
        Ok(hold)
    }

    /// An error while something goes on that would lose its way in another machine folder.
    pub fn idle(&self) -> Res<()> {
        let working = lock(&self.jobs).values().any(|j| j.error.is_none()) || !lock(&self.busy).is_empty();
        if working || self.list().iter().any(|s| s.state == "running") {
            return Err("Shut your machines down and let new ones finish. After that you can choose another folder.".into());
        }
        Ok(())
    }

    pub fn list(&self) -> Vec<Shown> {
        let mut found: Vec<(std::time::SystemTime, Shown)> = fs::read_dir(self.settings().folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let id = e.file_name().into_string().ok()?;
                let machine = self.get(&id).ok()?;
                let job = lock(&self.jobs).get(&id).cloned();
                let starting = lock(&self.busy).contains(&id);
                let state = if self.running(&id) { "running" } else if machine.todo.is_some() { "setup" } else if starting { "starting" } else { "off" };
                #[cfg(unix)]
                let used = fs::metadata(e.path().join("disk.qcow2")).map(|m| std::os::unix::fs::MetadataExt::blocks(&m) * 512);
                #[cfg(not(unix))]
                let used = fs::metadata(e.path().join("disk.qcow2")).map(|m| m.len());
                let made = e.metadata().ok()?.created().or_else(|_| e.metadata()?.modified()).ok()?;
                Some((made, Shown { machine, state, job, used: used.unwrap_or(0) }))
            })
            .collect();
        found.sort_by_key(|(made, _)| *made);
        found.into_iter().map(|(_, s)| s).collect()
    }

    pub fn create(&self, w: Wish) -> Res<Machine> {
        let name = sane(&w.name, w.cpus, w.memory, w.disk)?;
        let mut m = Machine {
            id: String::new(), name, system: w.system.clone(), family: w.family, arch: w.arch, cpus: w.cpus, memory: w.memory, disk: w.disk,
            disc: None, drivers: None, gpu: true, vulkan: false, clipboard: true, legacy: false, sata: false, user: w.user, todo: None,
        };
        let mut todo = Todo::default();
        let mut need = 8 * GB;
        if let Some(url) = &w.url {
            if w.family == Family::Windows {
                // Microsoft makes these links on its own page; see `windows_page`.
                if !crate::back::is_windows_disc(url) {
                    return Err("This is not a download link from Microsoft.".into());
                }
                todo.size = size(url).unwrap_or(8 * GB);
                need = 24 * GB;
            } else {
                let (system, image) = catalogue::find(&self.data, &w.system, url)?;
                (m.arch, m.legacy) = (image.arch, system.legacy);
                (todo.hash, todo.size) = (image.hash, image.size);
            }
            todo.url = Some(url.clone());
        } else if let Some(file) = &w.file {
            let found = disc::inspect(file)?;
            if let Some(arch) = found.arch {
                m.arch = arch.into();
            }
            m.legacy = found.legacy;
            match found.what {
                "disk" => {
                    todo.import = Some(file.clone());
                    need += fs::metadata(file).map(|m| m.len()).unwrap_or(0);
                }
                "ipsw" if HOST != Host::Mac || ARCH != "arm64" => return Err("macOS only runs in a machine on a Mac with Apple silicon.".into()),
                "ipsw" => (m.family, m.disc) = (Family::Macos, Some(file.clone())),
                _ => m.disc = Some(file.clone()),
            }
        }
        if m.family == Family::Macos {
            if HOST != Host::Mac || ARCH != "arm64" {
                return Err("macOS only runs in a machine on a Mac with Apple silicon.".into());
            }
            need = if m.disc.is_some() { 35 * GB } else { 62 * GB };
        }
        if m.arch == "arm64" && ARCH != "arm64" {
            return Err("This is a system for Arm processors, and this computer has an Intel or AMD one.".into());
        }
        let folder = self.settings().folder;
        fs::create_dir_all(&folder).map_err(|e| format!("{} can't be used: {e}", folder.display()))?;
        need += todo.size;
        if let Some(free) = free(&folder)
            && free < need
        {
            return Err(format!("There is not enough room in {}. {} needs about {}, and {} is free. Make room, or choose another folder in Preferences.", folder.display(), m.name, gb(need), gb(free)));
        }
        m.todo = Some(todo);
        m.id = loop {
            let mut bytes = [0u8; 4];
            let seed = std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), Instant::now());
            bytes.copy_from_slice(&seed.to_le_bytes()[..4]);
            let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            if fs::create_dir(folder.join(&id)).is_ok() {
                break id;
            }
        };
        self.save(&m)?;
        Ok(m)
    }

    /// Does everything on the to-do list of a machine and starts it. Safe to repeat after a stop.
    pub fn prepare(&self, id: &str) {
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut jobs = lock(&self.jobs);
            if jobs.get(id).is_some_and(|j| j.error.is_none()) {
                return;
            }
            jobs.insert(id.into(), Job { step: "Getting ready".into(), done: 0, total: 0, error: None, cancel: cancel.clone() });
        }
        let result = self.prepare_steps(id, &cancel);
        let mut jobs = lock(&self.jobs);
        match result {
            Err(e) if e != CANCELLED => {
                if let Some(job) = jobs.get_mut(id) {
                    job.error = Some(e);
                }
            }
            _ => drop(jobs.remove(id)),
        }
    }

    fn step(&self, id: &str, step: &str, done: u64, total: u64) {
        if let Some(job) = lock(&self.jobs).get_mut(id) {
            (job.step, job.done, job.total) = (step.into(), done, total);
        }
    }

    fn prepare_steps(&self, id: &str, cancel: &AtomicBool) -> Res<()> {
        let m = self.get(id)?;
        if let Some(todo) = m.todo.clone()
            && !todo.ready
        {
            self.make_ready(m, todo, cancel)?;
        }
        self.step(id, "Starting", 0, 0);
        self.start(id)?;
        let mut m = self.get(id)?;
        m.todo = None;
        self.save(&m)
    }

    fn make_ready(&self, mut m: Machine, todo: Todo, cancel: &AtomicBool) -> Res<()> {
        let id = &m.id.clone();
        let ready = Some(Todo { ready: true, ..Todo::default() });
        let folder = self.folder(id)?;
        let download = |step: &str, url: &str, hash: Option<&str>, size: u64, target: &Path| {
            self.step(id, step, 0, size);
            fetch(url, hash, target, cancel, |done| match done {
                Some(done) => self.step(id, step, done, size),
                None => self.step(id, "Checking the download", 0, 0),
            })
        };
        if m.family == Family::Macos {
            mac_guest::prepare(&mut m, &folder, &self.downloads(), |m| self.save(m), cancel, |step, done, total| self.step(id, step, done, total))?;
            // The restore image is of no more use, and it is large.
            m.disc = None;
            m.todo = ready;
            return self.save(&m);
        }
        let engine = engine::ensure(&self.data, cancel, |done| self.step(id, "Getting the engine, only this once", done.unwrap_or(0), 0))?;
        if let (Some(url), None) = (&todo.url, &m.disc) {
            let file = url.split(['?', '#']).next().unwrap().rsplit('/').next().unwrap_or_default();
            let file: String = file.chars().filter(|c| c.is_ascii_alphanumeric() || "._-+".contains(*c)).collect();
            // Names such as "latest.iso" come back for other versions, so the checksum is part of the name.
            let target = self.downloads().join(format!("{}{file}", todo.hash.as_ref().map(|h| h[..8].to_string() + "-").unwrap_or_default()));
            download("Downloading", url, todo.hash.as_deref(), todo.size, &target).map_err(|e| {
                if m.family == Family::Windows && e.contains("does not give") { "The link from Microsoft only works for a day, and this one is too old. Delete this machine and get Windows again.".into() } else { e }
            })?;
            let found = disc::inspect(&target).inspect_err(|_| drop(fs::remove_file(&target)))?;
            m.legacy |= found.legacy && m.arch == "x64";
            m.disc = Some(target);
            self.save(&m)?;
        }
        let disk = folder.join("disk.qcow2");
        if !disk.exists() {
            let temp = folder.join("disk.part");
            let _ = fs::remove_file(&temp);
            let mut tool = quiet(engine.program("qemu-img"));
            if let Some(import) = &todo.import {
                // It could be made to point at any other file of the user.
                if image_info(&engine, import)?.get("backing-filename").is_some() {
                    return Err("This disk is only a part and needs another file. Join them in the program it comes from, then try again.".into());
                }
                self.step(id, "Copying the disk", 0, 0);
                tool.args(["convert", "-O", "qcow2"]).arg(import).arg(&temp);
            } else {
                tool.args(["create", "-q", "-f", "qcow2"]).arg(&temp).arg(format!("{}G", m.disk));
            }
            run(tool, cancel)?;
            fs::rename(&temp, &disk).map_err(|e| e.to_string())?;
        }
        if todo.import.is_some() {
            m.disk = image_info(&engine, &disk)?["virtual-size"].as_u64().unwrap_or(0).div_ceil(GB) as u32;
            let needs = disc::needs(|sector, len| read_disk(&engine, &disk, &folder.join("look"), sector, len))?;
            if let Some(arch) = needs.arch {
                if arch == "arm64" && ARCH != "arm64" {
                    return Err("This disk holds a system for Arm processors, and this computer has an Intel or AMD one.".into());
                }
                m.arch = arch.into();
            }
            (m.legacy, m.sata) = (needs.legacy, true);
            if needs.windows {
                m.family = Family::Windows;
            }
        }
        if m.family == Family::Windows {
            let (url, hash) = windows::DRIVERS;
            let target = self.downloads().join(url.rsplit('/').next().unwrap());
            download("Downloading drivers for Windows", url, Some(hash), 877373440, &target)?;
            m.drivers = Some(target);
            let language = m.disc.as_deref().and_then(|d| disc::inspect(d).ok()).and_then(|d| d.language).unwrap_or_default();
            // The answers erase the disk, so they never go to a Windows that is already there.
            if todo.import.is_none() {
                windows::write_disk(&folder.join("answers.img"), &m.arch, &language, &m.user, self.sharp.load(Ordering::Relaxed))?;
            }
        }
        m.todo = ready;
        self.save(&m)
    }

    pub fn cancel(&self, id: &str) {
        if let Some(job) = lock(&self.jobs).get(id) {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn start(&self, id: &str) -> Res<()> {
        let _hold = self.hold_stopped(id)?;
        let mut m = self.get(id)?;
        let folder = self.folder(id)?;
        let socket = self.socket(id);
        if m.family == Family::Macos {
            return mac_guest::start(&m, &folder, &socket);
        }
        // Someone cleaned up a disc. An installed system starts fine without it.
        let there = |d: &PathBuf| d.exists();
        (m.disc, m.drivers) = (m.disc.filter(there), m.drivers.filter(there));
        let engine = engine::find(&self.data).ok_or_else(|| format!("The engine is missing. {}", if HOST == Host::Linux { engine::install_hint() } else { "Make a new machine to get it back.".into() }))?;
        let firmware = if m.legacy { None } else { Some(engine.firmware(&m.arch)?) };
        let vars = folder.join("firmware.qcow2");
        if let Some(f) = &firmware
            && !vars.exists()
        {
            let mut tool = quiet(engine.program("qemu-img"));
            match &f.vars {
                Some(from) => tool.args(["convert", "-O", "qcow2"]).arg(from).arg(&vars),
                None => tool.args(["create", "-q", "-f", "qcow2"]).arg(&vars).arg(f.size.to_string()),
            };
            run(tool, &AtomicBool::new(false))?;
        }
        // Windows asks for a key press before it starts from its disc. That is only wanted the first time.
        let empty = fs::metadata(folder.join("disk.qcow2")).is_ok_and(|d| d.len() < 50 << 20);
        let share = engine.share();
        let paths = qemu::Paths { folder: &folder, socket: &socket, share: share.as_deref() };
        let (mut gl, mut no_opengl) = (true, false);
        let mut sound = true;
        loop {
            let _ = fs::remove_file(&socket);
            #[allow(unused_mut)]
            let mut arguments = qemu::arguments(&m, HOST, ARCH, firmware.as_ref(), &paths, gl, sound);
            // The computers that run the tests have no hardware virtualization.
            #[cfg(test)]
            if let (Ok(accel), Some(at)) = (std::env::var("KENNEL_ACCEL"), arguments.iter().position(|a| a == "-accel")) {
                arguments[at + 1] = accel;
            }
            match launch(&engine, &m, &folder, &socket, &arguments) {
                Ok(()) => break,
                // No speakers or no sound server: a silent machine is better than none.
                Err(e) if sound && speakers(&e) => sound = false,
                // A graphics driver that can't do OpenGL is the usual reason; a plain picture always works.
                Err(e) if gl && arguments.iter().any(|a| a.contains("gl=")) && graphics(&e) => {
                    // Without a word from the engine it can be bad luck, so the next start tries again.
                    (gl, no_opengl) = (false, !e.starts_with(SILENT));
                }
                Err(e) => return Err(explain(&e)),
            }
        }
        if no_opengl {
            // Shows in the settings of the machine, where the user can turn it on again.
            m.gpu = false;
        }
        self.save(&m)?;
        if m.family == Family::Windows && empty && m.disc.is_some() {
            let socket = socket.clone();
            std::thread::spawn(move || {
                // It reads the whole start of the disc once it goes. A key press after that would land in the setup.
                let begun = |s: &Value| {
                    let drives = s.as_array().into_iter().flatten();
                    drives.filter(|d| d["device"] == "disc").any(|d| d["stats"]["rd_bytes"].as_u64() > Some(30 << 20))
                };
                for _ in 0..240 {
                    std::thread::sleep(Duration::from_millis(500));
                    match qmp::ask(&socket, "query-blockstats", json!({})) {
                        Ok(s) if begun(&s) => break,
                        Err(_) if !qmp::alive(&socket) => break,
                        _ => {}
                    }
                    let _ = qmp::ask(&socket, "send-key", json!({ "keys": [{ "type": "qcode", "data": "ret" }] }));
                }
            });
        }
        Ok(())
    }

    pub fn power(&self, id: &str, what: &str) -> Res<()> {
        self.folder(id)?;
        let command = match what {
            "shutdown" => "system_powerdown",
            "restart" => "system_reset",
            "off" => "quit",
            _ => return Err("Unknown command.".into()),
        };
        qmp::ask(&self.socket(id), command, json!({})).map(drop)
    }

    /// A picture of the screen: the current one while the machine runs, else the last one.
    pub fn preview(&self, id: &str) -> Res<Vec<u8>> {
        let picture = self.folder(id)?.join("screen.png");
        if self.running(id) {
            let fresh = self.run.join(format!("{id}.png"));
            // Fails for a moment while a system switches its screen; the last picture stays.
            if qmp::ask(&self.socket(id), "screendump", json!({ "filename": fresh, "format": "png" })).is_ok() {
                let bytes = fs::read(&fresh).map_err(|e| e.to_string())?;
                let _ = fs::write(&picture, &bytes);
                return Ok(bytes);
            }
        }
        fs::read(&picture).map_err(|_| "No picture yet.".into())
    }

    pub fn change(&self, id: &str, c: Change) -> Res<()> {
        let _hold = self.hold_stopped(id)?;
        let mut m = self.get(id)?;
        let name = sane(&c.name, c.cpus, c.memory, c.disk)?;
        if c.disk < m.disk {
            return Err("A disk can only become larger.".into());
        }
        if let Some(new) = &c.disc
            && c.disc != m.disc
            && disc::inspect(new)?.what != "disc"
        {
            return Err("Only an .iso or .img file fits in the disc drive.".into());
        }
        if c.disk > m.disk {
            let folder = self.folder(id)?;
            let engine = engine::find(&self.data).ok_or("The engine is missing.")?;
            if m.family == Family::Macos {
                return Err("The disk of a macOS machine keeps its size.".into());
            }
            let mut tool = quiet(engine.program("qemu-img"));
            tool.args(["resize", "-q", "-f", "qcow2"]).arg(folder.join("disk.qcow2")).arg(format!("{}G", c.disk));
            run(tool, &AtomicBool::new(false))?;
        }
        (m.name, m.cpus, m.memory, m.disk, m.disc) = (name, c.cpus, c.memory, c.disk, c.disc);
        (m.gpu, m.vulkan, m.clipboard) = (c.gpu, c.vulkan, c.clipboard);
        self.save(&m)
    }

    pub fn delete(&self, id: &str) -> Res<()> {
        self.cancel(id);
        let end = Instant::now() + Duration::from_secs(10);
        while lock(&self.jobs).get(id).is_some_and(|j| j.error.is_none()) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
        }
        let _hold = self.hold_stopped(id)?;
        let folder = self.folder(id)?;
        to_bin(vec![folder.clone()]).map_err(|e| format!("The machine could not go to the bin: {e}. You can delete this folder yourself: {}", folder.display()))?;
        let _ = fs::remove_file(self.socket(id));
        let _ = fs::remove_file(self.socket(id).with_extension("pid"));
        let _ = fs::remove_file(self.run.join(format!("{id}.png")));
        lock(&self.jobs).remove(id);
        Ok(())
    }

    /// Discs in the downloads folder that no machine uses, and their size.
    pub fn leftovers(&self) -> (Vec<PathBuf>, u64) {
        let machines: Vec<Machine> = self.list().into_iter().map(|s| s.machine).collect();
        if machines.iter().any(|m| m.todo.is_some()) {
            return (Vec::new(), 0);
        }
        let used: Vec<PathBuf> = machines.into_iter().flat_map(|m| [m.disc, m.drivers]).flatten().collect();
        let files: Vec<PathBuf> = fs::read_dir(self.downloads()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && !used.contains(p)).collect();
        let size = files.iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum();
        (files, size)
    }

    pub fn clear_downloads(&self) -> Res<()> {
        let (files, _) = self.leftovers();
        if files.is_empty() { Ok(()) } else { to_bin(files) }
    }

    /// The snapshots of a machine, or a change to them: take, restore or delete one.
    pub fn snapshot(&self, id: &str, action: &str, name: &str) -> Res<serde_json::Value> {
        let mut m = self.get(id)?;
        if m.family == Family::Macos {
            return Err("Snapshots are not there yet for macOS machines.".into());
        }
        let folder = self.folder(id)?;
        let disk = folder.join("disk.qcow2");
        let engine = engine::find(&self.data).ok_or("The engine is missing.")?;
        if action != "list" {
            let _hold = self.hold_stopped(id)?;
            let flag = match action {
                "take" => "-c",
                "restore" => "-a",
                "delete" => "-d",
                _ => return Err("Unknown command.".into()),
            };
            let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
            if name.is_empty() {
                return Err("Give the snapshot a name.".into());
            }
            // QEMU takes a name such as "1" for a number, and the numbers of the two files can differ.
            let number = |file: &Path| -> Res<Option<String>> {
                let known = image_info(&engine, file)?["snapshots"].take();
                Ok(known.as_array().into_iter().flatten().find(|s| s["name"] == name.as_str()).and_then(|s| s["id"].as_str().map(String::from)))
            };
            let exists = number(&disk)?.is_some();
            if exists == (action == "take") {
                return Err(if exists { "There is already a snapshot with this name." } else { "This snapshot is gone." }.into());
            }
            for file in [&folder.join("firmware.qcow2"), &disk] {
                if file.exists() {
                    // Only going back takes the number; deleting looks for the name.
                    let which = if action == "restore" { number(file)? } else { Some(name.clone()) };
                    let Some(which) = which else { continue };
                    let mut tool = quiet(engine.program("qemu-img"));
                    tool.args(["snapshot", "-q", flag, &which]).arg(file);
                    let done = run(tool, &AtomicBool::new(false));
                    // The firmware file can be younger than a snapshot of the disk; only the disk counts.
                    if file == &disk {
                        done?;
                    }
                }
            }
        }
        let mut info = image_info(&engine, &disk)?;
        if action == "restore" {
            // The disk may have been smaller then.
            m.disk = info["virtual-size"].as_u64().unwrap_or(0).div_ceil(GB) as u32;
            self.save(&m)?;
        }
        Ok(info["snapshots"].take())
    }
}

fn run(mut tool: std::process::Command, cancel: &AtomicBool) -> Res<()> {
    let mut child = tool.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("qemu-img could not be started: {e}"))?;
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CANCELLED.into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

fn image_info(engine: &Engine, disk: &Path) -> Res<serde_json::Value> {
    let out = quiet(engine.program("qemu-img")).args(["info", "--force-share", "--output=json"]).arg(disk).output().map_err(|e| e.to_string())?;
    serde_json::from_slice(&out.stdout).map_err(|_| String::from_utf8_lossy(&out.stderr).trim().to_string())
}

/// Some bytes of a disk, by way of a small file next to it.
fn read_disk(engine: &Engine, disk: &Path, temp: &Path, sector: u64, len: usize) -> Res<Vec<u8>> {
    let mut tool = quiet(engine.program("qemu-img"));
    tool.args(["dd", "-f", "qcow2", "-O", "raw", "bs=512", &format!("skip={sector}"), &format!("count={}", sector + len as u64 / 512)]);
    let (mut from, mut to) = (std::ffi::OsString::from("if="), std::ffi::OsString::from("of="));
    from.push(disk);
    to.push(temp);
    run({ tool.arg(from).arg(to); tool }, &AtomicBool::new(false))?;
    let bytes = fs::read(temp).map_err(|e| e.to_string());
    let _ = fs::remove_file(temp);
    bytes
}

fn to_bin(files: Vec<PathBuf>) -> Res<()> {
    #[allow(unused_mut)]
    let mut bin = trash::TrashContext::default();
    // The other way asks Finder, and macOS asks the user whether Kennel may do that.
    #[cfg(target_os = "macos")]
    trash::macos::TrashContextExtMacos::set_delete_method(&mut bin, trash::macos::DeleteMethod::NsFileManager);
    bin.delete_all(files).map_err(|e| e.to_string())
}

const SILENT: &str = "The engine stopped right away";

/// Starts QEMU as a program of its own that stays when Kennel closes, and waits until it answers.
fn launch(engine: &Engine, m: &Machine, folder: &Path, socket: &Path, arguments: &[String]) -> Res<()> {
    let log = folder.join("log.txt");
    let file = fs::File::create(&log).map_err(|e| e.to_string())?;
    let mut command = quiet(engine.program(qemu::program(&m.arch)));
    command.args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(file);
    // Mac and Windows draw through ANGLE, which needs whole numbers marked as such. Without it Flutter apps show no text.
    #[cfg(not(target_os = "linux"))]
    command.env("VIRGL_USE_INTEGER", "1");
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|e| format!("The engine could not be started: {e}"))?;
    qmp::remember(socket, child.id())?;
    let end = Instant::now() + Duration::from_secs(30);
    let mut answers = 0;
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            let said = fs::read_to_string(&log).unwrap_or_default();
            return Err(if said.trim().is_empty() { format!("{SILENT} ({status}).") } else { said.trim().to_string() });
        }
        answers = if qmp::ask(socket, "query-status", json!({})).is_ok() { answers + 1 } else { 0 };
        // The first answer can come just before the window opens, and a bad graphics driver ends it there.
        if answers == 4 {
            // Collects the exit code later, so no dead process stays in the list.
            std::thread::spawn(move || child.wait());
            return Ok(());
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The engine did not answer within 30 seconds.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn speakers(error: &str) -> bool {
    let e = error.to_lowercase();
    ["audio", "sound", "pulse"].iter().any(|w| e.contains(w))
}

fn graphics(error: &str) -> bool {
    let e = error.to_lowercase();
    ["opengl", "egl", "gl ", "gl=", "virgl", "glx"].iter().any(|w| e.contains(w)) || error.starts_with(SILENT)
}

/// Says in plain words what to do about the errors people really meet.
fn explain(error: &str) -> String {
    let e = error.to_lowercase();
    if e.contains("kvm") && e.contains("permission") {
        return "Your account may not use hardware acceleration yet. Run this in a terminal, then log out and in again:\nsudo usermod -aG kvm $USER".into();
    }
    if e.contains("kvm") {
        return "This computer has hardware virtualization turned off. Turn on \"Intel VT-x\" or \"AMD SVM\" in the BIOS settings.".into();
    }
    if e.contains("whpx") || e.contains("winhv") {
        return "WHPX_OFF".into();
    }
    if e.contains("lock") && e.contains("disk.qcow2") {
        return "Another program is using this machine's disk.".into();
    }
    if e.contains("cannot allocate memory") || e.contains("cannot set up guest memory") {
        return "There is not enough free memory. Close other programs, or give the machine less memory in its settings.".into();
    }
    error.lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kennel() -> (tempfile::TempDir, Kennel) {
        let home = tempfile::tempdir().unwrap();
        let k = Kennel::new(home.path().join("data"), home.path());
        (home, k)
    }

    fn put(k: &Kennel, change: impl Fn(&mut Machine)) -> Machine {
        let mut m = Machine::example();
        change(&mut m);
        fs::create_dir_all(k.folder(&m.id).unwrap()).unwrap();
        k.save(&m).unwrap();
        m
    }

    #[test]
    fn a_machine_can_be_worked_on_once_at_a_time() {
        let (_home, k) = kennel();
        let m = put(&k, |_| {});
        let hold = k.hold(&m.id).unwrap();
        assert!(k.start(&m.id).unwrap_err().contains("busy"));
        drop(hold);
        assert!(k.hold(&m.id).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_running_machine_is_seen_and_left_alone() {
        let (_home, k) = kennel();
        let m = put(&k, |_| {});
        qmp::remember(&k.socket(&m.id), std::process::id()).unwrap();
        assert!(k.idle().is_err());
        assert_eq!(k.list()[0].state, "running");
        assert!(k.delete(&m.id).unwrap_err().contains("Shut the machine down"));
        assert!(k.start(&m.id).unwrap_err().contains("Shut the machine down"));
        assert!(k.get(&m.id).is_ok());
    }

    #[test]
    fn ids_cannot_leave_the_folder() {
        let (_home, k) = kennel();
        for id in ["", "../../..", "0a1b2c3/", "0a1b2c3d4"] {
            assert!(k.folder(id).is_err());
        }
    }

    #[test]
    fn a_disk_never_shrinks() {
        let (_home, k) = kennel();
        let m = put(&k, |_| {});
        let c = Change { name: "x".into(), cpus: 1, memory: 512, disk: 10, disc: None, gpu: true, vulkan: false, clipboard: false };
        assert!(k.change(&m.id, c).unwrap_err().contains("larger"));
        assert_eq!(k.get(&m.id).unwrap().disk, 64);
    }

    #[test]
    fn only_discs_nobody_uses_are_leftovers() {
        let (_home, k) = kennel();
        let folder = k.downloads();
        fs::create_dir_all(&folder).unwrap();
        for f in ["used.iso", "old.iso"] {
            fs::write(folder.join(f), "x").unwrap();
        }
        let m = put(&k, |m| m.disc = Some(folder.join("used.iso")));
        assert_eq!(k.leftovers().0, [folder.join("old.iso")]);
        // Nothing goes while a download may still be running.
        k.save(&Machine { todo: Some(Todo::default()), ..m }).unwrap();
        assert!(k.leftovers().0.is_empty());
    }

    #[test]
    fn errors_say_what_to_do() {
        assert!(explain("Could not access KVM kernel module: Permission denied").contains("usermod"));
        assert!(explain("whpx: No accelerator found").contains("WHPX_OFF"));
        assert!(speakers("Could not initialize DirectSound: No sound driver is available for use") && !speakers("Failed to get \"write\" lock"));
        assert!(graphics("egl: eglInitialize failed") && !graphics("Failed to get \"write\" lock"));
    }
}
