//! Turns a machine into the command line for QEMU. Everything here is plain text in, text out.

use crate::engine::Firmware;
use crate::machine::{Family, Machine};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Host {
    Mac,
    Windows,
    Linux,
}

pub const HOST: Host = if cfg!(target_os = "macos") { Host::Mac } else if cfg!(windows) { Host::Windows } else { Host::Linux };
pub const ARCH: &str = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };

pub struct Paths<'a> {
    pub folder: &'a Path,
    pub socket: &'a Path,
    pub share: Option<&'a Path>,
}

pub fn program(arch: &str) -> &'static str {
    if arch == "arm64" { "qemu-system-aarch64" } else { "qemu-system-x86_64" }
}

/// QEMU reads a comma as the end of a value, and two commas as one.
fn file(path: &Path) -> String {
    path.to_string_lossy().replace(',', ",,")
}

/// The full command line. `gl` and `sound` are false when those turned out not to work here.
pub fn arguments(m: &Machine, host: Host, native: &str, firmware: Option<&Firmware>, paths: &Paths, gl: bool, sound: bool) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut add = |flag: &str, value: String| {
        a.push(flag.into());
        a.push(value);
    };
    let fast = m.arch == native;
    let arm = m.arch == "arm64";
    let windows = m.family == Family::Windows;
    let gl = gl && m.gpu && !windows && !m.legacy;

    if let Some(share) = paths.share {
        add("-L", share.to_string_lossy().into());
    }
    add("-name", format!("guest={}", m.name.replace(',', ",,")));
    add("-uuid", format!("{}-0000-4000-8000-{:012}", m.id, 0));
    // A start-up file or default devices of the system must not change the machine.
    // Installers would talk to the serial port that the table (SPCR) of an Arm machine names, and the window stays black.
    add("-machine", if windows && arm { "virt" } else if arm { "virt,spcr=off" } else { "q35,vmport=off" }.into());
    let accel = match host {
        _ if !fast => "tcg,thread=multi,tb-size=512",
        Host::Mac => "hvf",
        Host::Windows => "whpx",
        Host::Linux => "kvm",
    };
    // Windows waits several times longer for its drives with the interrupt controller of macOS.
    add("-accel", if windows && accel == "hvf" { "hvf,kernel-irqchip=off".into() } else { accel.into() });
    add("-cpu", match (fast, host) {
        (true, Host::Windows) => "max".into(),
        (true, _) => "host".into(),
        // The strongest pointer check costs a lot of time when it is imitated.
        (false, _) if arm => "max,pauth-impdef=on".into(),
        (false, _) => "max".to_string(),
    });
    add("-smp", format!("{0},sockets=1,cores={0},threads=1", m.cpus));
    add("-m", format!("{}M", m.memory));
    add("-rtc", if windows { "base=localtime".into() } else { "base=utc".to_string() });
    if let Some(f) = firmware {
        add("-drive", format!("if=pflash,unit=0,format={},readonly=on,file={}", f.format, file(&f.code)));
        add("-drive", format!("if=pflash,unit=1,format=qcow2,file={}", file(&paths.folder.join("firmware.qcow2"))));
    }

    // The disk goes first: once a system is on it, the disc is no longer needed to start.
    add("-drive", format!("if=none,id=disk,format=qcow2,discard=unmap,detect-zeroes=unmap,file={}", file(&paths.folder.join("disk.qcow2"))));
    add("-device", match m.family {
        // Old systems know this one, and systems that were installed in another program.
        _ if !arm && (m.legacy || m.sata) => "ide-hd,bus=ide.0,drive=disk,bootindex=0".into(),
        // Windows knows NVMe by itself, so its setup needs no extra driver.
        Family::Windows => "nvme,serial=kennel,drive=disk,bootindex=0".into(),
        _ => "virtio-blk-pci,drive=disk,bootindex=0".to_string(),
    });
    add("-device", "qemu-xhci,id=usb".into());
    if !m.legacy {
        add("-device", "usb-kbd,bus=usb.0".into());
    }
    add("-device", "usb-tablet,bus=usb.0".into());
    if let Some(disc) = &m.disc {
        let raw = disc.extension().is_some_and(|e| e.eq_ignore_ascii_case("img"));
        if raw {
            add("-drive", format!("if=none,id=disc,format=raw,snapshot=on,file={}", file(disc)));
            add("-device", "usb-storage,bus=usb.0,drive=disc,bootindex=1".into());
        } else {
            add("-drive", format!("if=none,id=disc,media=cdrom,readonly=on,format=raw,file={}", file(disc)));
            add("-device", if arm { "usb-storage,bus=usb.0,drive=disc,bootindex=1".into() } else { "ide-cd,bus=ide.1,drive=disc,bootindex=1".to_string() });
        }
    }
    if windows {
        if let Some(drivers) = &m.drivers {
            add("-drive", format!("if=none,id=drivers,media=cdrom,readonly=on,format=raw,file={}", file(drivers)));
            add("-device", "usb-storage,bus=usb.0,drive=drivers".into());
        }
        let answers = paths.folder.join("answers.img");
        if answers.exists() {
            add("-drive", format!("if=none,id=answers,format=raw,file={}", file(&answers)));
            add("-device", "usb-storage,bus=usb.0,drive=answers,removable=on".into());
        }
    }

    // Only IPv4: QEMU offers IPv6 also when this computer has none, and that makes Firefox in Ubuntu 26.10 crash.
    add("-netdev", "user,id=net,ipv6=off".into());
    add("-device", format!("{},netdev=net,mac=52:54:00:{}:{}:{}", if m.legacy { "e1000" } else { "virtio-net-pci" }, &m.id[..2], &m.id[2..4], &m.id[4..6]));
    add("-device", "virtio-rng-pci".into());
    let sound = match host {
        _ if !sound => "none",
        Host::Mac => "coreaudio",
        Host::Windows => "dsound",
        Host::Linux => "pa",
    };
    add("-audiodev", format!("{sound},id=sound"));
    add("-device", "intel-hda".into());
    add("-device", "hda-output,audiodev=sound".into());
    if m.clipboard {
        add("-device", "virtio-serial-pci".into());
        add("-chardev", "qemu-vdagent,id=agent,name=vdagent,clipboard=on,mouse=off".into());
        add("-device", "virtserialport,chardev=agent,name=com.redhat.spice.0".into());
    }

    let mut card = match (arm, m.legacy, gl) {
        (_, true, _) => "VGA,vgamem_mb=64",
        // Windows on Arm starts on a plain picture; the driver takes over from there.
        (true, _, _) if windows => "virtio-gpu-pci,ramfb=on",
        (true, _, true) => "virtio-gpu-gl-pci",
        (true, _, false) => "virtio-gpu-pci",
        (false, _, true) => "virtio-vga-gl",
        (false, _, false) => "virtio-vga",
    }
    .to_string();
    if gl && m.vulkan && host == Host::Linux {
        card += ",venus=on,blob=on,hostmem=4G";
    }
    add("-device", card);
    add("-display", match (host, gl) {
        // Most Linux systems would draw everything at half its size with the pixels of a Retina screen. Windows
        // is told the scale in windows.rs.
        // shortcut: Linux is not as sharp as it can be there, add a switch when someone asks for it.
        (Host::Mac, _) => format!("cocoa,zoom-to-fit=on,zoom-interpolation=on{}{}", if gl { ",gl=es" } else { "" }, if windows { ",retina=on" } else { "" }),
        // These two would cut the power without a question when somebody closes the window. The Mac one asks.
        // Through ANGLE and Direct3D. The OpenGL of Windows itself needs a good driver, and QEMU crashes without one.
        (Host::Windows, true) => "sdl,gl=es,window-close=off".into(),
        (Host::Windows, false) => "sdl,window-close=off".into(),
        (Host::Linux, true) => "gtk,gl=on,zoom-to-fit=on,window-close=off".into(),
        (Host::Linux, false) => "gtk,zoom-to-fit=on,window-close=off".to_string(),
    });
    add("-qmp", format!("unix:{},server=on,wait=off", file(paths.socket)));
    a.extend(["-nodefaults".into(), "-no-user-config".into()]);
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn line(change: impl Fn(&mut Machine), host: Host, native: &str) -> String {
        let mut m = Machine::example();
        change(&mut m);
        let f = Firmware { code: "/fw/code.fd".into(), format: "raw", vars: None, size: 1 };
        let firmware = (!m.legacy).then_some(&f);
        arguments(&m, host, native, firmware, &Paths { folder: Path::new("/m"), socket: Path::new("/s"), share: None }, true, true).join(" ")
    }

    #[test]
    fn every_host_uses_its_own_acceleration() {
        let x64 = |m: &mut Machine| m.arch = "x64".into();
        assert!(line(|_| {}, Host::Mac, "arm64").contains("-machine virt,spcr=off -accel hvf -cpu host"));
        assert!(line(|m| m.family = Family::Windows, Host::Mac, "arm64").contains("-accel hvf,kernel-irqchip=off"));
        assert!(line(x64, Host::Windows, "x64").contains("-accel whpx"));
        assert!(line(x64, Host::Linux, "x64").contains("-accel kvm -cpu host"));
        assert!(line(x64, Host::Mac, "arm64").contains("-accel tcg"));
    }

    #[test]
    fn the_gpu_is_on_unless_it_cannot_be() {
        assert!(line(|_| {}, Host::Mac, "arm64").contains("virtio-gpu-gl-pci -display cocoa,zoom-to-fit=on,zoom-interpolation=on,gl=es"));
        assert!(!line(|m| m.gpu = false, Host::Mac, "arm64").contains("gl"));
        assert!(!line(|m| m.family = Family::Windows, Host::Mac, "arm64").contains("gl=es"));
        let vulkan = |m: &mut Machine| (m.vulkan, m.arch) = (true, "x64".into());
        assert!(line(vulkan, Host::Linux, "x64").contains("virtio-vga-gl,venus=on"));
        assert!(!line(vulkan, Host::Mac, "x64").contains("venus"));
    }

    #[test]
    fn odd_names_and_folders_stay_one_value() {
        let l = line(|m| (m.name, m.disc) = ("a,b".into(), Some(PathBuf::from("/x,y/z.iso"))), Host::Mac, "arm64");
        assert!(l.contains("-name guest=a,,b ") && l.contains("file=/x,,y/z.iso"));
    }

    #[test]
    fn old_systems_get_old_hardware() {
        let l = line(|m| (m.legacy, m.arch) = (true, "x64".into()), Host::Linux, "x64");
        assert!(l.contains("ide-hd,bus=ide.0") && l.contains("e1000") && l.contains("VGA") && !l.contains("pflash"));
    }

    #[test]
    fn a_disc_image_for_usb_sticks_is_never_written_to() {
        let l = line(|m| m.disc = Some("/z.IMG".into()), Host::Mac, "arm64");
        assert!(l.contains("snapshot=on,file=/z.IMG"));
    }
}
