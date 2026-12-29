//! Clicks through the real interface without a window, with a stand-in for the machines. The last
//! test does it with a real machine.

use super::*;
use crate::logic::tests::mac;
use crate::machine::Job;
use cpui_test::{Harness, Role, Setup};
use std::sync::Mutex;

type Got = Box<dyn Fn(String) + Send>;

#[derive(Default)]
struct Fake {
    about: Option<About>,
    machines: Mutex<Vec<Shown>>,
    snapshots: Mutex<Vec<Snapshot>>,
    contents: Option<Contents>,
    /// What went wrong, by command.
    fails: Mutex<HashMap<&'static str, String>>,
    /// Every command, with what it got.
    said: Mutex<Vec<String>>,
    wishes: Mutex<Vec<Wish>>,
    changes: Mutex<Vec<Change>>,
    page: Mutex<Option<Got>>,
    /// The machine does not listen when it is asked to shut down.
    deaf: Mutex<bool>,
}

impl Fake {
    fn did(&self, command: &'static str, what: &str) -> Res<()> {
        self.said.lock().unwrap().push(format!("{command} {what}").trim().into());
        self.fails.lock().unwrap().get(command).map_or(Ok(()), |e| Err(e.clone()))
    }
    fn said(&self, command: &str) -> Vec<String> {
        self.said.lock().unwrap().iter().filter(|s| s.split(' ').next() == Some(command)).cloned().collect()
    }
    fn with(&self, id: &str, f: impl FnOnce(&mut Shown)) {
        f(self.machines.lock().unwrap().iter_mut().find(|m| m.machine.id == id).unwrap());
    }
}

impl Back for Fake {
    fn about(&self) -> About {
        self.about.clone().unwrap_or_else(mac)
    }
    fn machines(&self) -> Vec<Shown> {
        self.machines.lock().unwrap().clone()
    }
    fn create(&self, w: Wish) -> Res<()> {
        self.did("create", &w.name)?;
        let mut m = shown("setup");
        (m.machine.name, m.machine.id) = (w.name.clone(), format!("{:08}", self.wishes.lock().unwrap().len() + 1));
        m.job = Some(job("Downloading", 1_200_000_000, 4_600_000_000, None));
        self.machines.lock().unwrap().push(m);
        self.wishes.lock().unwrap().push(w);
        Ok(())
    }
    fn resume(&self, id: &str) -> Res<()> {
        self.with(id, |m| m.job = Some(job("Checking the download", 0, 0, None)));
        self.did("resume", id)
    }
    fn cancel(&self, id: &str) -> Res<()> {
        self.with(id, |m| m.job = None);
        self.did("cancel", id)
    }
    fn start(&self, id: &str) -> Res<()> {
        self.did("start", id)?;
        self.with(id, |m| m.state = "running");
        Ok(())
    }
    fn power(&self, id: &str, what: &str) -> Res<()> {
        if !*self.deaf.lock().unwrap() {
            self.with(id, |m| m.state = "off");
        }
        self.did("power", what)
    }
    fn preview(&self, _: &str) -> Res<Vec<u8>> {
        Err("No picture yet.".into())
    }
    fn change(&self, id: &str, c: Change) -> Res<()> {
        self.with(id, |m| (m.machine.name, m.machine.disc, m.machine.disk) = (c.name.clone(), c.disc.clone(), c.disk));
        self.changes.lock().unwrap().push(c);
        Ok(())
    }
    fn delete(&self, id: &str) -> Res<()> {
        self.machines.lock().unwrap().retain(|m| m.machine.id != id);
        self.did("delete", id)
    }
    fn snapshot(&self, _: &str, action: &str, name: &str) -> Res<Vec<Snapshot>> {
        self.did("snapshot", &format!("{action} {name}"))?;
        let mut list = self.snapshots.lock().unwrap();
        match action {
            "take" => list.push(Snapshot { name: name.into(), date: 1_798_000_000 }),
            "delete" => list.retain(|s| s.name != name),
            _ => {}
        }
        Ok(list.clone())
    }
    fn inspect(&self, _: &std::path::Path) -> Res<Contents> {
        let c = self.contents.as_ref().ok_or("This is not a disc.")?;
        Ok(Contents { what: c.what, arch: c.arch, legacy: c.legacy, windows: c.windows, language: None, label: c.label.clone() })
    }
    fn leftovers(&self) -> u64 {
        3_400_000_000
    }
    fn clear_downloads(&self) -> Res<()> {
        self.did("clear_downloads", "")
    }
    fn set_folder(&self, folder: PathBuf) -> Res<()> {
        self.did("set_folder", &folder.to_string_lossy())
    }
    fn windows_page(&self, got: Got) -> Res<()> {
        *self.page.lock().unwrap() = Some(got);
        self.did("windows_page", "")
    }
    fn close_windows_page(&self) {
        let _ = self.did("close_windows_page", "");
    }
    fn enable_whpx(&self) -> Res<()> {
        self.did("enable_whpx", "")
    }
    fn open_link(&self, url: &str) -> Res<()> {
        self.did("open_link", url)
    }
}

