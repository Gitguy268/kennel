//! What the screens work out before they show it.

use crate::catalogue::{Icon, Image, System};
use crate::machine::Family;

pub const WHPX_OFF: &str = "Windows has the part that runs machines at full speed turned off.";

/// This computer, and what it can run.
#[derive(Clone)]
pub struct About {
    pub os: &'static str,
    pub arch: &'static str,
    pub cpus: u32,
    /// In MB.
    pub memory: u32,
    pub systems: Vec<System>,
    pub folder: std::path::PathBuf,
}

/// A system with only a name and a line about it; the rest is filled in by whoever makes it.
pub fn plain(id: &str, name: &str, about: &str) -> System {
    System { id: id.into(), name: name.into(), about: about.into(), site: String::new(), login: None, legacy: false, disk: None, memory: None, icon: None, images: Vec::new(), family: None }
}

pub fn windows() -> System {
    let path = "M0 0h11.4v11.4H0zM12.6 0H24v11.4H12.6zM0 12.6h11.4V24H0zM12.6 12.6H24V24H12.6z";
    System {
        site: "https://www.microsoft.com/windows".into(),
        icon: Some(Icon { path: path.into(), colour: "#0067C0".into() }),
        family: Some(Family::Windows),
        ..plain("windows", "Windows 11", "Sets itself up, from the installation disc to the desktop. The disc comes from Microsoft.")
    }
}

pub fn macos() -> System {
    let path = "M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701";
    System {
        site: "https://www.apple.com/macos/".into(),
        icon: Some(Icon { path: path.into(), colour: "#3A3A3C".into() }),
        family: Some(Family::Macos),
        ..plain("macos", "macOS", "The newest macOS this Mac can run, straight from Apple. This part of Kennel is experimental.")
    }
}

/// The ones most people look for come first.
const FIRST: [&str; 12] = ["ubuntu", "windows", "macos", "fedora", "debian", "linuxmint", "zorin", "elementary", "archlinux", "kali", "alpine", "opensuse"];

pub fn everything(about: &About) -> Vec<System> {
    let mut list = about.systems.clone();
    list.push(windows());
    if about.os == "macos" && about.arch == "arm64" {
        list.push(macos());
    }
    list.sort_by_key(|s| (FIRST.iter().position(|f| *f == s.id).unwrap_or(FIRST.len()), s.name.to_lowercase()));
    list
}

/// Whether the system has a version for the processor of this computer.
pub fn native(s: &System, arch: &str) -> bool {
    s.family.is_some() || s.images.iter().any(|i| i.arch == arch)
}

/// What this computer can run at all. An Intel or AMD computer can't run Arm systems here.
pub fn possible(s: &System, arch: &str) -> bool {
    native(s, arch) || arch == "arm64"
}

pub fn matches(s: &System, query: &str) -> bool {
    let text = format!("{} {}", s.name, s.id).to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| text.contains(w))
}

/// The versions to choose from, those for this processor first.
pub fn versions(s: &System, arch: &str) -> Vec<Image> {
    let mut list: Vec<Image> = s.images.iter().filter(|i| i.arch == arch || arch == "arm64").cloned().collect();
    list.sort_by_key(|i| i.arch != arch);
    list
}

/// The place of the version most people want: the newest with an ordinary desktop.
pub fn best(images: &[Image]) -> usize {
    let own = |i: &Image| i.arch == images[0].arch && i.release == images[0].release;
    let find = |e: &&str| images.iter().position(|i| own(i) && i.edition.to_lowercase() == **e);
    ["", "desktop", "workstation", "gnome", "cinnamon", "kde", "xfce"].iter().find_map(find).unwrap_or(0)
}

pub fn version_name(i: &Image, arch: &str) -> String {
    let name = format!("{} {}", i.release, i.edition).trim().replace('_', " ");
    if i.arch == arch { name } else { format!("{name} (for Intel and AMD, slow here)") }
}

/// Half of the computer at most, and never so little that a desktop is no fun: processors, memory
/// in MB and disk in GB.
pub fn defaults(about: &About, s: &System) -> (u32, u32, u32) {
    let heavy = s.family.is_some();
    let quarter = (about.memory + 1024) / 2048 * 512;
    let least = (if heavy { 4096 } else { 2048 }).max(s.memory.unwrap_or(0).div_ceil(512) * 512);
    (
        (about.cpus / 2).clamp(2, 8).min(about.cpus).max(1),
        least.max(quarter.min(8192)).min(about.memory * 3 / 4 / 512 * 512),
        (if heavy { 80 } else { 64 }).max(s.disk.unwrap_or(0)),
    )
}

