//! The window: the machines, the systems to choose from, and the settings of both.

use crate::back::{Back, Snapshot};
use crate::catalogue::{Image, System};
use crate::disc::Contents;
use crate::logic::{self, About, WHPX_OFF, bytes, colour, ink, memory_name, native};
use crate::machine::{Change, Family, Machine, Shown, Wish};
use crate::Res;
use cpui::accesskit::Role;
use cpui::{App, AppControl, Bitmap, Color, FileDialog, FillRule, FontSet, FontSpec, FontWeight, FontWeights, IconName, Key, Options, Path, Place, Rect, Sizing, Style, Theme, Ui, Waker, Window};
use cpui_desktop::SingleInstance;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const MEDIUM: FontWeight = FontWeight(550);
const STRONG: FontWeight = FontWeight(650);
const LAMP: Color = Color::hex(0xf2b63c);
const WALL: Color = Color::hex(0x343b44);
/// How long a machine may take to shut down before Kennel says something about it.
const PATIENCE: Duration = Duration::from_secs(30);

pub fn options() -> Options {
    let options = Options::new("Kennel").size(1080, 760).min_size(560, 460).integrated_title_bar(true).themes(theme(false), theme(true)).fonts(fonts());
    match Bitmap::from_png(include_bytes!("../icons/128x128.png")) {
        Ok(icon) => options.icon(icon),
        Err(_) => options,
    }
}

fn fonts() -> FontSet {
    let mut fonts = FontSet::default();
    // Between that of the text and the buttons: CPUI has one weight for both.
    fonts.weights = FontWeights::uniform(FontWeight(480));
    fonts.ui.insert(0, FontSpec::Bytes(include_bytes!("../fonts/SchibstedGrotesk.ttf").as_slice()));
    fonts
}

fn theme(dark: bool) -> Theme {
    let hex = Color::hex;
    let base = if dark { Theme::dark() } else { Theme::light() };
    let (ground, surface, line, ink, soft, alert) = if dark { (0x1f2328, 0x2b3037, 0x3d444d, 0xf1f3f5, 0xa9b1bb, 0xff9a90) } else { (0xe9ecef, 0xffffff, 0xd3d8de, 0x1b1d22, 0x565e69, 0xb3261e) };
    let base = base.with_accent(hex(ink)).with_font_size(15).with_radius(10);
    Theme {
        background: hex(ground),
        foreground: hex(ink),
        surface: hex(surface),
        muted: hex(line),
        muted_foreground: hex(soft),
        border: hex(line),
        border_strong: hex(soft),
        secondary: hex(line),
        secondary_foreground: hex(ink),
        danger: hex(alert),
        ring: hex(ink),
        control_height: 40.0,
        ..base
    }
}

enum Screen {
    Home,
    Pick,
    Settings,
    Create(Box<Create>),
    Edit(Box<Edit>),
}

struct Create {
    system: System,
    file: Option<PathBuf>,
    list: Vec<Image>,
    /// The place of the version in `list`.
    image: usize,
    name: String,
    user: String,
    cpus: u32,
    memory: u32,
    disk: u32,
    busy: bool,
    /// Microsoft's page is open.
    waiting: bool,
}

struct Edit {
    id: String,
    form: Change,
    snapshots: Vec<Snapshot>,
    title: String,
    busy: bool,
}

type Act = Box<dyn FnOnce(&mut Main)>;
struct Question {
    text: String,
    yes: Option<(String, Act)>,
}

struct Picture {
    bitmap: Option<Bitmap>,
    /// Whether the machine was on when it was made. The screen of one that is off is shown dark.
    running: bool,
    looked: Instant,
    looking: bool,
}

type Done = Box<dyn FnOnce(&mut Main) + Send>;

/// Brings answers of other threads to the window.
#[derive(Clone)]
struct Post {
    letters: Sender<Done>,
    waker: Arc<OnceLock<Waker>>,
}

impl Post {
    /// False once the window is gone.
    fn send(&self, done: impl FnOnce(&mut Main) + Send + 'static) -> bool {
        let sent = self.letters.send(Box::new(done)).is_ok();
        if let Some(waker) = self.waker.get() {
            waker.wake();
        }
        sent
    }
}

pub struct Main {
    back: Arc<dyn Back>,
    post: Post,
    letters: Receiver<Done>,
    /// Asks for a new look at the machines.
    look: Sender<()>,
    instance: Option<SingleInstance>,
    started: bool,

    about: About,
    systems: Vec<System>,
    /// The marks of the systems, in each size they are shown in.
    marks: HashMap<(String, u32), Path>,
    /// Nothing until the first look.
    machines: Option<Vec<Shown>>,
    /// When each machine was asked to shut down. Some systems ask a question first, or ignore it.
    asked: HashMap<String, Instant>,
    pictures: HashMap<String, Picture>,

    screen: Screen,
    question: Option<Question>,
    query: String,
    slow: bool,
    /// The search field has to get the focus.
    fresh: bool,
    leftovers: u64,
}

impl Main {
    pub fn new(back: Arc<dyn Back>, instance: Option<SingleInstance>) -> Main {
        let about = back.about();
        let systems = logic::everything(&about);
        let marks = systems.iter().flat_map(|s| [44, 52, 84].map(|size| Some(((s.id.clone(), size), mark(&s.icon.as_ref()?.path, size)?)))).flatten().collect();
        let (sender, letters) = mpsc::channel();
        let post = Post { letters: sender, waker: Arc::default() };
        let (look, asked) = mpsc::channel();
        watch(back.clone(), post.clone(), asked);
        Main {
            back, post, letters, look, instance, started: false, about, systems, marks, machines: None, asked: HashMap::new(), pictures: HashMap::new(),
            screen: Screen::Home, question: None, query: String::new(), slow: false, fresh: true, leftovers: 0,
        }
    }

    fn machines(&self) -> &[Shown] {
        self.machines.as_deref().unwrap_or_default()
    }

