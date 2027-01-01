//! Commands are attached to the actual painted page and the underlying identity.
//! A button that moves, disappears or changes identity cancels the press.
use super::*;
impl Host {
    pub(super) fn press(&mut self, hit: Option<Hit>, x: i32, y: i32) {
        self.down = None;
        if self.host_lock {
            return;
        }
        let Some(hit) = hit else { return };
        self.d.last = self.tick;
        self.down = Some(Press {
            hit,
            at: self.tick,
            epoch: self.d.epoch,
            point: (x, y),
        });
        self.drag(x, y);
        self.dirty = true;
    }
    pub(super) fn drag(&mut self, x: i32, y: i32) {
        let Some(p) = &self.down else { return };
        if !p.hit.inside(x, y) || p.epoch != self.d.epoch {
            self.down = None;
            self.dirty = true;
            return;
        }
        if p.hit.cmd == Cmd::Trace {
            if let Some(ui) = &mut self.ui {
                if ui.trail.len() >= 512 {
                    ui.trail.pop_front();
                }
                ui.trail.push_back(ui.local(x, y, self.d.cfg.rotate));
                self.dirty = true
            }
        }
    }
    pub(super) fn release(&mut self, hit: Option<&Hit>, x: i32, y: i32) {
        let Some(p) = self.down.take() else { return };
        if self.host_lock || Some(&p.hit) != hit || !p.hit.inside(x, y) || p.epoch != self.d.epoch {
            return;
        }
        let moved = (p.point.1 - y).abs();
        if moved >= 26 && matches!(p.hit.cmd, Cmd::Focus(_)) {
            self.wheel(if p.point.1 > y { 1 } else { -1 });
            return;
        }
        self.action(p.hit.cmd, self.tick.saturating_sub(p.at))
    }
    pub(super) fn wheel(&mut self, n: i32) {
        if self.host_lock || self.overlay != Overlay::None {
            return;
        }
        if let Some(ui) = &mut self.ui {
            if let Page::Detail(k) = &ui.page {
                if let Some(j) = self.d.find(k) {
                    ui.scroll = ui
                        .scroll
                        .saturating_add_signed(n as isize)
                        .min(j.steps.len().saturating_sub(5));
                    self.dirty = true;
                }
            }
        }
    }
    fn close_dialog(&mut self) {
        self.overlay = match self.overlay {
            Overlay::Ports(_) | Overlay::Quick if self.ui.is_some() => Overlay::Device,
            _ => Overlay::None,
        };
        self.input = None;
        self.quick = None;
        self.down = None;
    }
    pub(super) fn go(&mut self, page: Page, leave: bool) {
        let Some(ui) = &mut self.ui else { return };
        if let Page::Detail(k) = &ui.page {
            if leave {
                self.d.leave_review(k, ui.opened, self.now);
                self.d.select(k, self.tick);
            }
        }
        ui.opened = None;
        ui.scroll = 0;
        ui.trail.clear();
        if page != Page::Queue {
            ui.queue = 0
        }
        ui.page = page;
        self.down = None;
        self.next_send = 0;
        self.dirty = true
    }
    fn set_source(&mut self, demo: bool) {
        if demo && self.ui.is_none() {
            return;
        }
        if self.d.demo != demo || demo {
            self.send_blank();
            self.d.reset(demo, self.tick);
            self.activation = None;
            self.view.invalidate();
            self.live = None;
            if demo {
                self.d.groups = demo::groups(self.now)
            }
        }
        if let Some(ui) = &mut self.ui {
            ui.supply = Supply::On;
            ui.fake_screen = None;
            ui.fake_lock = false;
            ui.cycle = None;
            ui.expire = None;
            ui.check = None;
            if let Some(a) = &mut ui.audit {
                a.stop_sources()
            }
        }
        self.d.mock_clock = "";
        self.d.offline = false;
        self.d.asleep = false;
        self.d.locked = self.host_lock;
        self.sync_power();
        self.go(Page::Home, false);
        self.d.rotate(self.tick, true, None);
        self.next_live = 0;
    }
    fn commit(&mut self, cfg: Settings) {
        if cfg == self.d.cfg {
            return;
        }
        if self.store.save(&cfg, false).is_err() {
            self.warning = "无法保存设置，请选用可写目录".into();
            self.note(self.warning.clone());
            return;
        }
        let old = std::mem::replace(&mut self.d.cfg, cfg);
        if let Some(l) = self.link.as_ref() {
            l.reconnect(self.d.cfg.reconnect)
        }
        if old.port != self.d.cfg.port && self.link.is_some() {
            self.connect()
        }
        if old.watch != self.d.cfg.watch {
            if let Some(live) = &mut self.live {
                live.set_watch(self.d.cfg.watch)
            }
            if !self.d.demo {
                for (i, g) in self.d.groups.iter_mut().enumerate() {
                    if !self.d.cfg.watch[i] {
                        g.clear()
                    }
                }
            }
            self.next_live = 0;
        }
        if old.sleep != self.d.cfg.sleep {
            self.d.asleep = false;
            self.sync_power()
        }
        if old.privacy != self.d.cfg.privacy
            || old.title != self.d.cfg.title
            || old.paths != self.d.cfg.paths
            || old.content != self.d.cfg.content
            || old.explain != self.d.cfg.explain
            || old.options != self.d.cfg.options
            || old.watch != self.d.cfg.watch
        {
            self.view.invalidate();
            self.send_blank();
            self.d.invalidate();
            self.activation = None;
            if let Some(f) = &mut self.ui {
                f.opened = None
            }
        }
        self.warning.clear();
        self.next_send = 0
    }
    fn change(&mut self, ch: Change) {
        let mut c = self.quick.as_ref().unwrap_or(&self.d.cfg).clone();
        match ch {
            Change::Flag(Flag::Startup) => {
                if let Some(root) = self.startup.as_deref() {
                    if crate::startup::set(&self.exe, root, !self.on_login).is_ok() {
                        self.warning.clear();
                        self.refresh_startup();
                        return;
                    }
                }
                self.warning = "自启动未更改，请检查同名快捷方式或权限".into();
                self.refresh_startup();
                return;
            }
            Change::Flag(flag) => {
                if let Some(slot) = flag.slot(&mut c) {
                    *slot = !*slot
                }
            }
            Change::Sleep(k) => c.sleep = config::SLEEP[k].into(),
            Change::Privacy(k) => c.privacy = config::PRIVACY[k].into(),
            Change::Repeat(k) => c.repeat = config::REPEAT[k].into(),
            Change::Font(size) => c.font = size,
            Change::Bright(n) => c.bright = (i32::from(c.bright) + n).clamp(10, 100) as u8,
            Change::Order(i, k) => c.order.swap(i, k),
            Change::DefaultOrder => c.order = Settings::default().order,
            Change::Reset => {
                c = Settings::first_run();
                self.go(Page::Settings, false)
            }
            Change::Port(s) => {
                c.port = s;
                self.close_dialog()
            }
        }
        if self.quick.is_some() {
            self.quick = Some(c)
        } else {
            self.commit(c)
        }
    }
    fn simulate(&mut self, n: usize) {
        let Some(ui) = &mut self.ui else { return };
        let tick = self.tick;
        match n {
            0 | 1 => {
                ui.supply = if n == 0 {
                    Supply::Off
                } else {
                    Supply::Boot(tick)
                };
                self.d.invalidate();
                self.d.offline = true;
                self.activation = None;
                ui.check = None;
                ui.expire = None;
                ui.cycle = None;
                self.send_blank();
                self.go(Page::Home, false);
            }
            2 => {
                self.d.offline = true;
                self.d.invalidate();
                self.send_blank();
                self.activation = None;
                if let Some(u) = &mut self.ui {
                    u.off_at = tick
                }
            }
            3 => {
                self.d.offline = false;
                self.d.invalidate();
                self.go(Page::Home, false)
            }
            4..=6 => self.d.mock_clock = ["", "夏令时", "跨天"][n - 4],
            7 => {
                self.d.asleep = true;
                self.d.invalidate();
                self.activation = None
            }
            8 => {
                if !self.d.wake(tick) {
                    self.note("请先解除锁屏或恢复主屏")
                }
            }
            9 | 10 => {
                ui.fake_lock = n == 9;
                self.sync_power()
            }
            11 | 12 => {
                ui.fake_screen = Some(n == 12);
                self.sync_power()
            }
            _ => {}
        }
    }
    fn edit(&mut self, progress: bool) {
        let Some(ui) = &self.ui else { return };
        let Some(j) = self.d.current(ui.which).filter(|_| self.d.demo) else {
            return;
        };
        self.overlay = Overlay::Editor(j.key.clone(), progress);
        self.input = Some(if progress {
            format!("{}/{}", j.step, j.total)
        } else {
            j.title.clone()
        })
    }
    fn apply_edit(&mut self) {
        let Overlay::Editor(key, progress) = &self.overlay else {
            return;
        };
        let Some(j) = self.d.groups[key.app]
            .iter_mut()
            .find(|j| j.key == *key && j.source == MOCK && self.d.demo)
        else {
            self.close_dialog();
            return;
        };
        let raw = self.input.as_deref().unwrap_or("").trim();
        if *progress {
            let parsed = raw.split_once('/').and_then(|(a, b)| {
                Some((
                    a.trim().parse::<usize>().ok()?,
                    b.trim().parse::<usize>().ok()?,
                ))
            });
            if let Some((step, total)) =
                parsed.filter(|&(s, t)| s <= t && t <= 512 && (s > 0 || t == 0))
            {
                demo::progress(j, step, total)
            } else {
                self.note("请输入 1/5 这样的进度，或用 0/0 隐藏");
                return;
            }
        } else {
            let s = clean(raw);
            if !raw.is_empty() && s.is_empty() {
                self.note("内容包含敏感字段，请使用示例文字");
                return;
            }
            j.title = s
        }
        self.close_dialog()
    }
    pub(super) fn action(&mut self, cmd: Cmd, held: u64) {
        if self.host_lock && !matches!(cmd, Cmd::Exit) {
            return;
        }
        self.d.last = self.tick;
        self.dirty = true;
        self.next_send = 0;
        self.down = None;
        if !matches!(cmd, Cmd::Cycle | Cmd::Scale(_) | Cmd::Top | Cmd::Panel) {
            if let Some(ui) = &mut self.ui {
                ui.cycle = None
            }
        }
        let app = self.ui.as_ref().map_or(0, |u| u.which);
        match cmd {
            Cmd::Full if self.ui.is_none() => {
                self.ui = Some(Box::new(Full::new(self.tick)));
                self.overlay = Overlay::None;
                self.quick = None;
                self.input = None;
                self.set_source(self.link.is_none())
            }
            Cmd::Lite if self.ui.is_some() => {
                self.set_source(false);
                self.ui = None;
                self.overlay = Overlay::None;
                self.input = None;
                self.quick = None;
                self.notice = None;
                if !self.status.state.connected() {
                    self.live = None;
                    self.d.reset(false, self.tick)
                }
                self.sync_power();
                self.refresh_startup()
            }
            Cmd::Device => {
                if self.ui.is_some() {
                    self.overlay = if self.overlay == Overlay::Device {
                        Overlay::None
                    } else {
                        Overlay::Device
                    }
                }
                self.input = None;
                self.quick = None;
                self.refresh_startup();
                self.scan()
            }
            Cmd::Quick => {
                self.quick = Some(self.d.cfg.clone());
                self.overlay = Overlay::Quick
            }
            Cmd::SaveQuick => {
                if let Some(c) = self.quick.take() {
                    self.commit(c)
                }
                self.close_dialog()
            }
            Cmd::Ports(n) => {
                if n == 0 {
                    self.scan()
                }
                self.overlay = Overlay::Ports(n)
            }
            Cmd::Refresh => {
                self.scan();
                self.note(format!(
                    "已发现 {} 个串口",
                    self.ports.len().saturating_sub(1)
                ))
            }
            Cmd::Connect => {
                if self.link.is_some() {
                    self.link.take();
                    self.status = Default::default();
                    self.transport_changed()
                } else {
                    self.connect()
                }
            }
            Cmd::Change(ch) => self.change(ch),
            Cmd::Cancel => self.close_dialog(),
            Cmd::Panel => {
                if let Some(ui) = &mut self.ui {
                    ui.panel = !ui.panel
                }
            }
            Cmd::Top => {
                if let Some(ui) = &mut self.ui {
                    ui.top = !ui.top
                }
            }
            Cmd::Scale(scale) => {
                if let Some(ui) = &mut self.ui {
                    ui.scale = scale
                }
            }
            Cmd::Tab(n) => {
                if let Some(ui) = &mut self.ui {
                    ui.tab = n
                }
            }
            Cmd::Mode(demo) if self.ui.is_some() => {
                if self.d.demo != demo {
                    self.set_source(demo)
                }
            }
            Cmd::Choose(i) => {
                if let Some(ui) = &mut self.ui {
                    ui.which = i
                }
            }
            Cmd::Active(i) if self.d.demo => {
                if self.d.groups[i].is_empty() {
                    self.d.groups[i].push(demo::sample(i, Status::Run, 0, self.now))
                } else {
                    self.d.groups[i].clear()
                }
            }
            Cmd::Pick if self.d.demo => self.overlay = Overlay::Pick,
            Cmd::Status(state) if self.d.demo => {
                self.overlay = Overlay::None;
                let index = self.d.cycles[app].index(&self.d.groups[app]);
                let sample = demo::sample(app, state, index, self.now);
                let key = sample.key.clone();
                let group = &mut self.d.groups[app];
                if state == Status::Idle || group.is_empty() {
                    *group = vec![sample]
                } else {
                    group[index] = sample
                }
                self.d.select(&key, self.tick);
                if self
                    .ui
                    .as_ref()
                    .is_some_and(|ui| matches!(&ui.page,Page::Detail(k) if k.app==app))
                {
                    self.go(Page::Detail(key), false)
                }
            }
            Cmd::Count(up) if self.d.demo => {
                let jobs = &mut self.d.groups[app];
                if up && jobs.len() < 12 {
                    jobs.retain(|j| !matches!(j.state, Status::Idle | Status::Done));
                    let n = (0..12)
                        .find(|n| jobs.iter().all(|j| j.key.sid != format!("demo-{app}-{n}")))
                        .unwrap_or(jobs.len());
                    jobs.push(demo::sample(app, Status::Run, n, self.now));
                } else if !up {
                    jobs.pop();
                }
            }
            Cmd::Edit(progress) => self.edit(progress),
            Cmd::Apply => self.apply_edit(),
            Cmd::ResetDemo if self.d.demo => self.set_source(true),
            Cmd::Scene(n) if self.d.demo => {
                if let Some(ui) = &mut self.ui {
                    demo::scene(&mut self.d, ui, n, self.now, self.tick)
                }
            }
            Cmd::Cycle if self.d.demo => {
                if let Some(ui) = &mut self.ui {
                    ui.cycle = if ui.cycle.is_some() {
                        None
                    } else {
                        Some((0, self.tick))
                    }
                }
            }
            Cmd::DeviceSim(n) => self.simulate(n),
            Cmd::Page(page) => self.go(page, true),
            Cmd::Back => {
                if self.overlay != Overlay::None {
                    self.close_dialog()
                } else if let Some(ui) = &self.ui {
                    self.go(ui.page.parent(), true)
                }
            }
            Cmd::Next(key) => {
                let group = &self.d.groups[key.app];
                if let Some(idx) = group.iter().position(|j| j.key == key) {
                    let next = group[(idx + 1) % group.len()].key.clone();
                    self.go(Page::Detail(next.clone()), true);
                    self.d.select(&next, self.tick);
                }
            }
            Cmd::Open(key) => {
                if self.d.interactive()
                    && self.d.current(key.app).is_some_and(|j| j.key == key)
                    && self.d.cfg.watch[key.app]
                {
                    self.go(Page::Detail(key), false)
                }
            }
            Cmd::Request(q) if self.d.items().contains(&q) => {
                if q.stale() {
                    self.go(Page::Detail(q.key), false)
                } else {
                    self.go(Page::Request(q), false)
                }
            }
            Cmd::NextRequest(q) => {
                let list = self
                    .d
                    .items()
                    .into_iter()
                    .filter(|q| !q.stale())
                    .collect::<Vec<_>>();
                if let Some(idx) = list.iter().position(|r| r == &q) {
                    self.go(Page::Request(list[(idx + 1) % list.len()].clone()), false)
                }
            }
            Cmd::NextQueue => {
                if let Some(ui) = &mut self.ui {
                    ui.queue = (ui.queue + 1) % self.d.items().len().div_ceil(4).max(1)
                }
            }
            Cmd::Focus(key) => self.focus(key, String::new()),
            Cmd::Jump(i) => {
                if !self.d.cfg.options[i][5] {
                    self.note("此应用的窗口跳转已关闭")
                } else if let Some(j) = self.d.current(i) {
                    self.focus(j.key.clone(), String::new())
                } else {
                    self.note("未检测到可用的应用窗口")
                }
            }
            Cmd::Decide(q, value) => {
                if self.d.decide(&q, value, held, self.now) {
                    if self
                        .ui
                        .as_ref()
                        .is_some_and(|ui| matches!(ui.page, Page::Request(_)))
                    {
                        self.go(
                            if self.d.items().is_empty() {
                                Page::Home
                            } else {
                                Page::Queue
                            },
                            false,
                        )
                    }
                    self.note(if value == 0 {
                        "模拟请求已拒绝"
                    } else {
                        "已处理模拟请求"
                    })
                } else if q.high && value == 1 && held < 1500 {
                    self.note("高危模拟操作请按住 1.5 秒")
                } else {
                    self.note("请求已失效")
                }
            }
            Cmd::Test => {
                if let Some(ui) = &mut self.ui {
                    ui.check = Some(demo::loopback())
                }
            }
            Cmd::Audit => {
                if self.ui.is_none() {
                    self.action(Cmd::Full, 0)
                }
                if let Some(ui) = &mut self.ui {
                    self.overlay = if self.overlay == Overlay::Diagnostic {
                        Overlay::None
                    } else {
                        Overlay::Diagnostic
                    };
                    if ui.audit.is_none() {
                        ui.audit = Some(Box::new(Audit::new(
                            self.home.clone(),
                            self.store.root.clone(),
                        )))
                    }
                    self.input = None;
                    self.quick = None
                }
            }
            Cmd::Pause | Cmd::Force | Cmd::Export | Cmd::Record | Cmd::AuditPage => {
                let Some(ui) = self.ui.as_mut() else { return };
                let Some(a) = &mut ui.audit else { return };
                match cmd {
                    Cmd::Pause => a.paused = !a.paused,
                    Cmd::Force => a.force(self.tick),
                    Cmd::Export => {
                        a.notice = if a.export().is_ok() {
                            "脱敏报告已写入程序目录下的 logs 文件夹"
                        } else {
                            "导出失败，请检查写入权限"
                        }
                        .into()
                    }
                    Cmd::Record => a.toggle(self.tick),
                    Cmd::AuditPage => ui.audit_detail = !ui.audit_detail,
                    _ => {}
                }
            }
            Cmd::Exit if !self.tray => self.exit = Some("exit_button"),
            _ => {}
        }
    }
    pub(super) fn maintain_page(&mut self) {
        let Some(ui) = &mut self.ui else { return };
        let tick = self.tick;
        if self.host_lock {
            return;
        }
        if let Supply::Boot(at) = ui.supply {
            if tick.saturating_sub(at) >= 1200 {
                ui.supply = Supply::On;
                self.d.offline = false;
                self.d.invalidate();
                self.dirty = true
            }
        }
        if ui.supply != Supply::On || self.d.locked {
            return;
        }
        if self.d.offline && self.d.cfg.reconnect && tick.saturating_sub(ui.off_at) >= 5000 {
            self.d.offline = false;
            self.d.invalidate();
            self.dirty = true
        }
        if self.d.demo {
            if let Some((n, due)) = ui.cycle {
                if tick >= due && self.down.is_none() {
                    demo::scene(&mut self.d, ui, n, self.now, tick);
                    ui.cycle = Some(((n + 1) % demo::SCENES.len(), tick + 4000));
                    self.dirty = true
                }
            }
            if ui.expire.as_ref().is_some_and(|(_, due)| tick >= *due) {
                let (key, _) = ui.expire.take().unwrap();
                if let Some(j) = self.d.groups[key.app]
                    .iter_mut()
                    .find(|j| j.key == key && !j.requests.is_empty())
                {
                    j.requests.clear();
                    j.state = Status::Run;
                    j.title.clear();
                    self.notice = Some(("模拟审批请求已过期".into(), tick + 2000));
                    self.dirty = true;
                }
            }
            for (app, jobs) in self.d.groups.iter_mut().enumerate() {
                if jobs.is_empty() {
                    continue;
                }
                jobs.retain(|j| j.state != Status::Done || self.now.saturating_sub(j.end) < DONE);
                if jobs.is_empty() {
                    jobs.push(demo::sample(app, Status::Idle, 0, self.now))
                }
            }
        }
        match &ui.page {
            Page::Detail(k) => {
                if !self.d.cfg.watch[k.app] || self.d.groups[k.app].is_empty() {
                    let app = k.app;
                    self.go(Page::Exited(app, tick + 3000), false)
                } else if self.d.find(k).is_none() {
                    self.go(Page::Home, false)
                }
            }
            Page::Exited(_, t) if tick >= *t => self.go(Page::Home, false),
            Page::Request(q) if !self.d.items().contains(q) => self.go(Page::Queue, false),
            Page::Queue if ui.queue * 4 >= self.d.items().len() => ui.queue = 0,
            _ => {}
        }
    }
}
