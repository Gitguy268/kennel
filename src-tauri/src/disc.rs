//! Looks inside a file somebody brings: what system it holds and how it has to start.

use serde::Serialize;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Contents {
    /// "disc" to install from, "disk" with a system already on it, or "ipsw" for macOS.
    pub what: &'static str,
    pub arch: Option<&'static str>,
    /// Starts only on the old BIOS, not on UEFI.
    pub legacy: bool,
    pub windows: bool,
    /// Language of a Windows disc, such as "en-US".
    pub language: Option<String>,
    pub label: String,
}

const SECTOR: u64 = 2048;

fn read_at(file: &mut File, at: u64, len: usize) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(len.min(1 << 24));
    file.seek(SeekFrom::Start(at))?;
    file.take(len as u64).read_to_end(&mut buf)?;
    Ok(buf)
}

fn number(bytes: &[u8]) -> u64 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap()) as u64
}

pub fn inspect(path: &Path) -> Result<Contents, String> {
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match extension.as_str() {
        "qcow2" | "vdi" | "vmdk" | "vhd" | "vhdx" => return Ok(Contents { what: "disk", ..Default::default() }),
        "ipsw" => return Ok(Contents { what: "ipsw", arch: Some("arm64"), ..Default::default() }),
        "iso" | "img" => {}
        _ => return Err("Kennel can use .iso, .img, .qcow2, .vdi, .vmdk, .vhd, .vhdx and .ipsw files.".into()),
    }
    let mut file = File::open(path).map_err(|e| format!("This file can't be opened: {e}"))?;
    // Cloud images are often a qcow2 disk with the name .img.
    if read_at(&mut file, 0, 4).is_ok_and(|b| b == b"QFI\xfb") {
        return Ok(Contents { what: "disk", ..Default::default() });
    }
    let found = Contents { what: "disc", ..Default::default() };
    // Sector 16 describes the disc, sector 17 points at the list of boot images.
    let head = read_at(&mut file, 16 * SECTOR, 2 * SECTOR as usize).map_err(|e| e.to_string())?;
    if head.len() < 2 * SECTOR as usize || &head[1..6] != b"CD001" {
        if extension == "iso" {
            return Err("This .iso file is damaged or not finished downloading.".into());
        }
        return Ok(found);
    }
    let label = String::from_utf8_lossy(&head[40..72]).trim().to_string();
    let boot = &head[SECTOR as usize..];
    let mut arch = None;
    let mut efi = false;
    let mut bios = false;
    if &boot[1..6] == b"CD001" && boot[0] == 0 {
        let list = read_at(&mut file, number(&boot[71..75]) * SECTOR, SECTOR as usize).map_err(|e| e.to_string())?;
        for entry in entries(&list) {
            if entry.0 != 0xEF {
                bios = true;
                continue;
            }
            efi = true;
            // The boot image is a small FAT disk; its folder lists the start file by its short name.
            let image = read_at(&mut file, entry.1 * SECTOR, 16 << 20).unwrap_or_default();
            let has = |name: &[u8]| image.windows(name.len()).any(|w| w == name);
            arch = arch.or(if has(b"BOOTAA64EFI") { Some("arm64") } else if has(b"BOOTX64 EFI") { Some("x64") } else { None });
        }
    }
    // "CCCOMA_A64FRE_EN-US_DV9" is what Microsoft calls its discs.
    let parts: Vec<&str> = label.split('_').collect();
    let windows = parts.len() >= 3 && parts[1].ends_with("FRE");
    if windows {
        arch = Some(if parts[1].starts_with("A64") { "arm64" } else { "x64" });
    }
    let language = windows.then(|| {
        let (a, b) = parts[2].split_once('-').unwrap_or((parts[2], ""));
        if b.is_empty() { a.to_lowercase() } else { format!("{}-{}", a.to_lowercase(), if b.len() == 2 { b.to_string() } else { b[..1].to_string() + &b[1..].to_lowercase() }) }
    });
    Ok(Contents { arch: arch.or(if bios { Some("x64") } else { None }), legacy: bios && !efi, windows, language, label, ..found })
}

/// What a disk with a system on it needs to start.
#[derive(Default, Debug, PartialEq)]
pub struct Needs {
    pub arch: Option<&'static str>,
    pub legacy: bool,
    pub windows: bool,
}

/// Looks at the partitions of a disk. `read` gives the bytes from a sector of 512 bytes on.
pub fn needs(read: impl Fn(u64, usize) -> Result<Vec<u8>, String>) -> Result<Needs, String> {
    let head = read(0, 1 << 20)?;
    if head.len() < 1 << 20 || head[510..512] != [0x55, 0xAA] {
        return Ok(Needs::default());
    }
    let old: Vec<&[u8]> = head[446..510].chunks(16).collect();
    const EFI: [u8; 16] = [0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B];
    let efi = if &head[512..520] == b"EFI PART" {
        head[1024..1024 + 128 * 128].chunks(128).find(|p| p[..16] == EFI).map(|p| number(&p[32..36]))
    } else {
        old.iter().find(|p| p[4] == 0xEF).map(|p| number(&p[8..12]))
    };
    let Some(efi) = efi else {
        // Only Intel computers ever started without a partition for EFI.
        return Ok(Needs { arch: Some("x64"), legacy: true, windows: old.iter().any(|p| p[0] == 0x80 && p[4] == 7) });
    };
    // A small FAT disk, whose folders list the start files by their short names.
    let files = read(efi, 64 << 20)?;
    let has = |name: &[u8]| files.windows(name.len()).any(|w| w == name);
    let arch = if has(b"BOOTAA64EFI") { Some("arm64") } else if has(b"BOOTX64 EFI") { Some("x64") } else { None };
    Ok(Needs { arch, legacy: false, windows: has(b"MICROS~1   ") })
}