    fn go(&mut self, screen: Screen) {
        self.leave();
        self.fresh = matches!(screen, Screen::Pick);
        if matches!(screen, Screen::Settings) {
            self.count();
        }
        self.screen = screen;
    }

    /// Microsoft's page has no use without the screen that waits for its link.
    fn leave(&mut self) {
        if let Screen::Create(c) = &mut self.screen
            && std::mem::take(&mut c.waiting)
        {
            let back = self.back.clone();
            std::thread::spawn(move || back.close_windows_page());
        }
    }

    fn ask(&mut self, text: impl Into<String>, yes: &str, act: impl FnOnce(&mut Main) + 'static) {
        self.question = Some(Question { text: text.into(), yes: Some((yes.into(), Box::new(act))) });
    }

    fn say(&mut self, text: impl Into<String>) {
        self.question = Some(Question { text: text.into(), yes: None });
    }

    fn fail(&mut self, e: String) {
        if e != "WHPX_OFF" {
            return self.say(e);
        }
        self.ask(format!("{WHPX_OFF} Kennel can turn it on. Windows asks for your permission, and you need to restart the computer once."), "Turn it on", |main| {
            main.act(|b| b.enable_whpx(), |main, _| main.say("Restart the computer, then start the machine again."));
        });
    }

    /// Works on a thread of its own. `done` gets the answer in the window; an error is None, and shown.
    fn work<T: Send + 'static>(&self, work: impl FnOnce(&dyn Back) -> Res<T> + Send + 'static, done: impl FnOnce(&mut Main, Option<T>) + Send + 'static) {
        let (back, post) = (self.back.clone(), self.post.clone());
        std::thread::spawn(move || {
            let result = work(&*back);
            post.send(move |main| match result {
                Ok(value) => done(main, Some(value)),
                Err(e) => {
                    done(main, None);
                    main.fail(e);
                }
            });
        });
    }

    /// Changes something about the machines. When `done` runs, the window knows how they are now.
    fn act(&self, work: impl FnOnce(&dyn Back) -> Res<()> + Send + 'static, done: impl FnOnce(&mut Main, ()) + Send + 'static) {
        self.work(
            |back| {
                let result = work(back);
                Ok((result, back.machines()))
            },
            |main, all| {
                let Some((result, machines)) = all else { return };
                main.machines = Some(machines);
                match result {
                    Ok(()) => done(main, ()),
                    Err(e) => main.fail(e),
                }
                let _ = main.look.send(());
            },
        );
    }

    fn act_on(&self, id: &str, work: impl FnOnce(&dyn Back, &str) -> Res<()> + Send + 'static) {
        let id = id.to_string();
        self.act(move |b| work(b, &id), |_, _| {});
    }

    fn count(&self) {
        self.work(|b| Ok(b.leftovers()), |main, n| main.leftovers = n.unwrap_or(0));
    }

    /// Opens a disc or disk of the user.
    fn own(&mut self, path: PathBuf) {
        let file = path.clone();
        self.work(
            move |b| b.inspect(&file),
            move |main, contents| {
                let Some(c) = contents else { return };
                let create = main.create_from(path, &c);
                main.go(create);
            },
        );
    }

    fn create_from(&self, path: PathBuf, c: &Contents) -> Screen {
        let mut system = if c.what == "ipsw" {
            logic::macos()
        } else if c.windows {
            logic::windows()
        } else {
            let about = if c.what == "disk" { "A copy is made. Your file stays as it is." } else { "Your own disc." };
            System { legacy: c.legacy, ..logic::plain("own", &logic::file_title(&path.to_string_lossy(), &c.label), about) }
        };
        // The processor it is for; the name of a version is not known.
        system.images = vec![Image { release: String::new(), edition: String::new(), arch: c.arch.unwrap_or(self.about.arch).into(), url: String::new(), size: 0, hash: None }];
        self.create(system, Some(path))
    }

    fn create(&self, system: System, file: Option<PathBuf>) -> Screen {
        let (cpus, memory, disk) = logic::defaults(&self.about, &system);
        let mut list = logic::versions(&system, self.about.arch);
        if file.is_some() {
            list = system.images.clone();
        }
        let taken: Vec<&str> = self.machines().iter().map(|m| m.machine.name.as_str()).collect();
        let name = logic::free_name(&system.name, &taken);
        let image = logic::best(&list);
        Screen::Create(Box::new(Create { system, file, list, image, name, user: String::new(), cpus, memory, disk, busy: false, waiting: false }))
    }

    fn edit(&mut self, m: &Machine) {
        self.go(Screen::Edit(Box::new(Edit { id: m.id.clone(), form: form(m), snapshots: Vec::new(), title: String::new(), busy: false })));
        if m.family != Family::Macos {
            self.snapshot("list", String::new());
        }
    }

    fn snapshot(&mut self, action: &'static str, name: String) {
        let Screen::Edit(e) = &mut self.screen else { return };
        e.busy = true;
        let id = e.id.clone();
        let (at, of) = (id.clone(), id);
        self.work(
            move |b| b.snapshot(&at, action, &name),
            move |main, list| {
                let Screen::Edit(e) = &mut main.screen else { return };
                if e.id != of {
                    return;
                }
                e.busy = false;
                if let Some(list) = list {
                    e.snapshots = list;
                    if action == "take" {
                        e.title.clear();
                    }
                }
            },
        );
    }

    /// Makes the machine of the screen. `link` comes from Microsoft's page.
    fn make(&mut self, link: Option<String>) {
        let Screen::Create(c) = &mut self.screen else { return };
        if c.busy {
            return;
        }
        c.busy = true;
        let image = c.list.get(c.image);
        let url = link.or_else(|| image.map(|i| i.url.clone()).filter(|u| !u.is_empty()));
        let wish = Wish {
            name: c.name.clone(), system: c.system.id.clone(), family: c.system.family.unwrap_or(Family::Linux), arch: image.map_or(self.about.arch, |i| &i.arch).into(),
            cpus: c.cpus, memory: c.memory, disk: c.disk, url: if c.file.is_some() { None } else { url }, file: c.file.clone(), user: c.user.clone(),
        };
        let (back, look) = (self.back.clone(), self.look.clone());
        let post = self.post.clone();
        std::thread::spawn(move || {
            let result = back.create(wish);
            let machines = back.machines();
            post.send(move |main| {
                main.machines = Some(machines);
                if let Screen::Create(c) = &mut main.screen {
                    c.busy = false;
                }
                match result {
                    Ok(()) => main.go(Screen::Home),
                    Err(e) => main.fail(e),
                }
            });
            let _ = look.send(());
        });
    }

    /// Opens the page of Microsoft, or brings it to the front.
    fn microsoft(&mut self) {
        let post = self.post.clone();
        let got = move |link: String| {
            post.send(move |main| {
                if let Screen::Create(c) = &mut main.screen
                    && std::mem::take(&mut c.waiting)
                {
                    main.make(Some(link));
                }
            });
        };
        self.work(
            move |b| b.windows_page(Box::new(got)),
            |main, opened| match &mut main.screen {
                Screen::Create(c) if c.system.family == Some(Family::Windows) => c.waiting = opened.is_some(),
                _ => {
                    let back = main.back.clone();
                    std::thread::spawn(move || back.close_windows_page());
                }
            },
        );
    }

    fn open(&self, url: &str) {
        let url = url.to_string();
        self.work(move |b| b.open_link(&url), |_, _| {});
    }

    fn start(&mut self, id: &str) {
        self.asked.remove(id);
        self.act_on(id, |b, id| b.start(id));
        // Starting takes a moment; the button should tell so.
        let look = self.look.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            look.send(())
        });
    }

    fn receive(&mut self) {
        while let Ok(done) = self.letters.try_recv() {
            done(self);
        }
    }

    // ---- Screens ----

    fn home(&mut self, ui: &mut Ui<'_>, width: f32) {
        ui.row().w_fill().pb(28).justify_between().children(|ui| {
            title(ui, "Your machines");
            let new = ui.button("New machine");
            if new.when(self.machines().is_empty(), |b| b.primary()).clicked() {
                self.go(Screen::Pick);
            }
        });
        // As many houses side by side as fit; the picture in them has the shape of a screen.
        let columns = ((width + 26.0) / (310.0 + 26.0)).floor().max(1.0);
        let one = (width - 26.0 * (columns - 1.0)) / columns;
        let machines = self.machines.clone().unwrap_or_default();
        ui.grid_cols(columns as u32).w_fill().gap(28).items_start().children(|ui| {
            for m in &machines {
                ui.key(&m.machine.id, |ui| self.house(ui, m, one.min(width)));
            }
        });
    }

    fn house(&mut self, ui: &mut Ui<'_>, m: &Shown, width: f32) {
        let system = self.systems.iter().find(|s| s.id == m.machine.system).cloned();
        let roof = Color::hex(paint(system.as_ref()));
        let (id, name, running) = (&m.machine.id, &m.machine.name, m.state == "running");
        let (room_width, room_height) = (width - 24.0, (width - 24.0) * 0.625);
        ui.column().w_fill().children(|ui| {
            ui.canvas(Sizing::FILL, 40).pointer_events_none().paint(|p| {
                let (w, h) = p.size();
                let mut path = Path::new();
                path.move_to(w / 2.0, 0.0).line_to(w, h).line_to(0.0, h).close();
                p.fill_path(&path, FillRule::NonZero, roof);
            });
            ui.column().w_fill().px(12).children(|ui| {
                ui.column().w_fill().h(room_height).bg(WALL).text_color(Color::hex(0xffffff)).center().children(|ui| {
                    if m.state == "setup" {
                        return self.setup(ui, m);
                    }
                    match self.picture(ui, id, running) {
                        Some(picture) => {
                            ui.image(&picture).size(room_width, room_height).alt(format_args!("Screen of {name}"));
                        }
                        None => self.mark(ui, system.as_ref(), name, 52, Color::hex(0xffffff)),
                    }
                });
                self.foot(ui, m);
            });
        });
    }

    fn setup(&mut self, ui: &mut Ui<'_>, m: &Shown) {
        ui.column().fill().p(18).gap(10).justify_center().children(|ui| match &m.job {
            Some(job) if job.error.as_deref() == Some("WHPX_OFF") => {
                ui.text(WHPX_OFF);
                if ui.button("Turn it on").self_start().clicked() {
                    self.fail("WHPX_OFF".into());
                }
            }
            Some(job) if job.error.is_some() => {
                ui.scroll().w_fill().max_h(130).children(|ui| {
                    ui.text(job.error.as_deref().unwrap_or("")).selectable();
                });
            }
            Some(job) => {
                let part = (job.total > 0).then(|| (job.done as f64 / job.total as f64).min(1.0));
                ui.text(&job.step);
                ui.with_theme(theme(true).with_accent(LAMP), |ui| drop(ui.progress(part).aria_label(&job.step)));
                let numbers = if job.done > 0 && job.step.starts_with("Down") {
                    let of = if job.total > 0 { format!(" of {}", bytes(job.total)) } else { String::new() };
                    bytes(job.done) + &of
                } else {
                    part.map_or(String::new(), |p| format!("{:.0}%", p * 100.0))
                };
                ui.text(numbers).text_color(Color::hex(0xcdd4dc));
            }
            None => {
                ui.text("Setup stopped halfway. It goes on where it was.");
            }
        });
    }

    fn foot(&mut self, ui: &mut Ui<'_>, m: &Shown) {
        let t = ui.theme();
        let (id, name, running) = (&m.machine.id, &m.machine.name, m.state == "running");
        let since = if running { self.asked.get(id).map(Instant::elapsed) } else { None };
        let closing = since.is_some_and(|s| s < PATIENCE);
        if let Some(s) = since.filter(|_| closing) {
            ui.request_repaint_after(PATIENCE - s);
        }
        let failed = m.job.as_ref().map(|j| j.error.is_some());
        let state = match (m.state, failed) {
            ("running", _) => "On",
            ("starting", _) => "Starting",
            ("setup", Some(true)) => "Needs attention",
            ("setup", Some(false)) => "Getting ready",
            ("setup", None) => "Not ready yet",
            _ => "Off",
        };
        ui.column().w_fill().p(14).gap(12).bg(t.surface).rounded_b(14).children(|ui| {
            ui.row().w_fill().gap(10).children(|ui| {
                ui.heading(name).text_size(17).font_weight(STRONG).truncate().w_fill();
                ui.canvas(18, 18).pointer_events_none().paint(|p| {
                    if running {
                        p.rounded(Rect::new(0.0, 0.0, 18.0, 18.0), 9.0, LAMP.alpha(0.28));
                    }
                    let lamp = if running { LAMP } else { t.border };
                    p.rounded(Rect::new(4.0, 4.0, 10.0, 10.0), 5.0, lamp);
                });
                ui.text(state).muted().ml(-6);
            });
            ui.row().w_fill().children(|ui| {
                match m.state {
                    "running" => {
                        let shut = ui.button(if closing { "Shutting down" } else { "Shut down" }).primary();
                        if shut.disabled(closing).clicked() {
                            self.asked.insert(id.clone(), Instant::now());
                            self.act_on(id, |b, id| b.power(id, "shutdown"));
                        }
                        if ui.button("Force off").ghost().clicked() {
                            let id = id.clone();
                            self.ask(format!("Turn {name} off right now? Work that is not saved inside it is lost."), "Force off", move |main| main.act_on(&id, |b, id| b.power(id, "off")));
                        }
                    }
                    "setup" if failed == Some(false) => {
                        if ui.button("Pause").clicked() {
                            self.act_on(id, |b, id| b.cancel(id));
                        }
                    }
                    "setup" => {
                        if ui.button(if failed.is_some() { "Try again" } else { "Continue" }).primary().clicked() {
                            self.act_on(id, |b, id| b.resume(id));
                        }
                        if ui.button("Delete").ghost().clicked() {
                            let id = id.clone();
                            self.ask(format!("Move {name} to the bin?"), "Move to bin", move |main| main.act_on(&id, |b, id| b.delete(id)));
                        }
                    }
                    _ => {
                        if ui.button("Start").primary().disabled(m.state == "starting").clicked() {
                            self.start(id);
                        }
                    }
                }
                if m.state != "setup" {
                    ui.spacer();
                    if ui.button("Settings").ghost().clicked() {
                        self.edit(&m.machine);
                    }
                }
            });
            if since.is_some_and(|s| s >= PATIENCE) {
                small(ui, "It is still on. Look in its window: it may be asking you something.");
            }
        });
    }

    /// The last picture of a screen, and a new one every five seconds while somebody looks.
    fn picture(&mut self, ui: &mut Ui<'_>, id: &str, running: bool) -> Option<Bitmap> {
        const PAUSE: Duration = Duration::from_secs(5);
        let old = self.pictures.get(id);
        let due = running && ui.window_focused() && old.is_some_and(|p| p.looked.elapsed() >= PAUSE);
        if old.is_none_or(|p| !p.looking && (due || p.running != running)) {
            let bitmap = old.and_then(|p| p.bitmap.clone());
            self.pictures.insert(id.into(), Picture { bitmap, running, looked: Instant::now(), looking: true });
            let (back, post, id) = (self.back.clone(), self.post.clone(), id.to_string());
            std::thread::spawn(move || {
                let fresh = back.preview(&id).ok().and_then(|png| framed(&png, running));
                post.send(move |main| {
                    if let Some(p) = main.pictures.get_mut(&id) {
                        p.looking = false;
                        // No picture yet or a screen that is just switching: the old one stays.
                        p.bitmap = fresh.or(p.bitmap.take());
                    }
                });
            });
        }
        if running && ui.window_focused() {
            ui.request_repaint_after(PAUSE);
        }
        self.pictures.get(id)?.bitmap.clone()
    }

    fn mark(&self, ui: &mut Ui<'_>, system: Option<&System>, name: &str, size: u32, color: Color) {
        match system.and_then(|s| self.marks.get(&(s.id.clone(), size))) {
            Some(path) => {
                ui.canvas(size, size).pointer_events_none().paint(|p| p.fill_path(path, FillRule::NonZero, color));
            }
            None => {
                ui.text(logic::letters(name)).text_size(size as f32 * 0.8).line_height(size).font_bold().text_color(color);
            }
        }
    }

    fn pick(&mut self, ui: &mut Ui<'_>, width: f32) {
        let arch = self.about.arch;
        let found: Vec<System> = self.systems.iter().filter(|s| logic::matches(s, &self.query) && logic::possible(s, arch)).cloned().collect();
        let shown: Vec<&System> = found.iter().filter(|s| self.slow || native(s, arch)).collect();
        let hidden = found.len() - shown.len();
        title(ui, "What do you want to run?");
        ui.row().w_fill().py(16).gap(10).children(|ui| {
            let search = ui.text_input(&mut self.query).placeholder(format_args!("Search {} systems", found.len())).icon(IconName::Search).clearable();
            let search = search.aria_label("Search systems").response();
            if std::mem::take(&mut self.fresh) {
                ui.focus(&search);
            }
            if ui.button("Use my own file").clicked() {
                choose_file(ui);
            }
        });
        let columns = ((width + 14.0) / (172.0 + 14.0)).floor().max(1.0);
        let height = (width - 14.0 * (columns - 1.0)) / columns / 1.12;
        let mut picked = None;
        ui.grid_cols(columns as u32).w_fill().gap(14).children(|ui| {
            for &s in &shown {
                if ui.key(&s.id, |ui| self.card(ui, s, height)) {
                    picked = Some(s.clone());
                }
            }
        });
        if let Some(system) = picked {
            return self.go(self.create(system, None));
        }
        if hidden > 0 {
            ui.row().w_fill().pt(16).gap(18).children(|ui| {
                let are = if hidden == 1 { "is" } else { "are" };
                ui.text(format!("{hidden} more {are} made for Intel and AMD processors. They work on this Mac too, but slowly.")).muted().w_fill();
                if ui.button("Show them").clicked() {
                    self.slow = true;
                }
            });
        } else if shown.is_empty() {
            ui.text(format!("Nothing here is called \"{}\". If you have its .iso file, choose \"Use my own file\".", self.query)).muted();
        }
    }

    /// A system to choose. The whole card is one button.
    fn card(&self, ui: &mut Ui<'_>, s: &System, height: f32) -> bool {
        let (t, slow) = (ui.theme(), !native(s, self.about.arch));
        let back = paint(Some(s));
        let front = Color::hex(ink(back));
        let name = if slow { format!("{} Slow here", s.name) } else { s.name.clone() };
        let style = Style::column().w_fill().h(height).p(18).justify_between().rounded(14).bg(Color::hex(back));
        let (hit, card) = ui.container(style).hover(|s| s.ring(3, t.foreground)).children_with_response(|ui| {
            let hit = ui.column().absolute().inset(0).children(|ui| ui.canvas(Sizing::FILL, Sizing::FILL).keys(&[Key::Enter, Key::Space]).rounded(14).aria_role(Role::Button).aria_label(&name).paint(|_| {}));
            self.mark(ui, Some(s), &s.name, 44, front);
            ui.column().gap(3).children(|ui| {
                ui.text(&s.name).text_size(19).line_height(23).font_weight(STRONG).text_color(front);
                if slow {
                    ui.text("Slow here").text_size(13).text_color(front);
                }
            });
            hit
        });
        hit.clicked() || card.clicked() || [Key::Enter, Key::Space].iter().any(|k| ui.key_pressed_on(&hit, *k))
    }

    fn preferences(&mut self, ui: &mut Ui<'_>) {
        ui.column().w_fill().max_w(560).self_center().gap(34).children(|ui| {
            title(ui, "Preferences");
            ui.column().w_fill().gap(8).children(|ui| {
                heading(ui, "Folder for machines");
                ui.text(self.about.folder.display()).selectable();
                ui.text("Another folder starts empty. Machines you already have stay in the old one and come back when you choose it again.").muted();
                if ui.button("Choose another folder").self_start().clicked() {
                    ui.show_file_dialog("folder", FileDialog::open_folder().directory(&self.about.folder));
                }
            });
            ui.column().w_fill().gap(8).children(|ui| {
                heading(ui, "Old downloads");
                let old = self.leftovers;
                ui.text(if old > 0 { format!("{} of discs that no machine uses.", bytes(old)) } else { "There are no discs without a machine.".into() }).muted();
                if ui.button("Move to bin").disabled(old == 0).self_start().clicked() {
                    self.act(|b| b.clear_downloads(), |main, _| main.count());
                }
            });
            ui.column().w_fill().gap(8).children(|ui| {
                heading(ui, "About");
                ui.text(concat!("Kennel ", env!("CARGO_PKG_VERSION"), ". Machines run in QEMU, a separate program under the GNU GPL.")).muted();
                if ui.button("Source code and licences").self_start().clicked() {
                    self.open("https://github.com/Gitguy268/kennel");
                }
            });
        });
        if let Some(folder) = ui.file_dialog_result("folder").and_then(|p| p.first()).cloned() {
            let new = folder.clone();
            self.act(move |b| b.set_folder(new), move |main, _| main.about.folder = folder);
        }
    }

    fn creating(&mut self, ui: &mut Ui<'_>, c: &mut Create, width: f32) {
        let sign = Color::hex(paint(Some(&c.system)));
        let mark = Color::hex(ink(paint(Some(&c.system))));
        if width < 696.0 {
            ui.column().w_fill().gap(24).children(|ui| {
                ui.column().w_fill().h(130).center().rounded(22).bg(sign).children(|ui| self.mark(ui, Some(&c.system), &c.system.name, 84, mark));
                self.create_form(ui, c);
            });
        } else {
            ui.row().w_fill().gap(48).items_start().children(|ui| {
                let side = ((width - 48.0) * 0.36).clamp(180.0, 300.0);
                ui.column().size(side, side).center().rounded(22).bg(sign).children(|ui| self.mark(ui, Some(&c.system), &c.system.name, 84, mark));
                self.create_form(ui, c);
            });
        }
    }

    fn create_form(&mut self, ui: &mut Ui<'_>, c: &mut Create) {
        let own = self.about.arch;
        let family = c.system.family.unwrap_or(Family::Linux);
        let from_microsoft = family == Family::Windows && c.file.is_none();
        ui.column().w_fill().max_w(520).gap(20).children(|ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                title(ui, &c.system.name);
                ui.text(&c.system.about).muted();
                if !c.system.site.is_empty() && ui.button("Website").link().self_start().clicked() {
                    self.open(&c.system.site);
                }
            });
            if c.file.is_none() && c.list.len() > 1 {
                let names: Vec<(usize, String)> = c.list.iter().enumerate().map(|(n, i)| (n, logic::version_name(i, own))).collect();
                ui.field("Version").children(|ui| {
                    ui.select(&mut c.image, &names).w_fill();
                });
            }
            let mut enter = false;
            if family != Family::Linux {
                ui.field(format_args!("Your name in {}", c.system.name)).children(|ui| enter |= ui.text_input(&mut c.user).max_length(20).placeholder("User").submitted());
            }
            let image = c.list.get(c.image);
            let arch = image.map_or(own, |i| &i.arch);
            if arch != own {
                let kind = if arch == "x64" { "Intel and AMD" } else { "Arm" };
                ui.text(format!("This system is made for {kind} processors. Kennel imitates one, which is many times slower."));
            }
            if from_microsoft {
                ui.text("Microsoft's own page opens. Choose Windows 11 and your language there, and press the download button. Kennel takes over from there.");
            }
            match family {
                Family::Windows => drop(ui.text("The account gets no password. You need your own Windows licence; without one Windows runs, but asks you to activate it. Setup skips the check for a TPM chip.").muted()),
                Family::Macos => drop(ui.text("Experimental: the full installation has not been tested yet. The download is about 26 GB. The password of the account is \"kennel\".").muted()),
                Family::Linux => {}
            }
            if c.file.is_none() && image.is_some_and(|i| i.hash.is_none()) {
                ui.text("The makers publish no strong checksum for this download, so Kennel can't check that it arrived unchanged.").muted();
            }
            let size = image.map_or(0, |i| i.size);
            ui.collapsible("Change settings").children(|ui| {
                ui.column().w_fill().py(12).gap(18).children(|ui| {
                    ui.field("Name").children(|ui| enter |= ui.text_input(&mut c.name).max_length(60).submitted());
                    let least = c.system.disk.unwrap_or(0).max(8);
                    sizes(ui, &self.about, &mut c.cpus, &mut c.memory, Some((&mut c.disk, least)));
                });
            });
            ui.flow().w_fill().gap(10).items_center().children(|ui| {
                let name = match (from_microsoft, c.waiting) {
                    (false, _) => "Create",
                    (true, false) => "Get it from Microsoft",
                    (true, true) => "Open the page again",
                };
                let ready = !c.busy && !c.name.trim().is_empty();
                let pressed = ui.button(name).primary().large().disabled(!ready).clicked() || (enter && ready);
                if pressed && from_microsoft {
                    self.microsoft();
                } else if pressed {
                    // The screen is not in `self` while it is drawn.
                    self.post.send(|main| main.make(None));
                }
                if from_microsoft && ui.button("Use an .iso I have").clicked() {
                    choose_file(ui);
                }
                if c.file.is_none() && size > 0 {
                    ui.text(format!("{} to download", bytes(size))).muted();
                }
            });
        });
    }

    fn editing(&mut self, ui: &mut Ui<'_>, e: &mut Edit, m: &Shown) {
        let (machine, name) = (&m.machine, &m.machine.name);
        let (on, mac) = (m.state != "off", machine.family == Family::Macos);
        ui.column().w_fill().max_w(560).self_center().gap(30).children(|ui| {
            ui.column().w_fill().gap(6).children(|ui| {
                title(ui, name);
                let login = self.systems.iter().find(|s| s.id == machine.system).and_then(|s| s.login.as_deref());
                let login = login.map(|l| format!(" The installation disc signs in with {}.", l.replace(':', " and password ").replace(" root and", ", or root and")));
                ui.text(format!("{} on your disk.{}", bytes(m.used), login.unwrap_or_default())).muted();
            });
            if on {
                ui.text("Shut the machine down to change something.");
            }
            ui.column().w_fill().gap(22).disabled(on || e.busy).children(|ui| {
                ui.field("Name").children(|ui| {
                    ui.text_input(&mut e.form.name).max_length(60);
                });
                let disk = (!mac).then_some((&mut e.form.disk, machine.disk));
                sizes(ui, &self.about, &mut e.form.cpus, &mut e.form.memory, disk);
                if !mac {
                    ui.column().w_fill().gap(6).children(|ui| {
                        heading(ui, "Disc drive");
                        ui.text(e.form.disc.as_ref().map_or("Empty".into(), |d| d.display().to_string())).muted();
                        ui.row().gap(10).children(|ui| {
                            if ui.button("Insert a disc").clicked() {
                                ui.show_file_dialog("disc", FileDialog::open_file().filter("Discs", &["iso", "img"]));
                            }
                            if e.form.disc.is_some() && ui.button("Eject").ghost().clicked() {
                                e.form.disc = None;
                            }
                        });
                    });
                }
                if machine.family == Family::Linux {
                    check(ui, &mut e.form.gpu, "Draw with the graphics card", "Turn this off if the picture is wrong.");
                    if self.about.os == "linux" && e.form.gpu {
                        check(ui, &mut e.form.vulkan, "Vulkan", "Experimental.");
                    }
                }
                check(ui, &mut e.form.clipboard, "Share the clipboard", "Copy and paste text between this computer and the machine. Linux needs the program spice-vdagent for it.");
                let changed = e.form != form(machine) && !e.form.name.trim().is_empty();
                if ui.button("Save").primary().disabled(!changed).self_start().clicked() {
                    let change = e.form.clone();
                    self.act_on(&machine.id, |b, id| b.change(id, change));
                }
            });
            if let Some(disc) = ui.file_dialog_result("disc").and_then(|p| p.first()) {
                e.form.disc = Some(disc.clone());
            }
            if !mac {
                self.snapshots(ui, e, name, on);
            }
            ui.separator();
            ui.row().gap(10).children(|ui| {
                if m.state == "running" && ui.button("Restart").clicked() {
                    let id = machine.id.clone();
                    self.ask(format!("Restart {name} right now? Work that is not saved inside it is lost."), "Restart", move |main| main.act_on(&id, |b, id| b.power(id, "restart")));
                }
                if ui.button("Delete machine").danger().disabled(on).clicked() {
                    let id = machine.id.clone();
                    self.ask(format!("Move {name} and everything on its disk to the bin?"), "Move to bin", move |main| {
                        main.act(move |b| b.delete(&id), |main, _| main.go(if main.machines().is_empty() { Screen::Pick } else { Screen::Home }));
                    });
                }
            });
        });
    }

    fn snapshots(&mut self, ui: &mut Ui<'_>, e: &mut Edit, machine: &str, on: bool) {
        ui.column().w_fill().gap(12).children(|ui| {
            heading(ui, "Snapshots");
            ui.text("A snapshot remembers the whole disk, so you can go back to it later.").muted();
            ui.column().w_fill().gap(12).disabled(on || e.busy).children(|ui| {
                for s in &e.snapshots {
                    ui.key(&s.name, |ui| {
                        ui.row().w_fill().gap(8).children(|ui| {
                            ui.column().w_fill().children(|ui| {
                                ui.text(&s.name).font_weight(STRONG);
                                let date = chrono::DateTime::from_timestamp(s.date, 0).unwrap_or_default().with_timezone(&chrono::Local);
                                small(ui, &date.format("%-d %b %Y, %H:%M").to_string());
                            });
                            let name = s.name.clone();
                            if ui.button("Go back").clicked() {
                                self.ask(format!("Go back to \"{name}\"? Everything that changed in {machine} since then is lost."), "Go back", |main| main.snapshot("restore", name));
                            } else if ui.button("Delete").ghost().clicked() {
                                self.ask(format!("Delete the snapshot \"{name}\"? The machine itself stays as it is."), "Delete", |main| main.snapshot("delete", name));
                            }
                        });
                    });
                }
                ui.row().w_fill().gap(10).children(|ui| {
                    let input = ui.text_input(&mut e.title).max_length(60).placeholder("Name, for example: before the update");
                    let enter = input.aria_label("Name of the new snapshot").submitted();
                    let ready = !e.title.trim().is_empty();
                    if ui.button("Take snapshot").disabled(!ready).clicked() || (enter && ready) {
                        let title = e.title.clone();
                        self.post.send(|main| main.snapshot("take", title));
                    }
                });
            });
        });
    }

    fn header(&mut self, ui: &mut Ui<'_>) {
        let bar = ui.title_bar_insets();
        let (home, pick) = (matches!(self.screen, Screen::Home), matches!(self.screen, Screen::Pick));
        ui.row().w_fill().h(56).pl(bar.left.max(20.0)).pr(bar.right.max(20.0)).drag_window().children(|ui| {
            if !home && !self.machines().is_empty() {
                if ui.button("Back to machines").ghost().clicked() {
                    self.go(Screen::Home);
                }
            } else if !home && !pick && ui.button("Back").ghost().clicked() {
                self.go(Screen::Pick);
            }
            ui.spacer();
            if (home || pick) && ui.button("Preferences").ghost().clicked() {
                self.go(Screen::Settings);
            }
        });
    }

    fn dialog(&mut self, ui: &mut Ui<'_>) {
        let Some(q) = &self.question else { return };
        if !ui.is_dialog_open("question") {
            ui.open_dialog("question");
        }
        let mut answer = None;
        ui.dialog("question").children(|ui| {
            ui.scroll().w_fill().max_h(300).children(|ui| {
                ui.text(&q.text).selectable();
            });
            ui.row().w_fill().pt(16).gap(8).justify_end().children(|ui| match &q.yes {
                None => {
                    if ui.button("OK").primary().clicked() {
                        answer = Some(false);
                    }
                }
                Some((yes, _)) => {
                    let cancel = ui.button("Cancel").response();
                    ui.focus_on_open(&cancel);
                    if cancel.clicked() {
                        answer = Some(false);
                    }
                    if ui.button(yes).primary().clicked() {
                        answer = Some(true);
                    }
                }
            });
        });
        if ui.dialog_dismissed("question") {
            answer = Some(false);
        }
        let Some(yes) = answer else { return };
        ui.close_dialog("question");
        if let Some((_, act)) = self.question.take().and_then(|q| q.yes)
            && yes
        {
            act(self);
        }
    }
}

