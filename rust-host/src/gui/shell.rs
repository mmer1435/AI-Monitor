//! Connection page and full simulator controls. The three preview buffers and
//! all application logos are dropped as soon as the compact page is restored.
use super::*;
use Cmd::Change as Set;

fn connection(a: &Host, p: &mut Canvas, ox: i32, oy: i32) {
    let dialog = a.ui.is_some();
    let s = &a.status;
    let cfg = &a.d.cfg;
    let online = s.state.connected();
    let fill = if online {
        TEAL
    } else if s.state == State::Error {
        GOLD
    } else {
        SUB
    };
    let port = if cfg.port.is_empty() {
        "自动识别"
    } else {
        cfg.port.as_str()
    };
    let latency = s.rtt.map_or_else(|| "—".to_string(), |v| format!("{v} ms"));
    let fw = if s.firmware.is_empty() {
        "—"
    } else {
        &s.firmware
    };
    p.rect([ox, oy, 516, 540], if dialog { 16 } else { 0 }, 0x10151e);
    let x = ox + 24;
    p.bold(x, oy + 35, 226, 23, FG, "设备连接");
    p.right(
        ox + 490,
        oy + 35,
        238,
        14,
        SUB,
        format!("AI Monitor     /     V{}", crate::VERSION),
    );
    p.rect([x, oy + 68, 468, 113], 12, 0x1b2331);
    p.dot(x + 24, oy + 96, 6, fill);
    p.bold(
        x + 43,
        oy + 96,
        271,
        19,
        if online { TEAL } else { FG },
        s.state.label(),
    );
    p.right(x + 449, oy + 96, 151, 17, FG, &s.port);
    p.text(
        x + 17,
        oy + 129,
        439,
        14,
        SUB,
        format!("ESP32-S3  /  4.3″        固件  {fw}        往返  {latency}"),
    );
    let info = if a.d.locked {
        "Windows 已锁屏，已暂停显示".into()
    } else if a.d.demo {
        "模拟演示   ·   操作只在模拟数据中生效".into()
    } else if a.live.as_ref().is_some_and(|m| m.probe_error) {
        "无法读取进程列表，正在重试".into()
    } else if let Some(m) = &a.live {
        let errors = m.stats().iter().filter(|s| s.failed).count();
        format!(
            "本机监测   ·   {} 款应用运行中    /    {} 个会话{}",
            a.d.visible().count(),
            a.d.groups
                .iter()
                .flatten()
                .filter(|j| !j.key.sid.is_empty())
                .count(),
            if errors > 0 {
                "    ·    读取异常"
            } else {
                ""
            }
        )
    } else if !cfg.watch.contains(&true) {
        "未选择监测应用".into()
    } else {
        "连接小屏后自动开始本机监测".into()
    };
    p.text(x + 17, oy + 156, 439, 14, SUB, info);
    p.choice(
        [x, oy + 199, 165, 41],
        format!("{port}     ▾"),
        Cmd::Ports(0),
        false,
    );
    p.choice(
        [x + 177, oy + 199, 116, 41],
        "刷新端口",
        Cmd::Refresh,
        false,
    );
    p.button(
        [x + 310, oy + 199, 158, 41],
        if online {
            "断开设备"
        } else if a.link.is_some() {
            "停止查找"
        } else {
            "连接设备"
        },
        Cmd::Connect,
        if online { SOFT } else { PRIMARY },
        if online { RED } else { FG },
    );
    let tip = if !a.warning.is_empty() {
        a.warning.as_str()
    } else if !s.error.is_empty() {
        s.error
    } else if !a.tray {
        "托盘暂不可用，正在重试。关闭窗口后继续监测，双击程序可唤回。"
    } else {
        "用数据线连接 UART 口，先关闭网页烧录窗口。无设备可进完整模式体验。"
    };
    p.text(
        x,
        oy + 265,
        468,
        13,
        if a.warning.is_empty() && s.error.is_empty() && a.tray {
            MUTED
        } else {
            GOLD
        },
        tip,
    );
    p.rect([x, oy + 290, 468, 161], 12, 0x19212e);
    for (k, (label, on, flag)) in [
        ("启动时自动连接", cfg.auto_connect, Flag::AutoConnect),
        ("设备断开后自动重连", cfg.reconnect, Flag::Reconnect),
        ("开机自启动", a.on_login, Flag::Startup),
        ("启动默认后台运行", cfg.background, Flag::Background),
    ]
    .into_iter()
    .enumerate()
    {
        let y = oy + 311 + k as i32 * 40;
        p.text(x + 17, y, 326, 15, FG, label);
        p.toggle(
            x + 428,
            y,
            on,
            [x, y - 19, 468, 39],
            Set(Change::Flag(flag)),
        );
        if k != 3 {
            p.line(x + 16, y + 20, 436)
        }
    }
    let settings_width = if dialog && !a.tray { 86 } else { 148 };
    p.choice(
        [x, oy + 473, settings_width, 44],
        "监测设置",
        Cmd::Quick,
        false,
    );
    if dialog && !a.tray {
        p.button([x + 91, oy + 473, 60, 44], "退出", Cmd::Exit, SOFT, RED);
    }
    if dialog {
        p.choice(
            [x + 156, oy + 473, 151, 44],
            if a.d.demo {
                "切至本机监测"
            } else {
                "切至模拟演示"
            },
            Cmd::Mode(!a.d.demo),
            true,
        );
        p.button(
            [x + 315, oy + 473, 153, 44],
            "关闭面板",
            Cmd::Cancel,
            PRIMARY,
            FG,
        )
    } else {
        if !a.tray {
            p.button([x + 157, oy + 473, 92, 44], "退出", Cmd::Exit, SOFT, RED)
        }
        p.button(
            [x + 273, oy + 473, 195, 44],
            "进入完整模式   ›",
            Cmd::Full,
            SEL,
            BLUE,
        )
    }
}
/// The F9 overlay is also available with the simulator sidebar hidden.
/// Show transport counters without starting the independent F8 verifier.
fn device(a: &Host, p: &mut Canvas, y: i32) {
    let left = (p.w - 808) / 2;
    connection(a, p, left, y);
    let x = left + 528;
    let s = &a.status;
    p.rect([x, y, 280, 540], 16, 0x10151e);
    p.bold(x + 20, y + 35, 135, 20, FG, "通信统计");
    p.right(x + 260, y + 35, 110, 14, SUB, "USB  /  UART");
    p.rect([x + 16, y + 68, 248, 156], 12, 0x1b2331);
    for (i, (name, value)) in [
        ("画面确认", s.syncs),
        ("心跳回复", s.pongs),
        ("发送", s.tx),
        ("接收", s.rx),
    ]
    .into_iter()
    .enumerate()
    {
        let lx = x + 30 + 120 * (i % 2) as i32;
        let ly = y + 91 + 72 * (i / 2) as i32;
        p.text(lx, ly, 105, 14, SUB, name);
        p.bold(
            lx,
            ly + 28,
            105,
            if value < 10_000_000 { 21 } else { 15 },
            FG,
            value.to_string(),
        );
    }
    let field = |v: &'static str| if v.is_empty() { "—" } else { v };
    for (i, (name, value)) in [
        ("重试", s.retries),
        ("电脑拒收", s.rejected),
        ("板端丢弃", s.drops as u64),
    ]
    .into_iter()
    .enumerate()
    {
        let ly = y + 249 + i as i32 * 29;
        p.text(x + 22, ly, 106, 14, SUB, name);
        p.right(
            x + 258,
            ly,
            126,
            15,
            if value == 0 { FG } else { GOLD },
            value.to_string(),
        );
    }
    p.line(x + 20, y + 330, 240);
    for (i, (title, reason)) in [
        ("电脑最近拒收原因", s.reject),
        ("板端最近丢弃原因", s.reason),
    ]
    .into_iter()
    .enumerate()
    {
        let ly = y + 352 + i as i32 * 58;
        p.text(x + 22, ly, 236, 13, SUB, title);
        p.text(
            x + 22,
            ly + 23,
            236,
            14,
            if reason.is_empty() { MUTED } else { GOLD },
            field(reason),
        );
    }
    p.choice([x + 16, y + 473, 248, 44], "返回精简模式", Cmd::Lite, true);
}
fn quick(a: &Host, p: &mut Canvas, x: i32, y: i32) {
    let c = a.quick.as_ref().unwrap_or(&a.d.cfg);
    p.rect([x, y, 516, 540], 14, 0x10151e);
    p.bold(x + 22, y + 33, 380, 22, FG, "监测设置");
    p.rect([x + 22, y + 65, 472, 196], 10, CARD);
    for (i, label) in NAMES.iter().enumerate() {
        let top = y + 69 + i as i32 * 38;
        p.text(x + 38, top + 19, 302, 16, FG, label);
        p.toggle(
            x + 443,
            top + 19,
            c.watch[i],
            [x + 22, top, 472, 38],
            Set(Change::Flag(Flag::Watch(i))),
        )
    }
    p.text(x + 23, y + 287, 269, 15, SUB, "隐私显示");
    for (i, s) in config::PRIVACY.iter().enumerate() {
        p.choice(
            [x + 22 + i as i32 * 159, y + 305, 151, 39],
            s,
            Set(Change::Privacy(i)),
            *s == c.privacy,
        )
    }
    p.text(x + 23, y + 370, 280, 15, SUB, "自动休眠");
    for (i, s) in config::SLEEP.iter().enumerate() {
        p.choice(
            [x + 22 + i as i32 * 95, y + 388, 89, 39],
            s,
            Set(Change::Sleep(i)),
            *s == c.sleep,
        )
    }
    p.text(
        x + 23,
        y + 451,
        467,
        13,
        MUTED,
        "更多显示、提醒和应用选项可在完整模式中设置。",
    );
    p.choice([x + 22, y + 477, 222, 42], "取消", Cmd::Cancel, false);
    p.button(
        [x + 254, y + 477, 240, 42],
        "保存",
        Cmd::SaveQuick,
        PRIMARY,
        FG,
    )
}
fn ports(a: &Host, p: &mut Canvas, x: i32, y: i32, offset: usize) {
    p.rect([x, y, 516, 540], 14, 0x10151e);
    p.bold(x + 22, y + 35, 325, 21, FG, "选择 UART 串口");
    for (n, s) in a.ports.iter().skip(offset * 8).take(8).enumerate() {
        p.choice(
            [x + 22, y + 70 + n as i32 * 48, 472, 43],
            if s.is_empty() { "自动识别" } else { s },
            Set(Change::Port(s.clone())),
            *s == a.d.cfg.port,
        );
    }
    p.choice([x + 22, y + 473, 162, 44], "取消", Cmd::Cancel, false);
    if a.ports.len() > 8 {
        p.choice(
            [x + 278, y + 473, 216, 44],
            "下一页>",
            Cmd::Ports((offset + 1) % a.ports.len().div_ceil(8)),
            true,
        )
    }
}

