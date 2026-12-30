//! What the screens can ask for. The tests of the interface answer with a stand-in.

use crate::catalogue;
use crate::disc::{self, Contents};
use crate::download::quiet;
use crate::logic::About;
use crate::machine::{Change, Kennel, Settings, Shown, Wish, host_size};
use crate::{Res, qemu};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Snapshot {
    pub name: String,
    /// In seconds since 1970.
    pub date: i64,
}

/// Called from threads of their own; most of these take a while.
pub trait Back: Send + Sync {
    fn about(&self) -> About;
    /// Whether the screen of this Mac has two pixels where another has one.
    fn sharp(&self, _sharp: bool) {}
    fn machines(&self) -> Vec<Shown>;
    fn create(&self, wish: Wish) -> Res<()>;
    fn resume(&self, id: &str) -> Res<()>;
    fn cancel(&self, id: &str) -> Res<()>;
    fn start(&self, id: &str) -> Res<()>;
    fn power(&self, id: &str, what: &str) -> Res<()>;
    /// The screen of a machine, as a PNG file.
    fn preview(&self, id: &str) -> Res<Vec<u8>>;
    fn change(&self, id: &str, change: Change) -> Res<()>;
    fn delete(&self, id: &str) -> Res<()>;
    fn snapshot(&self, id: &str, action: &str, name: &str) -> Res<Vec<Snapshot>>;
    fn inspect(&self, file: &Path) -> Res<Contents>;
    fn leftovers(&self) -> u64;
    fn clear_downloads(&self) -> Res<()>;
    fn set_folder(&self, folder: PathBuf) -> Res<()>;
    /// Shows Microsoft's download page. When the user presses its download button, `got` gets the
    /// link, so Kennel can do the download and resume it.
    fn windows_page(&self, got: Box<dyn Fn(String) + Send>) -> Res<()>;
    fn close_windows_page(&self);
    fn enable_whpx(&self) -> Res<()>;
    fn open_link(&self, url: &str) -> Res<()>;
}

/// Microsoft's own servers, and nothing that only looks like them.
pub fn is_windows_disc(url: &str) -> bool {
    let Ok(url) = url.parse::<url::Url>() else { return false };
    url.scheme() == "https" && url.host_str().is_some_and(|h| h.ends_with(".microsoft.com")) && url.path().to_lowercase().ends_with(".iso")
}

pub struct Real {
    kennel: Arc<Kennel>,
    page: Arc<Mutex<Option<Child>>>,
}

impl Real {
    pub fn new(kennel: Arc<Kennel>) -> Real {
        Real { kennel, page: Arc::default() }
    }

    fn prepare(&self, id: String) {
        let k = self.kennel.clone();
        std::thread::spawn(move || k.prepare(&id));
    }
}

fn close(page: &Mutex<Option<Child>>) {
    if let Some(mut child) = page.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        close(&self.page);
    }
}

impl Back for Real {
    fn about(&self) -> About {
        let (cpus, memory) = host_size();
        About { os: std::env::consts::OS, arch: qemu::ARCH, cpus, memory, systems: catalogue::list(&self.kennel.data).to_vec(), folder: self.kennel.settings().folder }
    }

    fn sharp(&self, sharp: bool) {
        self.kennel.sharp.store(sharp, std::sync::atomic::Ordering::Relaxed);
    }

    fn machines(&self) -> Vec<Shown> {
        self.kennel.list()
    }

    fn create(&self, wish: Wish) -> Res<()> {
        self.prepare(self.kennel.create(wish)?.id);
        Ok(())
    }

    fn resume(&self, id: &str) -> Res<()> {
        self.prepare(self.kennel.get(id)?.id);
        Ok(())
    }

    fn cancel(&self, id: &str) -> Res<()> {
        self.kennel.cancel(id);
        Ok(())
    }

    fn start(&self, id: &str) -> Res<()> {
        self.kennel.start(id)
    }

    fn power(&self, id: &str, what: &str) -> Res<()> {
        self.kennel.power(id, what)
    }

    fn preview(&self, id: &str) -> Res<Vec<u8>> {
        self.kennel.preview(id)
    }