impl App for Main {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.receive();
        if cfg!(target_os = "macos")
            && let Some(m) = ui.monitors().iter().find(|m| m.primary)
        {
            self.back.sharp(m.scale > 1.5);
        }
        let dropped = ui.dropped_files().first().map(PathBuf::from);
        let window = ui.window_size().0;
        let side = ((window - 1040.0) / 2.0).max(32.0);
        ui.column().fill().children(|ui| {
            self.header(ui);
            // Nothing for the blink before the first answer.
            if self.machines.is_none() {
                return;
            }
            let width = window - side * 2.0;
            // The screen steps out of `self` while it is drawn. One that was chosen meanwhile stays.
            let mut screen = std::mem::replace(&mut self.screen, Screen::Home);
            let place = match &screen {
                Screen::Home => 0,
                Screen::Pick => 1,
                Screen::Settings => 2,
                Screen::Create(_) => 3,
                Screen::Edit(_) => 4,
            };
            let mut gone = false;
            ui.key(place, |ui| {
                ui.scroll().fill().px(side).pt(12).pb(48).children(|ui| match &mut screen {
                    Screen::Home => self.home(ui, width),
                    Screen::Pick => self.pick(ui, width),
                    Screen::Settings => self.preferences(ui),
                    Screen::Create(c) => self.creating(ui, c, width),
                    Screen::Edit(e) => match self.machines().iter().find(|m| m.machine.id == e.id).cloned() {
                        Some(m) => self.editing(ui, e, &m),
                        None => gone = true,
                    },
                });
            });
            let moved = !matches!(self.screen, Screen::Home) || gone;
            if !moved {
                self.screen = screen;
            }
        });
        if let Some(path) = ui.file_dialog_result("own").and_then(|p| p.first()).cloned().or(dropped) {
            self.own(path);
        }
        self.dialog(ui);
        if ui.files_hovering() {
            let t = ui.theme();
            ui.overlay(Place::Fill).children(|ui| {
                ui.column().fill().p(14).children(|ui| {
                    ui.column().fill().center().rounded(18).bg(t.accent.alpha(0.94)).children(|ui| {
                        ui.text("Drop your disc here").text_size(26).font_weight(STRONG).text_color(t.accent_foreground);
                    });
                });
            });
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if !self.started {
            self.started = true;
            let _ = self.post.waker.set(app.waker());
            if let Some(instance) = &self.instance {
                instance.wake_with(app.waker());
            }
        }
        for again in self.instance.iter().flat_map(|i| i.activations()) {
            app.focus_window_with_token(Window::MAIN, again.activation_token());
        }
        if app.windows().is_empty() {
            app.quit();
        }
    }
}