fn job(step: &str, done: u64, total: u64, error: Option<&str>) -> Job {
    Job { step: step.into(), done, total, error: error.map(String::from), ..Job::default() }
}

fn shown(state: &'static str) -> Shown {
    Shown { machine: Machine { system: "alpine".into(), ..Machine::example() }, state, job: None, used: 2_000_000_000 }
}

fn disc(label: &str) -> Option<Contents> {
    Some(Contents { what: "disc", arch: Some("arm64"), label: label.into(), ..Contents::default() })
}

struct Window(Harness<Main>, Arc<Fake>, (f32, f32));

fn open(fake: Fake) -> Window {
    open_at(fake, 1080, 760, false)
}

fn open_at(fake: Fake, width: i32, height: i32, dark: bool) -> Window {
    let fake = Arc::new(fake);
    let mut w = Window(Harness::with(Setup::new().size(width, height).theme(theme(dark)).fonts(fonts()), Main::new(fake.clone(), None)), fake, (width as f32, height as f32));
    w.until("the first look", |w| w.0.app.machines.is_some());
    w
}

impl Window {
    /// Lets the screen come to rest. `settle` would wait for the end of a bar that never ends.
    fn still(&mut self) {
        for _ in 0..6 {
            self.0.advance(Duration::from_millis(100));
        }
    }
    #[track_caller]
    fn until(&mut self, what: &str, ready: impl Fn(&Window) -> bool) {
        self.within(what, Duration::from_secs(10), ready);
    }
    #[track_caller]
    fn within(&mut self, what: &str, limit: Duration, ready: impl Fn(&Window) -> bool) {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            self.still();
            if ready(self) {
                return self.still();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let texts: Vec<_> = self.0.all(Role::Label).iter().filter_map(|e| e.name().map(String::from)).collect();
        panic!("never happened: {what}\non screen: {texts:#?}");
    }
    fn has(&self, role: Role, name: &str) -> bool {
        self.0.all(role).iter().any(|e| e.name() == Some(name))
    }
    fn says(&self, text: &str) -> bool {
        self.0.all(Role::Label).iter().any(|e| e.name().is_some_and(|n| n.contains(text)))
    }
    #[track_caller]
    fn see(&mut self, text: &str) {
        let text = text.to_string();
        self.until(&text.clone(), move |w| w.says(&text));
    }
    #[track_caller]
    fn title(&mut self, text: &str) {
        let text = text.to_string();
        self.until(&text.clone(), move |w| w.has(Role::Heading, &text));
    }
    /// Presses a button once it is there. In a question it is the last one with that name.
    #[track_caller]
    fn press(&mut self, name: &str) {
        let wanted = name.to_string();
        self.until(&format!("button {name}"), move |w| w.has(Role::Button, &wanted));
        let at = self.0.all(Role::Button).iter().rfind(|e| e.name() == Some(name)).unwrap().center();
        let (w, h) = self.2;
        assert!(at.0 < w && at.1 < h, "button {name} is outside the window, at {at:?}");
        self.0.click_at(at);
        self.still();
    }
    #[track_caller]
    fn fill(&mut self, name: &str, text: &str) {
        self.0.click(Role::TextInput, name);
        self.0.shortcut(cpui::Shortcut::command('a'));
        self.0.type_text(text);
        self.still();
    }
    fn wish(&self) -> Wish {
        self.1.wishes.lock().unwrap()[0].clone()
    }
}

#[test]
fn choose_a_system_and_create_it_in_two_clicks() {
    let mut w = open(Fake::default());
    w.press("Ubuntu");
    w.press("Create");
    w.see("1.2 GB of 4.6 GB");
    let wish = w.wish();
    assert_eq!((wish.system.as_str(), wish.arch.as_str()), ("ubuntu", "arm64"));
    let url = wish.url.unwrap();
    assert!(url.starts_with("https:") && url.contains("arm64") && url.ends_with(".iso"), "{url}");
    w.press("Pause");
    w.press("Continue");
    w.see("Checking the download");
}

#[test]
fn systems_for_other_processors_are_hidden_until_asked_for() {
    let mut w = open(Fake::default());
    // The search field has the focus from the start.
    w.0.type_text("linux mint");
    w.see("2 more are made for");
    w.press("Show them");
    w.press("Linux Mint Slow here");
    w.see("many times slower");
}

#[test]
fn a_pc_sees_no_arm_systems_and_no_macos() {
    let mut w = open(Fake { about: Some(About { os: "windows", arch: "x64", ..mac() }), ..Fake::default() });
    w.until("Linux Mint", |w| w.has(Role::Button, "Linux Mint"));
    assert!(!w.has(Role::Button, "macOS") && !w.says("more are made for"));
}

#[test]
fn an_own_disc_keeps_its_name() {
    let mut w = open(Fake { contents: disc("ALPINE_VIRT"), ..Fake::default() });
    w.0.app.own("/discs/alpine.iso".into());
    w.title("ALPINE VIRT");
    w.press("Create");
    w.title("Your machines");
    assert_eq!((w.wish().file, w.wish().url), (Some("/discs/alpine.iso".into()), None));
}

#[test]
fn a_file_that_is_no_disc_says_so() {
    let mut w = open(Fake::default());
    w.0.app.own("/a.txt".into());
    w.see("This is not a disc.");
    w.press("OK");
    w.title("What do you want to run?");
    w.until("the question is gone", |w| !w.says("This is not a disc."));
}

#[test]
fn windows_comes_from_microsoft() {
    let mut w = open(Fake::default());
    w.press("Windows 11");
    w.fill("Your name in Windows 11", "Ada");
    w.press("Get it from Microsoft");
    w.until("the page is open", |w| w.has(Role::Button, "Open the page again"));
    w.1.page.lock().unwrap().as_ref().unwrap()("https://x.microsoft.com/Win11.iso?t=1".into());
    w.title("Your machines");
    let wish = w.wish();
    assert_eq!((wish.user.as_str(), wish.family, wish.url.as_deref()), ("Ada", Family::Windows, Some("https://x.microsoft.com/Win11.iso?t=1")));
}

#[test]
fn without_the_page_there_is_still_the_own_iso() {
    let mut w = open(Fake { fails: Mutex::new([("windows_page", "can't be shown here".to_string())].into()), ..Fake::default() });
    w.press("Windows 11");
    w.press("Get it from Microsoft");
    w.see("can't be shown here");
    w.press("OK");
    assert!(w.has(Role::Button, "Use an .iso I have") && w.has(Role::Button, "Get it from Microsoft"));
}

#[test]
fn no_room_the_reason_is_shown_and_nothing_is_lost() {
    let mut w = open(Fake { fails: Mutex::new([("create", "There is not enough room.".to_string())].into()), ..Fake::default() });
    w.press("Debian");
    w.press("Create");
    w.see("There is not enough room.");
    w.press("OK");
    w.1.fails.lock().unwrap().clear();
    w.press("Create");
    w.title("Your machines");
}

#[test]
fn start_shut_down_and_force_off() {
    let mut w = open(Fake { machines: Mutex::new(vec![shown("off")]), ..Fake::default() });
    w.press("Start");
    w.press("Shut down");
    w.press("Start");
    w.until("it is on", |w| w.has(Role::Button, "Shut down"));
    *w.1.deaf.lock().unwrap() = true;
    w.press("Shut down");
    w.press("Shutting down");
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(w.1.said("power"), ["power shutdown", "power shutdown"]);
    for asked in w.0.app.asked.values_mut() {
        *asked -= PATIENCE;
    }
    w.see("It is still on.");
    *w.1.deaf.lock().unwrap() = false;
    w.press("Force off");
    w.see("Turn Test off right now?");
    assert_eq!(w.1.said("power").len(), 2);
    w.press("Force off");
    w.until("it is off", |w| w.has(Role::Button, "Start"));
    assert_eq!(w.1.said("power")[2], "power off");
}

#[test]
fn windows_acceleration_that_is_off_can_be_turned_on() {
    let mut w = open(Fake { machines: Mutex::new(vec![shown("off")]), fails: Mutex::new([("start", "WHPX_OFF".to_string())].into()), ..Fake::default() });
    w.press("Start");
    w.press("Turn it on");
    w.see("Restart the computer");
    assert_eq!(w.1.said("enable_whpx").len(), 1);
}

#[test]
fn the_same_after_making_a_machine() {
    let broken = Shown { job: Some(job("Starting", 0, 0, Some("WHPX_OFF"))), ..shown("setup") };
    let mut w = open(Fake { machines: Mutex::new(vec![broken]), ..Fake::default() });
    w.press("Turn it on");
    w.see("Windows asks for your permission");
    w.press("Turn it on");
    w.see("Restart the computer");
}

#[test]
fn a_dropped_file_starts_the_page_over_and_leaving_it_closes_the_page_of_microsoft() {
    let mut w = open(Fake { contents: disc("DEBIAN"), ..Fake::default() });
    w.press("Windows 11");
    w.press("Get it from Microsoft");
    w.until("the page is open", |w| w.has(Role::Button, "Open the page again"));
    w.0.app.own("/discs/debian.iso".into());
    w.title("DEBIAN");
    w.press("Create");
    w.title("Your machines");
    assert_eq!(w.wish().name, "DEBIAN");
    w.until("the page is closed", |w| w.1.said("close_windows_page").len() == 1);
}

#[test]
fn a_failed_setup_can_be_tried_again_or_deleted() {
    let broken = Shown { job: Some(job("Downloading", 0, 0, Some("No internet."))), ..shown("setup") };
    let mut other = shown("off");
    (other.machine.id, other.machine.name) = ("00000002".into(), "B".into());
    let mut w = open(Fake { machines: Mutex::new(vec![broken, other]), ..Fake::default() });
    w.see("No internet.");
    assert!(w.has(Role::Button, "Try again"));
    w.press("Delete");
    w.press("Move to bin");
    w.until("it is gone", |w| !w.says("No internet.") && w.0.app.machines().len() == 1);
}

#[test]
fn settings_disc_and_snapshots() {
    let mut m = shown("off");
    m.machine.disc = Some("/a.iso".into());
    let mut w = open(Fake { machines: Mutex::new(vec![m]), ..Fake::default() });
    w.press("Settings");
    w.until("the snapshots are read", |w| w.1.said("snapshot").len() == 1 && matches!(&w.0.app.screen, Screen::Edit(e) if !e.busy));
    w.fill("Name", "Work");
    w.press("Eject");
    w.press("Save");
    w.title("Work");
    let change = w.1.changes.lock().unwrap()[0].clone();
    assert_eq!((change.name.as_str(), change.disc, change.disk), ("Work", None, 64));
    w.0.scroll_at((540.0, 400.0), 0.0, 2000.0);
    w.still();
    w.fill("Name of the new snapshot", "Fresh");
    w.press("Take snapshot");
    w.press("Go back");
    w.see("Everything that changed in Work since then is lost.");
    w.press("Go back");
    w.until("it went back", |w| w.1.said("snapshot").contains(&"snapshot restore Fresh".into()));
}

#[test]
fn a_running_machine_cannot_be_changed() {
    let mut w = open(Fake { machines: Mutex::new(vec![shown("running")]), ..Fake::default() });
    w.press("Settings");
    w.see("Shut the machine down to change something.");
    w.0.click(Role::TextInput, "Name");
    w.0.type_text("x");
    w.0.scroll_at((540.0, 400.0), 0.0, 4000.0);
    w.still();
    w.press("Delete machine");
    let Screen::Edit(e) = &w.0.app.screen else { panic!() };
    assert_eq!(e.form.name, "Test");
    assert!(w.0.app.question.is_none());
}

#[test]
fn nothing_sticks_out_of_a_small_window() {
    for dark in [false, true] {
        let mut m = shown("running");
        m.machine.name = "A very long name for a machine that goes on".into();
        let mut w = open_at(Fake { machines: Mutex::new(vec![m]), ..Fake::default() }, 560, 460, dark);
        let inside = |w: &Window| {
            for e in w.0.all(Role::Button).iter().chain(&w.0.all(Role::Heading)) {
                let r = e.rect();
                assert!(r.x >= 0.0 && r.x + r.w <= 560.0, "{:?} is at {r:?}", e.name());
            }
        };
        inside(&w);
        w.press("New machine");
        w.title("What do you want to run?");
        inside(&w);
    }
}

/// Makes Alpine Linux, starts it, logs in, uses the network, closes Kennel and opens it again,
/// takes and restores snapshots, and starts the disk of an old Intel computer. It downloads the
/// engine and Alpine, and shows the windows of the machines:
///   cargo test -p kennel a_real_machine -- --ignored
/// SLOW=1 gives it more time, for computers without hardware virtualization. INTEL=1 imitates an
/// Intel computer on an Arm Mac.
#[test]
#[ignore = "needs the internet and a screen, and takes minutes"]
fn a_real_machine() {
    use crate::back::Real;
    use crate::{engine, machine::Kennel, qmp};
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let intel = std::env::var_os("INTEL").is_some();
    let slow = intel || std::env::var_os("SLOW").is_some_and(|v| !v.is_empty());
    let long = Duration::from_secs(if slow { 400 } else { 75 });
    let moment = Duration::from_secs(20);
    let temp = std::env::temp_dir().canonicalize().unwrap().join(format!("kennel-{}", std::process::id()));
    let (data, home, folder) = (temp.join("data"), temp.join("home"), temp.join("Machines"));
    let open = || {
        std::fs::create_dir_all(&home).unwrap();
        let kennel = Arc::new(Kennel::new(data.clone(), &home));
        let back = Arc::new(Real::new(kennel.clone()));
        (kennel, Harness::with(Setup::new().size(1080, 1400).theme(theme(false)).fonts(fonts()), Main::new(back.clone(), None)), back)
    };
    let window = |h| Window(h, Arc::default(), (1080.0, 1400.0));
    let first = |k: &Kennel| k.list().into_iter().next();
    let is = |k: &Kennel, id: &str, state: &str| {
        let end = Instant::now() + moment;
        while k.list().iter().find(|m| m.machine.id == id).unwrap().state != state {
            assert!(Instant::now() < end, "never {state}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };

    // The machine reports here once someone is logged in and the network works.
    let heard = Arc::new(AtomicUsize::new(0));
    let server = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let count = heard.clone();
    std::thread::spawn(move || {
        for mut caller in server.incoming().flatten() {
            let mut text = [0; 512];
            let n = caller.read(&mut text).unwrap_or(0);
            if text[..n].starts_with(b"GET /hello") {
                count.fetch_add(1, Ordering::Relaxed);
            }
            let _ = caller.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 6\r\n\r\nhello\n");
        }
    });

    let (kennel, harness, back) = open();
    let mut w = window(harness);
    back.set_folder(folder.clone()).unwrap();
    w.until("the systems", |w| w.has(Role::Button, "Use my own file"));
    w.0.type_text("alpine");
    w.press("Alpine Linux");
    if intel && let Screen::Create(c) = &mut w.0.app.screen {
        c.image = c.list.iter().position(|i| i.arch == "x64").unwrap();
    }
    w.press("Create");
    w.within("the machine is on", Duration::from_secs(240), |w| {
        assert!(w.0.app.question.is_none(), "{}", w.0.app.question.as_ref().unwrap().text);
        let m = first(&kennel);
        if let Some(e) = m.as_ref().and_then(|m| m.job.as_ref()?.error.clone()) {
            panic!("{e}");
        }
        m.is_some_and(|m| m.state == "running")
    });
    let id = first(&kennel).unwrap().machine.id;
    w.within("a picture", moment, |w| w.0.app.pictures.get(&id).is_some_and(|p| p.bitmap.is_some()) || kennel.preview(&id).is_ok_and(|p| p.len() > 200));
    assert!(first(&kennel).unwrap().machine.gpu, "OpenGL did not start");

    let end = Instant::now() + long;
    // Typing too early lands in the start menu. The picture stands still once Alpine asks for a name.
    let (mut still, mut before) = (0, 0);
    while still < 8 && Instant::now() < end {
        std::thread::sleep(Duration::from_secs(if slow { 5 } else { 1 }));
        let size = kennel.preview(&id).unwrap().len();
        still = if size.abs_diff(before) < 40 { still + 1 } else { 0 }; // A cursor may blink.
        before = size;
    }
    let keys = |text: &str| {
        for c in text.chars() {
            let names = match c {
                ' ' => vec!["spc".into()],
                '\n' => vec!["ret".into()],
                '-' => vec!["minus".into()],
                '/' => vec!["slash".into()],
                '.' => vec!["dot".into()],
                ';' => vec!["semicolon".into()],
                ':' => vec!["shift".into(), "semicolon".into()],
                c if c.is_ascii_uppercase() => vec!["shift".into(), c.to_ascii_lowercase().to_string()],
                c => vec![c.to_string()],
            };
            let list: Vec<_> = names.iter().map(|n: &String| serde_json::json!({ "type": "qcode", "data": n })).collect();
            qmp::ask(&kennel.socket(&id), "send-key", serde_json::json!({ "keys": list, "hold-time": 20 })).unwrap();
            std::thread::sleep(Duration::from_millis(45));
        }
    };
    while heard.load(Ordering::Relaxed) == 0 && Instant::now() < end {
        keys("root\n");
        std::thread::sleep(Duration::from_millis(1500));
        keys(&format!("ip link set eth0 up; udhcpc -i eth0; wget -O- http://10.0.2.2:{port}/hello\n"));
        std::thread::sleep(Duration::from_secs(4));
    }
    assert!(heard.load(Ordering::Relaxed) > 0, "Alpine never reached the network");
    assert!(kennel.snapshot(&id, "take", "x").unwrap_err().contains("Shut the machine down"));

    // Kennel closes, the machine stays on.
    drop((w, kennel, back));
    let (kennel, harness, back) = open();
    let mut w = window(harness);
    w.within("found again", moment, |w| w.has(Role::Button, "Shut down"));
    w.press("Force off");
    w.press("Force off");
    w.within("it is off", moment, |w| w.has(Role::Button, "Start"));
    w.press("Settings");
    let rest = |w: &Window| w.0.app.question.is_none() && matches!(&w.0.app.screen, Screen::Edit(e) if !e.busy);
    w.within("the snapshots are read", moment, rest);
    w.fill("Name of the new snapshot", "Fresh");
    w.press("Take snapshot");
    w.press("Go back");
    w.press("Go back");
    w.within("it went back", moment, rest);
    assert_eq!(back.snapshot(&id, "list", "").unwrap()[0].name, "Fresh");
    kennel.start(&id).unwrap();
    is(&kennel, &id, "running");
    kennel.power(&id, "off").unwrap();
    is(&kennel, &id, "off");

    // QEMU could take these names for the numbers of the snapshots, and the disk grows in between.
    let m = first(&kennel).unwrap().machine;
    let disk = || first(&kennel).unwrap().machine.disk;
    let snap = |action, name| kennel.snapshot(&id, action, name).unwrap();
    snap("delete", "Fresh");
    snap("take", "2");
    kennel.change(&id, Change { name: "A=1, b".into(), disk: m.disk + 6, ..form(&m) }).unwrap();
    snap("take", "1");
    snap("restore", "2");
    assert_eq!(disk(), m.disk, "the disk did not get its old size back");
    snap("restore", "1");
    assert_eq!(disk(), m.disk + 6, "the wrong snapshot came back");
    kennel.start(&id).unwrap();
    assert!(back.set_folder(folder.clone()).unwrap_err().contains("Shut your machines down"));
    kennel.power(&id, "off").unwrap();
    is(&kennel, &id, "off");

    // A disk of an old Intel system, with the kind of name cloud images have.
    let mut raw = vec![0; 2 << 20];
    raw[446] = 0x80;
    raw[450] = 0x83;
    raw[510..512].copy_from_slice(&[0x55, 0xaa]);
    let (from, cloud) = (temp.join("raw"), temp.join("cloud.img"));
    std::fs::write(&from, raw).unwrap();
    let tool = engine::find(&data).unwrap().program("qemu-img");
    assert!(crate::download::quiet(tool).args(["convert", "-f", "raw", "-O", "qcow2"]).args([&from, &cloud]).status().unwrap().success());
    let wish = Wish { name: "Old".into(), system: "own".into(), family: Family::Linux, arch: crate::qemu::ARCH.into(), cpus: 1, memory: 256, disk: 8, url: None, file: Some(cloud), user: String::new() };
    let old = kennel.create(wish).unwrap().id;
    kennel.prepare(&old);
    let found = kennel.list().into_iter().find(|m| m.machine.id == old).unwrap();
    assert!(found.job.is_none(), "{:?}", found.job.unwrap().error);
    assert_eq!((found.state, found.machine.legacy, found.machine.arch.as_str(), found.machine.disk), ("running", true, "x64", 1));
    kennel.power(&old, "off").unwrap();
    is(&kennel, &old, "off");
    kennel.delete(&old).unwrap();
    assert_eq!(kennel.list().len(), 1);
    drop((w, kennel, back));
    let _ = std::fs::remove_dir_all(temp);
}
