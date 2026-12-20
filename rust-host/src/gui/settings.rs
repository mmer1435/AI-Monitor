//! The eight preview settings pages and hardware-free test tools.
use super::*;
use Cmd::{Change as Set, Page as Go};
use Page::*;
fn info(p: &mut Canvas, y: i32, name: &str, value: impl AsRef<str>) {
    p.text(33, y, 244, 17, FG, name);
    p.right(762, y, 480, 16, SUB, value)
}
fn row(p: &mut Canvas, y: i32, title: &str, cmd: Cmd) {
    p.text(33, y, 642, 17, FG, title);
    p.center(755, y, 36, 24, BLUE, "›");
    p.hit([12, y - 25, 774, 50], cmd)
}
fn switches(p: &mut Canvas, c: &config::Settings, start: i32, end: i32, options: &[(&str, Flag)]) {
    let mut cfg = c.clone();
    for (k, &(title, flag)) in options.iter().enumerate() {
        let y = start + (end - start) * k as i32 / options.len() as i32;
        let h = (end - start) / options.len() as i32;
        let mid = y + h / 2;
        if k > 0 {
            p.line(28, y, 744)
        }
        if matches!(flag, Flag::Option(2, 3)) {
            info(p, mid, title, "当前未接入");
            continue;
        }
        p.text(33, mid, 624, 16 + i32::from(c.font) * 2, FG, title);
        p.toggle(
            737,
            mid,
            *flag.slot(&mut cfg).unwrap(),
            [15, y, 770, h],
            Set(Change::Flag(flag)),
        );
    }
}
pub(super) fn paint(a: &Host, f: &Full, p: &mut Canvas, icons: &mut Icons, page: &Page) {
    let d = &a.d;
    let c = &d.cfg;
    let pages = [Display, Time, Apps, Alerts, Sleep, Usb, Privacy, About];
    let labels = [
        "显示设置",
        "时间与日期",
        "应用管理",
        "提醒设置",
        "休眠与唤醒",
        "USB 连接",
        "隐私与内容",
        "关于设备",
    ];
    let title = match page {
        Settings => "设置",
        Sort => "排列顺序",
        Test => "通信测试",
        Hardware => "屏幕与通信测试",
        Reset => "恢复默认设置",
        Individual(_) => "应用设置",
        Fonts => "字体显示",
        Touch => "触摸坐标",
        Fps => "刷新帧率",
        _ => pages
            .iter()
            .position(|v| v == page)
            .map_or("", |i| labels[i]),
    };
    p.header(title, Cmd::None);
    let usb = if a.link.is_some() {
        a.status.state.label()
    } else if d.offline {
        "已断开"
    } else if d.demo {
        "模拟连接"
    } else {
        "未连接实体设备"
    };
    match page {
        Settings => {
            let subs = [
                ["标准字体", "较大字体", "大号字体"][c.font as usize].into(),
                "跟随系统".into(),
                format!("已启用 {} 个", c.watch.iter().filter(|&&v| v).count()),
                format!("重复提醒{}", c.repeat),
                c.sleep.clone(),
                usb.to_owned(),
                c.privacy.clone(),
                "Windows  ·  Rust".into(),
            ];
            for (k, item) in pages.into_iter().enumerate() {
                let x = 18 + k as i32 % 2 * 387;
                let y = 65 + k as i32 / 2 * 103;
                p.rect([x, y, 377, 94], 12, CARD);
                p.bold(x + 20, y + 46, 49, 21, BLUE, format!("0{}", k + 1));
                p.bold(x + 73, y + 30, 253, 19, FG, labels[k]);
                p.text(x + 73, y + 63, 260, 15, SUB, &subs[k]);
                p.center(x + 349, y + 46, 30, 23, MUTED, "›");
                p.hit([x, y, 377, 94], Go(item))
            }
        }
        Display => {
            p.text(32, 102, 195, 18, FG, "预览亮度");
            for (x, n, title) in [(246, -10, "−"), (714, 10, "+")] {
                p.choice([x, 81, 50, 42], title, Set(Change::Bright(n)), false)
            }
            p.rect([322, 99, 290, 7], 4, LINE);
            p.rect([322, 99, 29 * i32::from(c.bright) / 10, 7], 4, BLUE);
            for k in 1..=10 {
                p.hit(
                    [322 + (k - 1) * 29, 78, 29, 50],
                    Set(Change::Bright(k * 10 - i32::from(c.bright))),
                )
            }
            p.right(695, 101, 75, 19, FG, format!("{}%", c.bright));
            p.text(32, 182, 258, 17, FG, "字体大小");
            for (i, v) in ["标准", "较大", "大号"].iter().enumerate() {
                p.choice(
                    [338 + 146 * i as i32, 160, 136, 44],
                    v,
                    Set(Change::Font(i as u8)),
                    c.font == i as u8,
                )
            }
            switches(
                p,
                c,
                220,
                477,
                &[
                    ("状态灯呼吸效果", Flag::Pulse),
                    ("页面切换动画", Flag::Anim),
                    ("旋转预览屏幕 180°", Flag::Rotate),
                ],
            )
        }
        Time => {
            let mut cfg = c.clone();
            cfg.zone = true;
            let now = win::clock(&cfg, a.now, d.mock_clock);
            p.center(400, 109, 734, 41, FG, now.time);
            p.center(400, 161, 710, 17, SUB, now.date);
            info(
                p,
                218,
                "时间来源",
                if d.mock_clock.is_empty() {
                    "Windows · 自动同步"
                } else {
                    "模拟时间"
                },
            );
            info(p, 275, "系统时区", now.zone);
            switches(
                p,
                c,
                304,
                477,
                &[
                    ("24 小时制", Flag::H24),
                    ("显示秒数", Flag::Sec),
                    ("显示时区", Flag::Zone),
                ],
            )
        }
        Apps | Sort => {
            for (n, &i) in c.order.iter().enumerate() {
                let y = 64 + n as i32 * 68;
                p.icon(icons, i, 52, y + 32, 38);
                p.bold(98, y + 32, 350, 18, FG, NAMES[i]);
                if *page == Apps {
                    p.text(
                        506,
                        y + 32,
                        86,
                        16,
                        SUB,
                        if d.visible().any(|k| k == i) {
                            "已显示"
                        } else if c.watch[i] {
                            "未显示"
                        } else {
                            "未启用"
                        },
                    );
                    p.toggle(
                        704,
                        y + 32,
                        c.watch[i],
                        [640, y, 138, 63],
                        Set(Change::Flag(Flag::Watch(i))),
                    );
                    p.hit([14, y, 618, 63], Go(Individual(i)));
                    p.center(610, y + 32, 30, 22, MUTED, "›")
                } else {
                    p.choice(
                        [516, y + 9, 110, 46],
                        "上移",
                        if n == 0 {
                            Cmd::None
                        } else {
                            Set(Change::Order(n, n - 1))
                        },
                        false,
                    );
                    p.choice(
                        [640, y + 9, 110, 46],
                        "下移",
                        if n == 4 {
                            Cmd::None
                        } else {
                            Set(Change::Order(n, n + 1))
                        },
                        false,
                    )
                }
                p.line(28, y + 65, 744)
            }
            if *page == Apps {
                p.choice([525, 418, 229, 45], "排列顺序", Go(Sort), false)
            } else {
                p.choice(
                    [525, 418, 229, 45],
                    "恢复默认顺序",
                    Set(Change::DefaultOrder),
                    false,
                )
            }
            p.text(
                32,
                440,
                480,
                15,
                SUB,
                "最小化或驻留后台时仍显示，退出后隐藏",
            )
        }
        Individual(i) => {
            let i = *i;
            p.icon(icons, i, 55, 91, 42);
            p.bold(94, 90, 365, 20, FG, NAMES[i]);
            p.choice(
                [545, 70, 222, 44],
                if d.demo {
                    "模拟窗口跳转"
                } else {
                    "测试窗口跳转"
                },
                Cmd::Jump(i),
                false,
            );
            let opts: Vec<_> = config::OPTIONS
                .iter()
                .enumerate()
                .map(|(k, &s)| (s, Flag::Option(i, k)))
                .collect();
            switches(p, c, 126, 477, &opts);
            if d.demo && i == 2 {
                p.rect([480, 304, 291, 51], 0, BG);
                p.toggle(
                    737,
                    330,
                    c.options[i][3],
                    [15, 302, 770, 58],
                    Set(Change::Flag(Flag::Option(i, 3))),
                );
            }
        }
        Alerts => {
            switches(
                p,
                c,
                61,
                420,
                &[
                    ("普通审批提醒", Flag::Reminder),
                    ("高危操作提醒", Flag::Danger),
                    ("执行失败提醒", Flag::Failure),
                    ("任务完成提醒", Flag::Done),
                    ("待审批自动唤醒", Flag::WakeAlert),
                    ("高危请求自动显示审批页", Flag::Auto),
                    ("完成时播放提示音", Flag::Sound),
                ],
            );
            p.text(33, 448, 200, 17, FG, "提醒重复间隔");
            for (k, label) in config::REPEAT.iter().enumerate() {
                p.choice(
                    [235 + k as i32 * 109, 427, 102, 42],
                    label,
                    Set(Change::Repeat(k)),
                    c.repeat == *label,
                )
            }
        }
        Sleep => {
            for (k, label) in config::SLEEP.iter().enumerate() {
                p.choice(
                    [22 + 152 * k as i32, 74, 145, 46],
                    label,
                    Set(Change::Sleep(k)),
                    c.sleep == *label,
                )
            }
            switches(
                p,
                c,
                135,
                406,
                &[
                    ("定时休眠时，执行任务保持亮屏", Flag::Awake),
                    ("定时休眠时，待审批保持亮屏", Flag::Attention),
                    ("无应用时显示时钟", Flag::Clock),
                    ("跟随 Windows 锁屏休眠", Flag::Lock),
                    ("触摸屏幕唤醒", Flag::Wake),
                ],
            );
            p.choice([237, 416, 326, 48], "立即休眠", Cmd::DeviceSim(7), true)
        }
        Usb => {
            info(p, 91, "连接状态", usb);
            info(
                p,
                150,
                "UART 串口",
                if a.status.port.is_empty() {
                    "未连接"
                } else {
                    &a.status.port
                },
            );
            info(p, 209, "波特率", "921600");
            row(p, 268, "管理实体设备  ·  F9", Cmd::Device);
            switches(p, c, 297, 356, &[("设备断开后自动重连", Flag::Reconnect)]);
            row(p, 386, "重新连接模拟设备", Cmd::DeviceSim(3));
            row(p, 445, "模拟通信测试", Go(Test))
        }
        Privacy => {
            p.text(33, 91, 179, 17, FG, "显示模式");
            for (k, title) in config::PRIVACY.iter().enumerate() {
                p.choice(
                    [339 + 146 * k as i32, 70, 136, 42],
                    title,
                    Set(Change::Privacy(k)),
                    c.privacy == *title,
                )
            }
            switches(
                p,
                c,
                122,
                357,
                &[
                    ("显示任务名称", Flag::Title),
                    ("显示当前工作内容", Flag::Content),
                    ("显示示例文件名", Flag::Paths),
                    ("显示审批说明", Flag::Explain),
                ],
            );
            info(p, 387, "锁屏时隐藏任务内容", "始终开启");
            info(p, 446, "敏感字段过滤", "始终开启")
        }
        About => {
            info(
                p,
                91,
                "程序版本",
                format!("AI Monitor  V{}   /   Rust x64", crate::VERSION),
            );
            info(p, 150, "目标设备", "ESP32-S3  ·  4.3 英寸 IPS");
            info(p, 209, "逻辑分辨率", "800 × 480");
            info(
                p,
                268,
                "固件",
                if a.status.firmware.is_empty() {
                    "未连接开发板"
                } else {
                    &a.status.firmware
                },
            );
            info(p, 327, "通信协议", "v2  ·  JSON Lines");
            row(p, 386, "屏幕与通信测试", Go(Hardware));
            row(p, 445, "恢复本项目默认设置", Go(Reset))
        }
        Reset => {
            p.center(400, 164, 740, 23, FG, "恢复本程序默认设置？");
            p.center(
                400,
                213,
                758,
                16,
                SUB,
                "监测、连接与后台运行偏好将重置，隐私模式恢复为完整显示。",
            );
            p.center(
                400,
                249,
                740,
                15,
                SUB,
                "保留 Windows 当前的开机自启动选择。",
            );
            p.choice([174, 292, 210, 54], "取消", Cmd::Back, false);
            p.choice([415, 292, 210, 54], "恢复默认", Set(Change::Reset), true)
        }
        Hardware => {
            for (k, (s, v)) in [
                ("纯色测试", Solid(0)),
                ("触摸坐标", Touch),
                ("预览亮度", Display),
                ("通信测试", Test),
                ("字体显示", Fonts),
                ("刷新帧率", Fps),
            ]
            .into_iter()
            .enumerate()
            {
                p.button(
                    [22 + k as i32 % 2 * 384, 79 + k as i32 / 2 * 127, 370, 111],
                    s,
                    Go(v),
                    CARD,
                    FG,
                )
            }
        }
        Test => {
            for (n, label) in [
                "建立模拟连接",
                "回环消息确认",
                "时间字段",
                "中文任务内容",
                "触摸请求编码",
            ]
            .iter()
            .enumerate()
            {
                let y = 94 + n as i32 * 53;
                let (color, state) = match f.check.map(|v| v[n]) {
                    Some(true) => (TEAL, "通过"),
                    Some(false) => (RED, "失败"),
                    None => (MUTED, "待测试"),
                };
                p.dot(46, y, 8, color);
                p.text(74, y, 525, 17, FG, label);
                p.right(754, y, 148, 17, color, state)
            }
            p.text(
                30,
                369,
                730,
                15,
                SUB,
                "只测试内存中的 v2 消息编解码，不占用 USB 串口。",
            );
            p.choice([232, 402, 336, 51], "开始测试", Cmd::Test, true)
        }
        Solid(n) => {
            p.reset([0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0x888888][*n]);
            p.hit(
                [0, 0, 800, 480],
                Go(if *n < 5 { Solid(n + 1) } else { Hardware }),
            )
        }
        Fonts => {
            for (k, size) in [12, 14, 16, 18, 20, 24, 28].iter().enumerate() {
                p.text(
                    42,
                    95 + k as i32 * 54,
                    732,
                    *size,
                    FG,
                    format!("{size}px    显示测试  AI Monitor  0123456789  时区  待审批"),
                )
            }
        }
        Fps => {
            p.center(400, 196, 730, 50, BLUE, format!("{:.1} FPS", f.fps));
            p.center(400, 267, 732, 18, SUB, "电脑模拟窗口实际刷新率")
        }
        Touch => {
            for x in (0..800).step_by(40) {
                p.rect([x, 56, 1, 380], 0, LINE)
            }
            for y in (56..436).step_by(40) {
                p.line(0, y, 800)
            }
            for &(x, y) in &f.trail {
                p.dot(x, y, 3, BLUE)
            }
            p.text(
                32,
                458,
                722,
                18,
                FG,
                f.trail
                    .back()
                    .map(|(x, y)| format!("X   {x}      Y   {y}"))
                    .unwrap_or_else(|| "拖动以检查坐标".into()),
            );
            p.hit([0, 56, 800, 424], Cmd::Trace)
        }
        _ => {}
    }
}