/// Looks at the machines again and again, faster while something is going on.
fn watch(back: Arc<dyn Back>, post: Post, asked: Receiver<()>) {
    std::thread::spawn(move || {
        let mut first = true;
        let mut before = String::new();
        loop {
            let machines = back.machines();
            let busy = machines.iter().any(|m| m.state == "setup" || m.state == "starting");
            // The window only has to draw when something is different.
            let now = format!("{:?}", machines.iter().map(|m| (&m.machine, m.state, m.used, m.job.as_ref().map(|j| (&j.step, j.done, j.total, &j.error)))).collect::<Vec<_>>());
            let start = std::mem::take(&mut first);
            if now != before
                && !post.send(move |main| {
                    if start && machines.is_empty() {
                        main.go(Screen::Pick);
                    }
                    main.machines = Some(machines);
                })
            {
                return;
            }
            before = now;
            match asked.recv_timeout(Duration::from_millis(if busy { 700 } else { 2000 })) {
                // An action already showed how the machines are, so compare with nothing.
                Ok(()) => before.clear(),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

fn form(m: &Machine) -> Change {
    Change { name: m.name.clone(), cpus: m.cpus, memory: m.memory, disk: m.disk, disc: m.disc.clone(), gpu: m.gpu, vulkan: m.vulkan, clipboard: m.clipboard }
}

fn choose_file(ui: &mut Ui<'_>) {
    let discs = ["iso", "img", "ipsw", "qcow2", "vmdk", "vdi", "vhd", "vhdx"];
    ui.show_file_dialog("own", FileDialog::open_file().filter("Discs and disks", &discs).filter("All files", &["*"]));
}

fn paint(system: Option<&System>) -> u32 {
    system.and_then(|s| s.icon.as_ref()).map_or(0x59636f, |i| colour(&i.colour))
}

/// A mark from the list of systems, drawn in a square of 24, as a square of `size`.
fn mark(path: &str, size: u32) -> Option<Path> {
    use kurbo::PathEl::*;
    let mut out = Path::new();
    for part in kurbo::BezPath::from_svg(path).ok()? {
        let f = |p: kurbo::Point| (p.x as f32 * size as f32 / 24.0, p.y as f32 * size as f32 / 24.0);
        match part {
            MoveTo(p) => out.move_to(f(p).0, f(p).1),
            LineTo(p) => out.line_to(f(p).0, f(p).1),
            QuadTo(a, p) => out.quad_to(f(a).0, f(a).1, f(p).0, f(p).1),
            CurveTo(a, b, p) => out.cubic_to(f(a).0, f(a).1, f(b).0, f(b).1, f(p).0, f(p).1),
            ClosePath => out.close(),
        };
    }
    Some(out)
}

/// The top of a screen in the shape of the window of a house: 16 by 10. Dark when the machine is off.
fn framed(png: &[u8], running: bool) -> Option<Bitmap> {
    let whole = Bitmap::from_png(png).ok()?;
    let (w, h) = whole.size();
    let (width, height) = if w * 10 > h * 16 { (h * 16 / 10, h) } else { (w, w * 10 / 16) };
    if width == 0 || height == 0 {
        return None;
    }
    let left = ((w - width) / 2 * 4) as usize;
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for row in whole.rgba().chunks_exact(w as usize * 4).take(height as usize) {
        out.extend_from_slice(&row[left..left + width as usize * 4]);
    }
    if !running {
        for p in out.as_chunks_mut::<4>().0 {
            let grey = (p[0] as f32 * 0.2126 + p[1] as f32 * 0.7152 + p[2] as f32 * 0.0722) * 0.45;
            p[..3].fill(grey as u8);
        }
    }
    Bitmap::from_rgba(width, height, out)
}

fn title(ui: &mut Ui<'_>, text: &str) {
    ui.title(text).text_size(30).line_height(35).font_weight(STRONG).letter_spacing(-0.6);
}

fn heading(ui: &mut Ui<'_>, text: &str) {
    ui.heading(text).text_size(17).font_weight(STRONG);
}

fn small(ui: &mut Ui<'_>, text: &str) {
    ui.text(text).text_size(13).muted();
}

fn check(ui: &mut Ui<'_>, value: &mut bool, name: &str, about: &str) {
    ui.column().w_fill().children(|ui| {
        ui.checkbox(value, name).aria_description(about);
        ui.column().pl(28).children(|ui| small(ui, about));
    });
}

/// Memory, processors and disk of a machine. `disk` comes with the least it can be.
fn sizes(ui: &mut Ui<'_>, about: &About, cpus: &mut u32, memory: &mut u32, disk: Option<(&mut u32, u32)>) {
    let row = |ui: &mut Ui<'_>, name: &str, value: String| {
        ui.row().w_fill().justify_between().children(|ui| {
            ui.text(name).font_weight(MEDIUM);
            ui.text(value).font_weight(MEDIUM);
        });
    };
    ui.column().w_fill().gap(4).children(|ui| {
        row(ui, "Memory", memory_name(*memory));
        let most = about.memory / 512 * 512;
        ui.slider(memory, 512..=most.max(1024)).step(512).w_fill().aria_label("Memory");
        if *memory as f64 > about.memory as f64 * 0.6 {
            small(ui, "This leaves little for the rest of your computer.");
        }
    });
    ui.column().w_fill().gap(4).children(|ui| {
        row(ui, "Processors", cpus.to_string());
        ui.slider(cpus, 1..=about.cpus.max(2)).w_fill().aria_label("Processors");
    });
    if let Some((disk, least)) = disk {
        ui.column().w_fill().gap(4).children(|ui| {
            row(ui, "Largest disk size", format!("{disk} GB"));
            let step = if least.is_multiple_of(8) { 8 } else { 1 };
            ui.slider(disk, least..=least.max(512)).step(step).w_fill().aria_label("Largest disk size");
            small(ui, "It only takes the room it really uses.");
        });
    }
}


#[cfg(test)]
mod tests;
