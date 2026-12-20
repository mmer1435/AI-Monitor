//! One message loop and one serial session, with a lazy 800 × 480 preview.
//! Neither mode launches a helper interpreter or executes an application request.
use crate::{
    audit::Audit,
    config::{self, Settings, Store},
    dashboard::{Dashboard, Item, MOCK},
    desktop::{self, Activation},
    model::*,
    monitor::Monitor,
    usb::{
        link::{Link, State, Status as Connection},
        serial,
        view::{Effect, View},
        wire,
    },
    win,
};
use std::{collections::VecDeque, io, path::PathBuf};
mod canvas;
mod check;
mod control;
mod demo;
mod diagnostic;
mod native;
mod runtime_log;
mod screen;
mod settings;
mod shell;
mod tray;
use canvas::*;
pub use check::self_check;
pub use native::launch;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Home,
    Detail(Key),
    Exited(usize, u64),
    Queue,
    Request(Item),
    Settings,
    Display,
    Time,
    Apps,
    Alerts,
    Sleep,
    Usb,
    Privacy,
    About,
    Sort,
    Individual(usize),
    Reset,
    Hardware,
    Test,
    Solid(usize),
    Touch,
    Fonts,
    Fps,
}
impl Page {
    fn parent(&self) -> Self {
        use Page::*;
        match self {
            Display | Time | Apps | Alerts | Sleep | Usb | Privacy | About => Settings,
            Individual(_) | Sort => Apps,
            Reset | Hardware => About,
            Test | Solid(_) | Fonts | Fps | Touch => Hardware,
            Request(_) => Queue,
            _ => Home,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
enum Overlay {
    #[default]
    None,
    Device,
    Quick,
    Ports(usize),
    Diagnostic,
    Pick,
    Editor(Key, bool),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flag {
    AutoConnect,
    Reconnect,
    Startup,
    Background,
    Pulse,
    Anim,
    Rotate,
    H24,
    Sec,
    Zone,
    Awake,
    Attention,
    Clock,
    Lock,
    Wake,
    Reminder,
    Danger,
    Failure,
    Done,
    Auto,
    Sound,
    WakeAlert,
    Title,
    Content,
    Paths,
    Explain,
    Watch(usize),
    Option(usize, usize),
}
impl Flag {
    fn slot(self, c: &mut Settings) -> Option<&mut bool> {
        use Flag::*;
        Some(match self {
            AutoConnect => &mut c.auto_connect,
            Reconnect => &mut c.reconnect,
            Startup => return None,
            Background => &mut c.background,
            Pulse => &mut c.pulse,
            Anim => &mut c.anim,
            Rotate => &mut c.rotate,
            H24 => &mut c.h24,
            Sec => &mut c.sec,
            Zone => &mut c.zone,
            Awake => &mut c.awake,
            Attention => &mut c.attention,
            Clock => &mut c.clock,
            Lock => &mut c.lock,
            Wake => &mut c.wake,
            Reminder => &mut c.reminder,
            Danger => &mut c.danger,
            Failure => &mut c.failure,
            Done => &mut c.done,
            Auto => &mut c.auto,
            Sound => &mut c.sound,
            WakeAlert => &mut c.wakealert,
            Title => &mut c.title,
            Content => &mut c.content,
            Paths => &mut c.paths,
            Explain => &mut c.explain,
            Watch(i) => &mut c.watch[i],
            Option(i, k) => &mut c.options[i][k],
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Change {
    Flag(Flag),
    Sleep(usize),
    Privacy(usize),
    Repeat(usize),
    Font(u8),
    Bright(i32),
    Order(usize, usize),
    DefaultOrder,
    Reset,
    Port(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Cmd {
    None,
    Full,
    Lite,
    Device,
    Quick,
    SaveQuick,
    Ports(usize),
    Refresh,
    Connect,
    Change(Change),
    Cancel,
    Panel,
    Top,
    Scale(u32),
    Tab(usize),
    Mode(bool),
    Choose(usize),
    Active(usize),
    Pick,
    Status(Status),
    Count(bool),
    Edit(bool),
    Apply,
    ResetDemo,
    Scene(usize),
    Cycle,
    DeviceSim(usize),
    Page(Page),
    Back,
    Next(Key),
    Open(Key),
    Request(Item),
    NextRequest(Item),
    NextQueue,
    Focus(Key),
    Decide(Item, i32),
    Jump(usize),
    Test,
    Trace,
    Audit,
    Pause,
    Force,
    Export,
    Record,
    AuditPage,
    Exit,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Supply {
    On,
    Off,
    Boot(u64),
}
struct Full {
    page: Page,
    tab: usize,
    which: usize,
    scroll: usize,
    queue: usize,
    opened: Option<u64>,
    panel: bool,
    top: bool,
    scale: u32,
    supply: Supply,
    off_at: u64,
    fake_screen: Option<bool>,
    fake_lock: bool,
    cycle: Option<(usize, u64)>,
    expire: Option<(Key, u64)>,
    check: Option<[bool; 5]>,
    trail: VecDeque<(i32, i32)>,
    fps: f64,
    frames: u32,
    since: u64,
    audit: Option<Box<Audit>>,
    audit_detail: bool,
}
impl Full {
    fn new(tick: u64) -> Self {
        Self {
            page: Page::Home,
            tab: 0,
            which: 0,
            scroll: 0,
            queue: 0,
            opened: None,
            panel: true,
            top: false,
            scale: 100,
            supply: Supply::On,
            off_at: 0,
            fake_screen: None,
            fake_lock: false,
            cycle: None,
            expire: None,
            check: None,
            trail: VecDeque::new(),
            fps: 0.,
            frames: 0,
            since: tick,
            audit: None,
            audit_detail: false,
        }
    }
    fn frame(&mut self, tick: u64) {
        self.frames += 1;
        let span = tick.saturating_sub(self.since);
        if span >= 1000 {
            self.fps = 1000. * self.frames as f64 / span as f64;
            self.since = tick;
            self.frames = 0
        }
    }
    fn local(&self, x: i32, y: i32, rotated: bool) -> (i32, i32) {
        let (x, y) = (x - 22, y - 59);
        if rotated {
            (799 - x, 479 - y)
        } else {
            (x, y)
        }
    }
}
struct Press {
    hit: Hit,
    at: u64,
    epoch: u64,
    point: (i32, i32),
}
struct Host {
    store: Store,
    exe: PathBuf,
    startup: Option<PathBuf>,
    home: PathBuf,
    on_login: bool,
    d: Dashboard,
    link: Option<Link>,
    status: Connection,
    view: View,
    live: Option<Monitor>,
    activation: Option<Activation>,
    ui: Option<Box<Full>>,
    overlay: Overlay,
    quick: Option<Settings>,
    ports: Vec<String>,
    input: Option<String>,
    down: Option<Press>,
    notice: Option<(String, u64)>,
    warning: String,
    host_lock: bool,
    screen_on: bool,
    tray: bool,
    exit: Option<&'static str>,
    next_send: u64,
    next_live: u64,
    next_notify: u64,
    dirty: bool,
    now: i64,
    tick: u64,
}
impl Host {
    fn new(
        store: Store,
        exe: PathBuf,
        startup: Option<PathBuf>,
        home: PathBuf,
        cfg: Settings,
    ) -> Self {
        Self {
            store,
            exe,
            startup,
            home,
            d: Dashboard::new(cfg, 0),
            on_login: false,
            link: None,
            status: Default::default(),
            view: Default::default(),
            live: None,
            activation: None,
            ui: None,
            overlay: Overlay::None,
            quick: None,
            ports: vec![],
            input: None,
            down: None,
            notice: None,
            warning: String::new(),
            host_lock: false,
            screen_on: true,
            tray: false,
            exit: None,
            next_send: 0,
            next_live: 0,
            next_notify: 0,
            dirty: true,
            now: crate::now_ms(),
            tick: 0,
        }
    }
    fn size(&self) -> (i32, i32) {
        match self.ui.as_ref() {
            None => (516, 540),
            Some(f) => (if f.panel { 1144 } else { 844 }, 604),
        }
    }
    fn note(&mut self, s: impl Into<String>) {
        self.notice = Some((s.into(), self.tick + 2600));
        self.dirty = true
    }
    fn header(&self) -> &'static str {
        if self.ui.is_some() {
            "AI Monitor   ·   完整模式"
        } else {
            "AI Monitor   ·   设备连接"
        }
    }
    fn low_limit(&self) -> bool {
        self.d.locked
            || self.d.asleep
            || self.d.cfg.sleep == "永不休眠"
            || !self.d.groups.iter().flatten().any(|j| j.state.active())
    }
    fn allow_activation(&self, key: &Key) -> bool {
        self.d.find(key).is_some_and(|j| self.d.can_focus(j))
            && !self.host_lock
            && self.ui.as_ref().is_none_or(|f| f.supply == Supply::On)
    }
    fn refresh_startup(&mut self) {
        self.on_login = false;
        if let Some(p) = &self.startup {
            match crate::startup::enabled(&self.exe, p) {
                Ok(v) => self.on_login = v,
                Err(_) => self.warning = "自启动项归属未确认，已保留原快捷方式".into(),
            }
        }
    }
    fn scan(&mut self) {
        self.ports = vec![String::new()];
        match serial::ports() {
            Ok(ps) => self.ports.extend(ps.into_iter().map(|p| p.name)),
            Err(_) => self.note("无法枚举串口，请检查驱动"),
        }
        if !self.ports.contains(&self.d.cfg.port) {
            self.ports.push(self.d.cfg.port.clone())
        }
    }
    fn connect(&mut self) {
        self.link.take();
        self.status = Default::default();
        self.transport_changed();
        match Link::connect(&self.d.cfg.port, self.d.cfg.reconnect) {
            Ok(link) => {
                self.status = link.status();
                self.link = Some(link)
            }
            Err(_) => self.warning = "无法启动串口，请检查端口设置".into(),
        }
    }
    fn transport_changed(&mut self) {
        self.view.invalidate();
        self.activation = None;
        self.next_send = 0;
        self.down = None;
        self.dirty = true;
        if self.ui.is_none() {
            self.live = None;
            self.d.reset(false, self.tick);
            self.sync_power()
        }
    }
    fn send_blank(&self) {
        if let Some(link) = &self.link {
            link.publish(self.status.session, serde_json::json!({"locked":true}));
        }
    }
    fn sync_power(&mut self) {
        let on = self.screen_on
            && self
                .ui
                .as_ref()
                .is_none_or(|f| f.fake_screen != Some(false));
        let locked = self.host_lock || self.ui.as_ref().is_some_and(|f| f.fake_lock);
        let screen = (self.d.screen_off == on).then_some(on);
        let lock = (self.d.locked != locked).then_some(locked);
        if lock.is_some() || screen.is_some() {
            self.d.power(screen, lock, self.tick);
            self.dirty = true;
            self.next_send = 0
        }
        if self.d.cfg.sleep == "跟随主屏" && !on {
            self.d.asleep = true
        }
        if locked || self.d.asleep {
            self.down = None;
            self.activation = None;
            self.view.invalidate();
            if locked {
                if self.d.cfg.lock {
                    self.d.asleep = true
                }
                self.send_blank();
                self.live = None;
                if !self.d.demo {
                    self.d.groups = Default::default()
                }
                if let Some(f) = &mut self.ui {
                    f.opened = None;
                    if let Some(a) = &mut f.audit {
                        a.stop_sources()
                    }
                }
                if self.host_lock {
                    self.overlay = Overlay::None;
                    self.input = None;
                    self.quick = None
                }
            }
        }
    }
    fn focus(&mut self, key: Key, target: String) {
        if self.d.demo {
            self.note(format!("模拟跳转 · {}，电脑窗口保持不变", NAMES[key.app]));
            return;
        }
        if !self.allow_activation(&key) || self.activation.is_some() || desktop::session_locked() {
            self.view.notify(target, 6, self.tick);
            self.note(desktop::MESSAGES[6]);
            return;
        }
        let j = self.d.find(&key).unwrap();
        if let Ok(activation) = Activation::begin(j, target.clone(), self.tick) {
            self.activation = Some(activation);
            self.view.notify(target, 0, self.tick)
        } else {
            self.view.notify(target, 5, self.tick);
            self.note(desktop::MESSAGES[5])
        }
    }
    fn sync_state(&mut self) {
        if self.link.is_some() {
            let status = self.link.as_ref().unwrap().status();
            let changed = status.session != self.status.session
                || status.state.connected() != self.status.state.connected();
            if status.state != self.status.state {
                self.dirty = true
            }
            self.status = status;
            if changed {
                self.transport_changed()
            }
            if self.status.state == State::Stopped {
                self.link = None
            }
        }
        let watching = !self.host_lock
            && !self.d.demo
            && !self.d.locked
            && self.d.cfg.watch.contains(&true)
            && (self.ui.is_some() || self.status.state.connected());
        if !watching {
            self.live = None;
            if !self.d.demo {
                self.d.groups = Default::default()
            }
        } else if self.tick >= self.next_live {
            self.next_live = self.tick + 16;
            let main = self
                .live
                .get_or_insert_with(|| Monitor::new(self.home.clone(), self.d.cfg.watch, true));
            main.set_watch(self.d.cfg.watch);
            if main.tick(self.tick) {
                if self.d.groups != main.groups {
                    self.dirty = true;
                    self.next_send = 0
                }
                self.d.set_jobs(main.groups.clone(), self.now);
            }
        }
        let low = self.low_limit();
        if let Some(ui) = &mut self.ui {
            if let Some(a) = &mut ui.audit {
                a.change(
                    self.tick,
                    self.now,
                    self.d.cfg.watch,
                    self.live
                        .as_ref()
                        .filter(|_| !self.d.offline && ui.supply == Supply::On),
                    low,
                )
            }
        }
    }
    fn update(&mut self, tick: u64, now: i64) {
        self.tick = tick;
        self.now = now;
        if self.notice.as_ref().is_some_and(|(_, end)| tick >= *end) {
            self.notice = None;
            self.dirty = true
        }
        self.sync_state();
        self.maintain_page();
        if self.dirty || tick >= self.next_notify {
            self.next_notify = tick + 200;
            let msg = self.d.notify(tick);
            if let Some(note) = msg.message {
                self.note(note)
            }
            if msg.beep {
                unsafe {
                    windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0x40);
                }
            }
            if let Some(item) = msg
                .popup
                .filter(|_| self.down.is_none() && self.overlay == Overlay::None)
            {
                if self.ui.as_ref().is_some_and(|u| u.page == Page::Home) {
                    self.go(Page::Request(item), false)
                }
            }
        }
        let fixed = self.ui.as_ref().and_then(|f| match &f.page {
            Page::Detail(key) => Some(key.app),
            _ => None,
        });
        self.d.rotate(
            tick,
            self.down.is_some()
                || self
                    .ui
                    .as_ref()
                    .is_some_and(|f| matches!(f.page, Page::Request(_))),
            fixed,
        );
        if self.status.state.connected() {
            let events = self.link.as_ref().unwrap().poll(self.status.session);
            for event in events {
                let result =
                    self.view
                        .handle(&mut self.d, &event, tick, now, &self.status.firmware);
                match result {
                    Ok(Effect::Focus(key, target)) => {
                        if self.link.as_ref().is_some_and(|l| {
                            let s = l.status();
                            s.state == State::Ready && s.session == self.status.session
                        }) {
                            self.focus(key, target)
                        }
                    }
                    Ok(_) => {}
                    Err(why) => self.link.as_ref().unwrap().reject(why),
                }
                self.dirty = true;
                self.next_send = 0;
            }
        }
        if let Some(mut act) = self.activation.take() {
            let code = if self.allow_activation(&act.key)
                && self
                    .d
                    .find(&act.key)
                    .is_some_and(|j| j.previous == act.previous)
            {
                act.poll(tick)
            } else {
                6
            };
            if code == 0 {
                self.activation = Some(act)
            } else {
                self.view.notify(act.target, code, tick);
                self.note(desktop::MESSAGES[code as usize]);
                self.next_send = 0
            }
        }
        if tick >= self.next_send && self.status.state.connected() {
            self.next_send = tick + 85;
            let state = self.view.snapshot(&self.d, now, tick);
            self.link
                .as_ref()
                .unwrap()
                .publish(self.status.session, state);
        }
    }
}