fn sidebar(a: &Host, u: &Full, p: &mut Canvas, icons: &mut Icons) {
    let d = &a.d;
    p.rect([844, 51, 284, 539], 14, CARD);
    for (n, s) in ["应用", "场景", "设备"].iter().enumerate() {
        p.choice(
            [855 + 88 * n as i32, 64, 84, 37],
            s,
            Cmd::Tab(n),
            n == u.tab,
        )
    }
    for (n, label) in ["模拟演示", "本机监测"].iter().enumerate() {
        let on = d.demo == (n == 0);
        p.button(
            [858 + n as i32 * 131, 115, 126, 37],
            label,
            Cmd::Mode(n == 0),
            if !on {
                SOFT
            } else if d.demo {
                PRIMARY
            } else {
                0x126a60
            },
            if on { FG } else { SUB },
        )
    }
    if !d.demo && u.tab != 2 {
        p.text(
            862,
            181,
            238,
            15,
            SUB,
            if u.tab == 0 {
                "应用检测"
            } else {
                "切换至模拟演示后选择场景"
            },
        );
        for (i, name) in NAMES.iter().enumerate() {
            let y = 220 + i as i32 * 54;
            p.icon(icons, i, 877, y, 28);
            p.text(902, y, 111, 15, FG, name);
            let job = d.current(i);
            let label = if !d.cfg.watch[i] {
                "已停用"
            } else if let Some(j) = job {
                j.state.label()
            } else if a.live.as_ref().is_some_and(|m| !m.ready()) {
                "检测中"
            } else {
                "未启动"
            };
            p.right(
                1112,
                y,
                98,
                14,
                job.map_or(MUTED, |j| j.state.color()),
                label,
            )
        }
        p.line(860, 476, 250);
        p.text(863, 500, 251, 13, SUB, "真实审批和回答请在原应用处理。");
        p.text(863, 524, 251, 13, SUB, "点击详情下半区可切换电脑窗口。");
        p.choice(
            [859, 543, 254, 35],
            "回到首页",
            Cmd::Page(Page::Home),
            false,
        );
        return;
    }
    match u.tab {
        0 => {
            let i = u.which;
            for (k, name) in NAMES.iter().enumerate() {
                let y = 181 + k as i32 * 41;
                if i == k {
                    p.rect([857, y - 19, 257, 38], 7, 0x20314a)
                }
                p.icon(icons, k, 879, y, 25);
                p.text(902, y, 145, 16, FG, name);
                p.hit([858, y - 19, 184, 39], Cmd::Choose(k));
                p.toggle(
                    1078,
                    y,
                    !d.groups[k].is_empty(),
                    [1044, y - 19, 70, 39],
                    Cmd::Active(k),
                );
            }
            let j = d.current(i);
            p.line(859, 384, 252);
            for (y, label) in [(413, "工作状态"), (455, "工作会话"), (494, "步骤 / 总数")]
            {
                p.text(862, y, 90, 14, SUB, label)
            }
            p.choice(
                [956, 397, 157, 34],
                j.map_or("未启动", |v| v.state.label()),
                Cmd::Pick,
                false,
            );
            for (s, x, v) in [("−", 957, false), ("+", 1073, true)] {
                p.choice([x, 438, 40, 34], s, Cmd::Count(v), false)
            }
            p.center(1035, 455, 58, 17, FG, d.groups[i].len().to_string());
            p.choice(
                [956, 478, 157, 34],
                j.filter(|v| v.total > 0)
                    .map(|v| format!("{} / {}   编辑", v.step, v.total))
                    .unwrap_or_else(|| "隐藏   编辑".into()),
                if j.is_some() {
                    Cmd::Edit(true)
                } else {
                    Cmd::None
                },
                false,
            );
            p.choice(
                [858, 522, 255, 30],
                "编辑任务内容",
                if j.is_some() {
                    Cmd::Edit(false)
                } else {
                    Cmd::None
                },
                false,
            );
            p.button(
                [858, 556, 255, 28],
                "重置模拟数据",
                Cmd::ResetDemo,
                CARD,
                BLUE,
            )
        }
        1 => {
            for (k, s) in demo::SCENES.iter().enumerate() {
                p.choice(
                    [
                        858 + 131 * (k % 2) as i32,
                        171 + (k / 2) as i32 * 55,
                        125,
                        47,
                    ],
                    s,
                    Cmd::Scene(k),
                    false,
                )
            }
            p.choice(
                [858, 511, 256, 57],
                if u.cycle.is_some() {
                    "停止演示"
                } else {
                    "循环演示"
                },
                Cmd::Cycle,
                true,
            )
        }
        _ => {
            let ready = u.supply == Supply::On;
            for (k, s) in demo::DEVICES.iter().enumerate() {
                let enabled = match k {
                    0 => u.supply != Supply::Off,
                    1 => u.supply == Supply::Off,
                    _ => ready,
                };
                p.choice(
                    [
                        858 + 131 * (k % 2) as i32,
                        168 + (k / 2) as i32 * 51,
                        125,
                        43,
                    ],
                    s,
                    if enabled {
                        Cmd::DeviceSim(k)
                    } else {
                        Cmd::None
                    },
                    k < 2 && enabled,
                )
            }
            p.choice(
                [989, 474, 125, 43],
                "通信自测",
                if ready {
                    Cmd::Page(Page::Test)
                } else {
                    Cmd::None
                },
                false,
            );
            p.text(
                861,
                553,
                251,
                13,
                SUB,
                match u.supply {
                    Supply::Off => "已断电，点「重新插入」启动。",
                    Supply::Boot(_) => "上电启动中…",
                    _ => "模拟供电状态，不切断实体电源。",
                },
            )
        }
    }
}
fn preview(a: &Host, u: &Full, p: &mut Canvas, s: &Canvas, icons: &mut Icons) {
    let w = p.w;
    let online = a.status.state.connected();
    p.bold(24, 28, 133, 19, FG, "AI Monitor");
    p.text(149, 28, 129, 14, SUB, "/  触摸屏模拟器");
    p.text(273, 28, 75, 13, MUTED, format!("V{}", crate::VERSION));
    let status = if online {
        "已连接"
    } else if a.link.is_some() {
        "连接中"
    } else {
        "未连接"
    };
    p.button(
        [354, 11, if u.panel { 238 } else { 116 }, 35],
        format!(
            "F9   {}{status}",
            if u.panel { "实体设备  ·  " } else { "" }
        ),
        Cmd::Device,
        SOFT,
        if online { TEAL } else { SUB },
    );
    p.choice([w - 366, 11, 122, 35], "返回精简模式", Cmd::Lite, true);
    p.choice(
        [w - 232, 11, 92, 35],
        if u.top { "已置顶" } else { "置顶" },
        Cmd::Top,
        u.top,
    );
    p.choice(
        [w - 128, 11, 108, 35],
        if u.panel {
            "隐藏面板"
        } else {
            "显示面板"
        },
        Cmd::Panel,
        false,
    );
    p.rect([14, 51, 816, 496], 15, 0x06080e);
    p.place(s, 22, 59);
    p.bold(23, 574, 116, 16, FG, "800 × 480");
    p.button([139, 557, 166, 34], "F8   交叉比对", Cmd::Audit, SOFT, SUB);
    let caption = match u.supply {
        Supply::Off => "USB 已拔出 · 屏幕断电".into(),
        Supply::Boot(_) => "USB 已接入 · 正在重启".into(),
        Supply::On if a.d.demo => "演示数据 · 所有审批仅模拟".into(),
        Supply::On => format!("本机只读监测  ·  {} 个应用", a.d.visible().count()),
    };
    p.text(
        324,
        574,
        267,
        14,
        if a.d.demo { GOLD } else { TEAL },
        caption,
    );
    for (k, n) in [100, 125, 150].into_iter().enumerate() {
        p.choice(
            [604 + k as i32 * 74, 557, 68, 34],
            format!("{n}%"),
            Cmd::Scale(n),
            u.scale == n,
        )
    }
    if u.panel {
        sidebar(a, u, p, icons)
    }
}
struct Preview {
    screen: Canvas,
    icons: Icons,
    check: Option<Canvas>,
    last: Option<Page>,
    fade: Option<(u64, Vec<u32>)>,
    scope: u64,
}
impl Preview {
    fn make(root: &std::path::Path) -> io::Result<Self> {
        Ok(Self {
            screen: Canvas::new(800, 480)?,
            icons: Icons::load(root),
            check: None,
            last: None,
            fade: None,
            scope: 0,
        })
    }
    fn paint(&mut self, a: &mut Host, out: &mut Canvas) -> io::Result<()> {
        let f = a.ui.as_mut().unwrap();
        f.frame(a.tick);
        let animate = a.d.cfg.anim
            && a.d.interactive()
            && f.supply == Supply::On
            && a.overlay == Overlay::None
            && self.scope == a.d.epoch
            && !matches!(f.page, Page::Solid(_) | Page::Touch);
        if !animate {
            self.fade = None
        } else if self.last.as_ref() != Some(&f.page) {
            self.fade = Some((a.tick, self.screen.pixels().to_vec()))
        }
        self.scope = a.d.epoch;
        self.last = Some(f.page.clone());
        screen::paint(a, a.ui.as_ref().unwrap(), &mut self.screen, &mut self.icons);
        if let Some((t, old)) = &self.fade {
            let age = a.tick.saturating_sub(*t);
            if age < 145 {
                self.screen.fade(old, (56 + 200 * age / 145) as u32);
                self.screen.read = None
            } else {
                self.fade = None
            }
        }
        let f = a.ui.as_mut().unwrap();
        f.opened = if a.overlay == Overlay::None {
            self.screen.read
        } else {
            None
        };
        if f.audit.is_some()
            && !a.d.demo
            && !a.d.locked
            && a.d.interactive()
            && f.supply == Supply::On
        {
            if self.check.is_none() {
                self.check = Some(Canvas::new(800, 480)?)
            }
            super::diagnostic::measure(a, self.check.as_mut().unwrap(), &mut self.icons);
        }
        preview(
            a,
            a.ui.as_ref().unwrap(),
            out,
            &self.screen,
            &mut self.icons,
        );
        Ok(())
    }
}
pub(super) struct Frames {
    pub out: Canvas,
    full: Option<Preview>,
}
impl Frames {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            out: Canvas::new(516, 540)?,
            full: None,
        })
    }
    pub fn paint(&mut self, a: &mut Host) -> io::Result<()> {
        let (w, h) = a.size();
        if (self.out.w, self.out.h) != (w, h) {
            self.out = Canvas::new(w, h)?
        }
        let p = &mut self.out;
        p.reset(0x10151e);
        let (x, y) = ((w - 516) / 2, (h - 540) / 2);
        if a.host_lock {
            self.full = None;
            p.center(w / 2, h / 2, 460, 21, SUB, "Windows 已锁屏");
            return Ok(());
        }
        if a.ui.is_some() {
            if self.full.is_none() {
                self.full = Some(Preview::make(&a.store.root)?)
            }
            self.full.as_mut().unwrap().paint(a, p)?;
        } else {
            self.full = None
        }
        if a.overlay != Overlay::None {
            p.hits.clear();
            p.adjust(10, false);
            p.read = None;
        }
        match &a.overlay {
            Overlay::None if a.ui.is_none() => connection(a, p, x, y),
            Overlay::None => {}
            Overlay::Device => device(a, p, y),
            Overlay::Quick => quick(a, p, x, y),
            Overlay::Ports(n) => ports(a, p, x, y, *n),
            Overlay::Pick => {
                let x = w / 2 - 183;
                p.rect([x, 59, 366, 488], 14, 0x111d30);
                p.center(w / 2, 94, 354, 18, FG, "选择工作状态");
                for (n, &s) in demo::STATES.iter().enumerate() {
                    p.button(
                        [
                            x + 13 + n as i32 % 2 * 174,
                            128 + n as i32 / 2 * 50,
                            166,
                            43,
                        ],
                        s.label(),
                        Cmd::Status(s),
                        SOFT,
                        s.color(),
                    )
                }
                p.choice([x + 13, 483, 340, 44], "取消", Cmd::Cancel, false)
            }
            Overlay::Diagnostic => super::diagnostic::panel(a, p),
            Overlay::Editor(_, progress) => {
                p.rect([x, y + 118, 516, 260], 16, CARD);
                p.bold(
                    x + 24,
                    y + 157,
                    455,
                    21,
                    FG,
                    if *progress {
                        "编辑步骤进度"
                    } else {
                        "编辑模拟任务文字"
                    },
                );
                p.text(
                    x + 24,
                    y + 191,
                    459,
                    15,
                    SUB,
                    if *progress {
                        "输入当前步骤 / 总数，输入 0/0 隐藏进度。"
                    } else {
                        "仅用于演示，最多 140 个字。"
                    },
                );
                p.choice([x + 24, y + 306, 214, 46], "取消", Cmd::Cancel, false);
                p.button([x + 249, y + 306, 242, 46], "应用", Cmd::Apply, PRIMARY, FG);
            }
        }
        if let Some((s, _)) = a
            .notice
            .as_ref()
            .filter(|_| !a.d.locked && !a.d.asleep && a.overlay != Overlay::Diagnostic)
        {
            let (cx, cy, width) = if a.ui.is_none() {
                (258, 265, 466)
            } else if a.overlay != Overlay::None {
                (w / 2, 466, 494)
            } else {
                (422, 444, 620)
            };
            p.rect([cx - width / 2, cy - 18, width, 36], 9, 0x233957);
            p.center(cx, cy, width - 12, 14, FG, s);
        }
        Ok(())
    }
    pub fn loaded(&self) -> bool {
        self.full.is_some()
    }
    pub fn assets(&self) -> bool {
        self.full.as_ref().is_some_and(|p| p.icons.complete())
    }
}

