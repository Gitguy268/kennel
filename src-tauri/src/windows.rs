//! Lets Windows set itself up: a small disk with the answers to every question of the installer.
//!
//! The answer file is adapted from Quickemu (https://github.com/quickemu-project/quickemu), MIT,
//! Copyright (c) 2020-2026 Martin Wimpress and contributors.

use crate::Res;
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// Microsoft-signed drivers for the network and the screen, from the virtio-win project.
pub const DRIVERS: (&str, &str) = ("https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/archive-virtio/virtio-win-0.1.302-1/virtio-win-0.1.302.iso", "303f7ae40dad495d6ae474fdc571df58958a4dbc5c37a522d80f9a203867949d");

/// A name Windows accepts for an account.
pub fn account(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control() && !"\"/\\[]:;|=,+*?<>@&'%".contains(*c)).take(20).collect();
    let clean = clean.trim().trim_end_matches('.').to_string();
    // These belong to Windows itself.
    if clean.is_empty() || ["administrator", "guest", "system", "defaultaccount"].contains(&clean.to_lowercase().as_str()) { "User".into() } else { clean }
}

pub fn answers(arch: &str, language: &str, user: &str) -> String {
    include_str!("autounattend.xml")
        .replace("{arch}", if arch == "arm64" { "arm64" } else { "amd64" })
        .replace("{language}", if language.is_empty() || !language.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { "en-US" } else { language })
        .replace("{user}", &account(user))
}

/// Runs once, at the first desktop. The driver disc can have any letter.
fn setup(arch: &str, sharp: bool) -> String {
    let arch = if arch == "arm64" { "ARM64" } else { "amd64" };
    let mut lines = vec!["@echo off".to_string()];
    for letter in 'D'..='J' {
        for driver in ["NetKVM", "viogpudo", "vioserial", "viorng", "Balloon"] {
            lines.push(format!("if exist {letter}:\\{driver}\\w11\\{arch}\\*.inf pnputil /add-driver {letter}:\\{driver}\\w11\\{arch}\\*.inf /install"));
        }
    }
    lines.push("powercfg /hibernate off".into());
    lines.push("powercfg /change standby-timeout-ac 0".into());
    lines.push("powercfg /change monitor-timeout-ac 0".into());
    if sharp {
        // The driver does not tell Windows how large the screen is, so text would be half its size.
        lines.push(r#"reg add "HKCU\Control Panel\Desktop" /v LogPixels /t REG_DWORD /d 192 /f"#.into());
        lines.push(r#"reg add "HKCU\Control Panel\Desktop" /v Win8DpiScaling /t REG_DWORD /d 1 /f"#.into());
    }
    // The answers also erase the disk. Without them, starting from the Windows disc later is safe.
    lines.push(r#"del /f "%~dp0autounattend.xml""#.into());
    lines.push("shutdown /r /t 5".into());
    lines.join("\r\n") + "\r\n"
}

pub fn write_disk(path: &Path, arch: &str, language: &str, user: &str, sharp: bool) -> Res<()> {
    let text = |e: std::io::Error| format!("The answers for Windows could not be written: {e}");
    let temp = path.with_extension("new");
    {
        let file = File::options().read(true).write(true).create(true).truncate(true).open(&temp).map_err(text)?;
        file.set_len(16 << 20).map_err(text)?;
        fatfs::format_volume(&file, fatfs::FormatVolumeOptions::new().volume_label(*b"KENNEL     ")).map_err(text)?;
        let disk = fatfs::FileSystem::new(&file, fatfs::FsOptions::new()).map_err(text)?;
        let root = disk.root_dir();
        root.create_file("autounattend.xml").and_then(|mut f| f.write_all(answers(arch, language, user).as_bytes())).map_err(text)?;
        root.create_file("kennel.cmd").and_then(|mut f| f.write_all(setup(arch, sharp).as_bytes())).map_err(text)?;
    }
    std::fs::rename(&temp, path).map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn the_disk_holds_the_answers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("answers.img");
        write_disk(&path, "arm64", "nl-NL", "Ada <b>", true).unwrap();
        let disk = fatfs::FileSystem::new(File::options().read(true).write(true).open(&path).unwrap(), fatfs::FsOptions::new()).unwrap();
        let mut text = String::new();
        disk.root_dir().open_file("autounattend.xml").unwrap().read_to_string(&mut text).unwrap();
        assert!(text.contains("processorArchitecture=\"arm64\"") && !text.contains("amd64") && !text.contains('{'));
        assert!(text.contains("<UILanguage>nl-NL</UILanguage>") && text.contains("<Name>Ada b</Name>"));
        let mut script = String::new();
        disk.root_dir().open_file("kennel.cmd").unwrap().read_to_string(&mut script).unwrap();
        assert!(script.contains(r#"del /f "%~dp0autounattend.xml""#));
    }

    #[test]
    fn account_names_are_ones_windows_takes() {
        assert_eq!(account("  Ada Lovelace. "), "Ada Lovelace");
        assert_eq!(account("Administrator"), "User");
        assert_eq!(account("<&>"), "User");
        assert_eq!(account(&"x".repeat(40)).len(), 20);
    }
}