/// The platform and start sector of every boot image in an El Torito boot catalogue.
fn entries(list: &[u8]) -> Vec<(u8, u64)> {
    let mut found = Vec::new();
    if list.len() < 64 || list[0] != 1 {
        return found;
    }
    if list[32] == 0x88 {
        found.push((list[1], number(&list[40..44])));
    }
    let mut at = 64;
    while at + 32 <= list.len() && matches!(list[at], 0x90 | 0x91) {
        let (platform, count) = (list[at + 1], u16::from_le_bytes([list[at + 2], list[at + 3]]));
        let last = list[at] == 0x91;
        for _ in 0..count {
            at += 32;
            if at + 32 > list.len() {
                return found;
            }
            if list[at] == 0x88 {
                found.push((platform, number(&list[at + 8..at + 12])));
            }
        }
        at += 32;
        if last {
            break;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disc with one boot image per given platform; the EFI one lists `file`.
    fn disc(label: &str, platforms: &[u8], file: &[u8]) -> Vec<u8> {
        let mut d = vec![0u8; 40 * 2048];
        d[16 * 2048 + 1..16 * 2048 + 6].copy_from_slice(b"CD001");
        d[16 * 2048 + 40..16 * 2048 + 72].copy_from_slice(format!("{label:<32}").as_bytes());
        d[17 * 2048 + 1..17 * 2048 + 6].copy_from_slice(b"CD001");
        d[17 * 2048 + 71] = 20;
        let list = 20 * 2048;
        d[list] = 1;
        d[list + 1] = platforms[0];
        d[list + 32] = 0x88;
        d[list + 40] = 30;
        for (n, p) in platforms[1..].iter().enumerate() {
            let at = list + 64 + n * 64;
            d[at] = if n + 2 == platforms.len() { 0x91 } else { 0x90 };
            d[at + 1] = *p;
            d[at + 2] = 1;
            d[at + 32] = 0x88;
            d[at + 40] = 30;
        }
        d[30 * 2048 + 100..30 * 2048 + 100 + file.len()].copy_from_slice(file);
        d
    }

    fn look(name: &str, bytes: &[u8]) -> Result<Contents, String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        inspect(&path)
    }

    #[test]
    fn tells_systems_apart() {
        let arm = look("a.iso", &disc("Fedora-WS-Live", &[0xEF], b"BOOTAA64EFI")).unwrap();
        assert_eq!((arm.arch, arm.legacy, arm.windows), (Some("arm64"), false, false));
        let both = look("b.iso", &disc("Debian", &[0, 0xEF], b"BOOTX64 EFI")).unwrap();
        assert_eq!((both.arch, both.legacy), (Some("x64"), false));
        let old = look("c.iso", &disc("HAIKU", &[0], b"")).unwrap();
        assert_eq!((old.arch, old.legacy), (Some("x64"), true));
        let win = look("d.iso", &disc("CCCOMA_A64FRE_NL-NL_DV9", &[0xEF], b"")).unwrap();
        assert_eq!((win.arch, win.windows, win.language.as_deref()), (Some("arm64"), true, Some("nl-NL")));
        let serbian = look("e.iso", &disc("CCCOMA_X64FRE_SR-LATN-RS_DV9", &[0xEF], b"")).unwrap();
        assert!(serbian.windows);
    }

    #[test]
    fn tells_what_a_disk_needs() {
        let on = |disk: Vec<u8>| needs(|sector, len| Ok(disk.iter().skip(sector as usize * 512).take(len).copied().collect())).unwrap();
        let mut d = vec![0u8; 2 << 20];
        assert_eq!(on(d.clone()), Needs::default());
        // An old partition table with an active Windows partition.
        d[510..512].copy_from_slice(&[0x55, 0xAA]);
        (d[446], d[450]) = (0x80, 7);
        assert_eq!(on(d.clone()), Needs { arch: Some("x64"), legacy: true, windows: true });
        // A new one, whose second partition is for EFI and starts at sector 3000.
        (d[446], d[450]) = (0, 0xEE);
        d[512..520].copy_from_slice(b"EFI PART");
        d[1024 + 128..1024 + 144].copy_from_slice(&[0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B]);
        d[1024 + 160..1024 + 162].copy_from_slice(&3000u16.to_le_bytes());
        d[3000 * 512 + 640..3000 * 512 + 651].copy_from_slice(b"BOOTAA64EFI");
        assert_eq!(on(d), Needs { arch: Some("arm64"), legacy: false, windows: false });
    }

    #[test]
    fn refuses_what_is_not_a_disc() {
        assert!(look("half.iso", &[0; 1000]).is_err());
        assert!(look("photo.jpg", &[]).is_err());
        assert_eq!(look("raw.img", &[0; 1000]).unwrap().what, "disc");
        assert_eq!(look("old.VDI", &[]).unwrap().what, "disk");
        assert_eq!(look("cloud.img", b"QFI\xfb....").unwrap().what, "disk");
    }
}