pub fn bytes(n: u64) -> String {
    let n = n as f64;
    if n >= 1e9 {
        format!("{:.1} GB", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.0} MB", n / 1e6)
    } else {
        format!("{:.0} KB", n / 1e3)
    }
}

pub fn memory_name(mb: u32) -> String {
    if mb.is_multiple_of(1024) { format!("{} GB", mb / 1024) } else { format!("{:.1} GB", mb as f64 / 1024.0) }
}

/// A colour such as "#0067C0" as a number. The list of systems can come from the internet.
pub fn colour(text: &str) -> u32 {
    text.strip_prefix('#').filter(|t| t.len() == 6).and_then(|t| u32::from_str_radix(t, 16).ok()).unwrap_or(0x59636f)
}

/// Black or white, whichever reads best on a colour.
pub fn ink(colour: u32) -> u32 {
    let part = |shift: u32| {
        let c = (colour >> shift & 255) as f64 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    if 0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0) > 0.3 { 0x1b1d22 } else { 0xffffff }
}

/// A name for a file of the user: the label on the disc, or else the file name.
pub fn file_title(path: &str, label: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let file = file.rsplit_once('.').map_or(file, |(name, _)| name);
    let text = if label.trim().is_empty() { file } else { label };
    let words: Vec<&str> = text.split(|c: char| c == '_' || c == '-' || c.is_whitespace()).filter(|w| !w.is_empty()).collect();
    let text: String = words.join(" ").chars().take(40).collect();
    if text.is_empty() { "My system".into() } else { text }
}

/// A name no other machine has yet.
pub fn free_name(name: &str, taken: &[&str]) -> String {
    let mut result = name.to_string();
    let mut n = 1;
    while taken.contains(&result.as_str()) {
        n += 1;
        result = format!("{name} {n}");
    }
    result
}

/// Letters that stand in for a mark.
pub fn letters(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn mac() -> About {
        let systems = serde_json::from_str(include_str!("../catalogue.json")).unwrap();
        About { os: "macos", arch: "arm64", cpus: 10, memory: 16384, systems, folder: "/Users/ada/Kennel".into() }
    }

    #[test]
    fn macos_is_only_offered_on_a_mac() {
        let pc = About { os: "windows", arch: "x64", ..mac() };
        assert!(everything(&mac()).iter().any(|s| s.id == "macos"));
        assert!(!everything(&pc).iter().any(|s| s.id == "macos"));
        assert_eq!(everything(&pc)[..2].iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["ubuntu", "windows"]);
    }

    #[test]
    fn a_pc_never_gets_an_arm_version_and_a_mac_gets_the_arm_version_first() {
        for s in &mac().systems {
            assert!(versions(s, "x64").iter().all(|i| i.arch == "x64"));
            if native(s, "arm64") {
                let list = versions(s, "arm64");
                assert_eq!(list[best(&list)].arch, "arm64", "{}", s.id);
            }
        }
    }

    #[test]
    fn search_needs_every_word() {
        let find = |q: &str| mac().systems.iter().filter(|s| matches(s, q)).map(|s| s.id.clone()).collect::<Vec<_>>();
        assert_eq!(find(" ubuntu  mate "), ["ubuntu-mate"]);
        assert!(find("zzz").is_empty());
    }

    #[test]
    fn a_machine_never_gets_more_than_the_computer_can_miss() {
        for memory in [4096, 8192, 16384, 65536] {
            for cpus in [1, 2, 4, 24] {
                for s in [&windows(), &mac().systems[0]] {
                    let (c, m, _) = defaults(&About { memory, cpus, ..mac() }, s);
                    assert!(m <= memory / 4 * 3);
                    assert!((1..=cpus).contains(&c));
                }
            }
        }
        assert_eq!(defaults(&mac(), &windows()), (5, 4096, 80));
    }

    #[test]
    fn names() {
        assert_eq!(free_name("Ubuntu", &["Ubuntu", "Ubuntu 2"]), "Ubuntu 3");
        assert_eq!(file_title("C:\\discs\\my_own-os.iso", ""), "my own os");
        assert_eq!(file_title("/a.iso", "ALPINE_VIRT"), "ALPINE VIRT");
        assert_eq!((ink(0x000000), ink(0xffffff)), (0xffffff, 0x1b1d22));
        assert_eq!((colour("#0067C0"), colour("red"), colour("#é123")), (0x0067c0, 0x59636f, 0x59636f));
        assert_eq!(letters("ALPINE VIRT 3"), "AV");
        assert_eq!((memory_name(4096), memory_name(1536), bytes(1_200_000_000)), ("4 GB".into(), "1.5 GB".into(), "1.2 GB".into()));
    }
}