#[cfg(test)]
mod tray_buttons {
    use super::*;
    #[test]
    fn fallback_exit_requires_a_current_explicit_click() {
        for full in [false, true] {
            let mut a = check::isolated(std::path::Path::new(env!("CARGO_MANIFEST_DIR")));
            if full {
                a.action(Cmd::Full, 0);
                a.action(Cmd::Device, 0);
            }
            let mut p = Canvas::new(516, 540).unwrap();
            let x = if full { 145 } else { 225 };
            a.tray = false;
            connection(&a, &mut p, 0, 0);
            let hit = p.at(x, 495).unwrap().clone();
            assert_eq!(hit.cmd, Cmd::Exit);
            assert_eq!(p.at(58, 495).unwrap().cmd, Cmd::Quick);
            a.press(Some(hit.clone()), x, 495);
            a.tray = true;
            a.release(Some(&hit), x, 495);
            assert!(a.exit.is_none());
            p.reset(0);
            connection(&a, &mut p, 0, 0);
            assert!(!p.at(x, 495).is_some_and(|h| h.cmd == Cmd::Exit));
            a.tray = false;
            p.reset(0);
            connection(&a, &mut p, 0, 0);
            a.press(p.at(x, 495).cloned(), x, 495);
            a.release(p.at(x, 495), x, 495);
            assert_eq!(a.exit, Some("exit_button"));
        }
    }
}
