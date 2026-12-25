//! Finds QEMU, the separate program that runs the machines. On Mac and Windows Kennel downloads its
//! own build once; on Linux it uses the one that belongs to the system.

use crate::Res;
#[cfg(not(target_os = "linux"))]
use crate::download::fetch;
use crate::download::quiet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
#[cfg(not(target_os = "linux"))]
use std::sync::{Mutex, atomic::Ordering};

/// Where this system's engine comes from. The checksum pins the exact file.
#[cfg(target_os = "macos")]
const BUILD: (&str, &str) = ("kennel-engine-macos-arm64.tar.gz", include_str!("../../engine/macos.sha256"));
#[cfg(target_os = "windows")]
const BUILD: (&str, &str) = ("kennel-engine-windows-x64.tar.gz", include_str!("../../engine/windows.sha256"));
#[cfg(not(target_os = "linux"))]
const RELEASE: &str = "engine-2";

pub struct Engine {
    /// Folder with bin and share. `None` means the programs come from the system.
    dir: Option<PathBuf>,
}

pub struct Firmware {
    pub code: PathBuf,
    pub format: &'static str,
    /// What the memory of the firmware starts as; `None` gives an empty one of `size` bytes.
    pub vars: Option<PathBuf>,
    pub size: u64,
}

fn name(program: &str) -> String {
    format!("{program}{}", std::env::consts::EXE_SUFFIX)
}

impl Engine {
    pub fn program(&self, name_: &str) -> PathBuf {
        match &self.dir {
            Some(dir) if cfg!(windows) => dir.join(name(name_)),
            Some(dir) => dir.join("bin").join(name_),
            None => PathBuf::from(name_),
        }
    }

    pub fn share(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| if cfg!(windows) { d.join("share") } else { d.join("share/qemu") })
    }

    pub fn firmware(&self, arch: &str) -> Res<Firmware> {
        if let Some(share) = self.share() {
            let (code, size) = if arch == "arm64" { ("edk2-aarch64-code.fd", 64 << 20) } else { ("edk2-x86_64-code.fd", 540_672) };
            return Ok(Firmware { code: share.join(code), format: "raw", vars: None, size });
        }
        // Debian and Ubuntu, Arch, Fedora, openSUSE.
        [
            ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd", "raw"),
            ("/usr/share/edk2/x64/OVMF_CODE.4m.fd", "/usr/share/edk2/x64/OVMF_VARS.4m.fd", "raw"),
            ("/usr/share/edk2/ovmf/OVMF_CODE_4M.qcow2", "/usr/share/edk2/ovmf/OVMF_VARS_4M.qcow2", "qcow2"),
            ("/usr/share/edk2/ovmf/OVMF_CODE.fd", "/usr/share/edk2/ovmf/OVMF_VARS.fd", "raw"),
            ("/usr/share/qemu/ovmf-x86_64-4m-code.bin", "/usr/share/qemu/ovmf-x86_64-4m-vars.bin", "raw"),
            ("/usr/share/OVMF/OVMF_CODE.fd", "/usr/share/OVMF/OVMF_VARS.fd", "raw"),
        ]
        .into_iter()
        .find(|(code, vars, _)| Path::new(code).exists() && Path::new(vars).exists())
        .map(|(code, vars, format)| Firmware { code: code.into(), format, vars: Some(vars.into()), size: 0 })
        .ok_or_else(|| format!("The UEFI firmware is missing. {}", install_hint()))
    }
}

/// The command that installs QEMU on this Linux.
pub fn install_hint() -> String {
    let os = fs::read_to_string("/etc/os-release").unwrap_or_default().to_lowercase();
    let command = if os.contains("arch") {
        "sudo pacman -S qemu-desktop edk2-ovmf curl"
    } else if os.contains("fedora") || os.contains("rhel") {
        "sudo dnf install qemu-system-x86 qemu-img edk2-ovmf curl"
    } else if os.contains("suse") {
        "sudo zypper install qemu-x86 qemu-ui-gtk qemu-ui-opengl qemu-hw-display-virtio-vga-gl qemu-ovmf-x86_64 qemu-img curl"
    } else {
        "sudo apt install qemu-system-x86 qemu-system-gui qemu-system-modules-opengl qemu-utils ovmf curl"
    };
    format!("Run this in a terminal, then try again:\n{command}")
}

/// The engine if it is on this computer.
pub fn find(data: &Path) -> Option<Engine> {
    if let Some(dir) = std::env::var_os("KENNEL_ENGINE") {
        return Some(Engine { dir: Some(dir.into()) });
    }
    #[cfg(target_os = "linux")]
    {
        let _ = data;
        let engine = Engine { dir: None };
        let works = |p: &str| quiet(engine.program(p)).arg("--version").output().is_ok_and(|o| o.status.success());
        (works("qemu-system-x86_64") && works("qemu-img")).then_some(engine)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let dir = data.join(RELEASE).join("kennel-engine");
        dir.exists().then_some(Engine { dir: Some(dir) })
    }
}

pub fn ensure(data: &Path, cancel: &AtomicBool, progress: impl FnMut(Option<u64>)) -> Res<Engine> {
    if let Some(engine) = find(data) {
        return Ok(engine);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = cancel;
        drop(progress);
        Err(format!("Kennel needs QEMU. {}", install_hint()))
    }
    #[cfg(not(target_os = "linux"))]
    {
        // Two new machines can want it at the same time.
        static TURN: Mutex<()> = Mutex::new(());
        let _turn = loop {
            match TURN.try_lock() {
                Ok(turn) => break turn,
                Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
                Err(_) if cancel.load(Ordering::Relaxed) => return Err(crate::download::CANCELLED.into()),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(200)),
            }
        };
        if let Some(engine) = find(data) {
            return Ok(engine);
        }
        let (file, sum) = BUILD;
        let packed = data.join(file);
        fetch(&format!("https://github.com/Gitguy268/kennel/releases/download/{RELEASE}/{file}"), Some(sum.trim()), &packed, cancel, progress)?;
        // Unpacked beside its final place, so a half-unpacked engine is never used.
        let (temp, home) = (data.join("unpacking"), data.join(RELEASE));
        let text = |e: std::io::Error| format!("The engine could not be unpacked: {e}");
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(&temp).map_err(text)?;
        let done = quiet("tar").arg("-xzf").arg(&packed).arg("-C").arg(&temp).output().map_err(text)?;
        if !done.status.success() {
            return Err(format!("The engine could not be unpacked: {}", String::from_utf8_lossy(&done.stderr).trim()));
        }
        let _ = fs::remove_dir_all(&home);
        fs::rename(&temp, &home).map_err(text)?;
        let _ = fs::remove_file(&packed);
        find(data).ok_or("The engine is not complete. Try again.".into())
    }
}
