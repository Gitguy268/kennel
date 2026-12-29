//! The list of systems to choose from. A copy is built in; a newer one is fetched now and then.

use crate::Res;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

const NEWEST: &str = "https://raw.githubusercontent.com/Gitguy268/kennel/main/src-tauri/catalogue.json";

#[derive(Serialize, Deserialize, Clone)]
pub struct Image {
    pub release: String,
    #[serde(default)]
    pub edition: String,
    pub arch: String,
    pub url: String,
    pub size: u64,
    pub hash: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Icon {
    pub path: String,
    pub colour: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct System {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub site: String,
    /// User name and password of the live system, when a project has set them.
    pub login: Option<String>,
    #[serde(default)]
    pub legacy: bool,
    pub disk: Option<u32>,
    pub memory: Option<u32>,
    pub icon: Option<Icon>,
    pub images: Vec<Image>,
    /// Windows and macOS are not in the list and need more than a disc.
    #[serde(skip)]
    pub family: Option<crate::machine::Family>,
}

fn parse(text: &str) -> Option<Vec<System>> {
    let list: Vec<System> = serde_json::from_str(text).ok()?;
    let secure = list.iter().flat_map(|s| &s.images).all(|i| i.url.starts_with("https://"));
    (list.len() >= 20 && secure).then_some(list)
}

/// The newest list on this computer.
pub fn list(data: &Path) -> &'static [System] {
    static LIST: OnceLock<Vec<System>> = OnceLock::new();
    LIST.get_or_init(|| {
        let saved = fs::read_to_string(data.join("catalogue.json")).ok();
        saved.and_then(|t| parse(&t)).unwrap_or_else(|| parse(include_str!("../catalogue.json")).expect("the built-in list is valid"))
    })
}

/// Fetches a newer list for the next start, at most once a day. Being offline is fine.
pub fn refresh(data: &Path) {
    let file = data.join("catalogue.json");
    let fresh = |m: fs::Metadata| m.modified().ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|age| age < Duration::from_secs(86400));
    if fs::metadata(&file).is_ok_and(fresh) {
        return;
    }
    let out = crate::download::quiet("curl").args(["--disable", "-fsSL", "--proto", "=https", "--max-time", "60", "--", NEWEST]).output();
    if let Ok(out) = out {
        let text = String::from_utf8_lossy(&out.stdout);
        if out.status.success() && parse(&text).is_some() {
            let _ = crate::machine::write_whole(&file, text.as_bytes());
        }
    }
}

pub fn find(data: &Path, system: &str, url: &str) -> Res<(System, Image)> {
    let system = list(data).iter().find(|s| s.id == system).ok_or("This system is no longer in the list.")?;
    let image = system.images.iter().find(|i| i.url == url).ok_or("This version is no longer in the list.")?;
    Ok((system.clone(), image.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_list_is_sound() {
        let list = parse(include_str!("../catalogue.json")).unwrap();
        for i in list.iter().flat_map(|s| &s.images) {
            assert!(i.arch == "x64" || i.arch == "arm64");
            assert!(i.hash.as_ref().is_none_or(|h| (h.len() == 64 || h.len() == 128) && h.bytes().all(|b| b.is_ascii_hexdigit())), "{}", i.url);
        }
    }

    #[test]
    fn refuses_a_damaged_or_unsafe_list() {
        assert!(parse("[]").is_none());
        assert!(parse("<html>").is_none());
        assert!(parse(&include_str!("../catalogue.json").replacen("https://", "http://", 200)).is_none());
    }
}