    fn change(&self, id: &str, change: Change) -> Res<()> {
        self.kennel.change(id, change)
    }

    fn delete(&self, id: &str) -> Res<()> {
        self.kennel.delete(id)
    }

    fn snapshot(&self, id: &str, action: &str, name: &str) -> Res<Vec<Snapshot>> {
        let list = self.kennel.snapshot(id, action, name)?;
        let read = |s: &serde_json::Value| Snapshot { name: s["name"].as_str().unwrap_or("").into(), date: s["date-sec"].as_i64().unwrap_or(0) };
        Ok(list.as_array().into_iter().flatten().map(read).collect())
    }

    fn inspect(&self, file: &Path) -> Res<Contents> {
        disc::inspect(file)
    }

    fn leftovers(&self) -> u64 {
        self.kennel.leftovers().1
    }

    fn clear_downloads(&self) -> Res<()> {
        self.kennel.clear_downloads()
    }

    fn set_folder(&self, folder: PathBuf) -> Res<()> {
        self.kennel.idle()?;
        let test = folder.join(".kennel-test");
        std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&test, "")).map_err(|e| format!("Kennel can't write to that folder: {e}"))?;
        let _ = std::fs::remove_file(test);
        self.kennel.save_settings(&Settings { folder })
    }

    fn windows_page(&self, got: Box<dyn Fn(String) + Send>) -> Res<()> {
        let mut page = self.page.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(child) = page.as_mut()
            && child.try_wait().is_ok_and(|done| done.is_none())
            && let Some(input) = child.stdin.as_mut()
            && writeln!(input).and_then(|_| input.flush()).is_ok()
        {
            return Ok(());
        }
        const SORRY: &str = "Microsoft's page can't be shown here. Get Windows 11 from microsoft.com/software-download in your browser, and then choose \"Use an .iso I have\".";
        let program = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(format!("kennel-page{}", std::env::consts::EXE_SUFFIX));
        let mut child = quiet(program).arg(qemu::ARCH).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().map_err(|_| SORRY)?;
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok);
        if lines.next().as_deref() != Some("ready") {
            let _ = child.kill();
            let _ = child.wait();
            return Err(SORRY.into());
        }
        *page = Some(child);
        let page = self.page.clone();
        std::thread::spawn(move || {
            if let Some(link) = lines.find(|l| is_windows_disc(l)) {
                close(&page);
                got(link);
            }
        });
        Ok(())
    }

    /// Its link would come to nothing once the user left the screen that waits for it.
    fn close_windows_page(&self) {
        close(&self.page);
    }

    /// Turns on the part of Windows that runs machines at full speed. Windows asks for permission itself.
    fn enable_whpx(&self) -> Res<()> {
        let script = "$ErrorActionPreference = 'Stop'; $p = Start-Process dism.exe -Verb RunAs -Wait -PassThru -ArgumentList '/online','/enable-feature','/featurename:HypervisorPlatform','/all','/norestart'; exit $p.ExitCode";
        let done = quiet("powershell").args(["-NoProfile", "-Command", script]).output().map_err(|e| e.to_string())?;
        // 3010 says that it worked and the computer has to restart.
        match done.status.code() {
            Some(0 | 3010) => Ok(()),
            code => Err(format!("Windows did not turn it on (code {}). You need an administrator account for this. You can also do it yourself: search for \"Turn Windows features on or off\" and choose Windows Hypervisor Platform.", code.unwrap_or(-1))),
        }
    }

    /// Web links open in the browser. Anything else, such as a program or a file, is refused.
    fn open_link(&self, url: &str) -> Res<()> {
        if !url.starts_with("https://") {
            return Err("Only web links can be opened.".into());
        }
        open::that_detached(url).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_microsoft_gives_windows() {
        assert!(is_windows_disc("https://software.download.prss.microsoft.com/dbazure/Win11_25H2_Dutch_Arm64.iso?t=1&P1=2"));
        for bad in ["http://a.microsoft.com/x.iso", "https://evilmicrosoft.com/x.iso", "https://microsoft.com.evil.nl/x.iso", "https://a.microsoft.com/x.exe", "x.iso"] {
            assert!(!is_windows_disc(bad), "{bad}");
        }
    }
}
