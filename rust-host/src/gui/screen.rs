//! The preview draws the same sanitized data as the independent device view.
use super::*;
use crate::{dashboard::CHOICES, usb::view::commas};

fn field(j: &Job) -> &'static str {
    if j.stale {
        "原任务"
    } else if j.previous {
        "上次任务"
    } else if matches!(j.state, Status::Opened | Status::Error) {
        "监测信息"
    } else {
        "当前任务"
    }
}
fn count(j: &Job, c: &Settings) -> String {
    if c.privacy != "仅状态" && c.options[j.app()][1] && !j.stale && j.total > 0 {
        format!("{}/{}", j.step, j.total)
    } else {
        String::new()
    }
}
fn progress(p: &mut Canvas, j: &Job, c: &Settings, x: i32, y: i32, w: i32) {
    let steps = count(j, c);
    if steps.is_empty() {
        return;
    }
    let bar = w - 80;
    let done = j
        .steps
        .iter()
        .filter(|s| s.state == StepState::Done)
        .count()
        .min(j.total);
    p.rect([x, y - 4, bar, 8], 4, 0x2e394b);
    if done > 0 {
        p.rect(
            [x, y - 4, (bar * done as i32 / j.total as i32).max(8), 8],
            4,
            j.state.color(),
        )
    }
    p.right(x + w, y, 74, 17, FG, steps)
}
pub(super) fn home(a: &Host, f: &Full, p: &mut Canvas, logos: &mut Icons) {
    let d = &a.d;
    let c = &d.cfg;
    let time = win::clock(c, a.now, d.mock_clock);
    p.bold(20, 25, 152, 21, FG, "AI Monitor");
    p.rect(
        [152, 12, 58, 28],
        8,
        if d.demo { 0x182d4b } else { 0x193b35 },
    );
    p.center(
        181,
        26,
        58,
        14,
        if d.demo { BLUE } else { TEAL },
        if d.demo { "模拟" } else { "本机" },
    );
    let label = if a.status.state.connected() {
        "USB 已连接"
    } else if d.demo {
        "USB 模拟连接"
    } else {
        "本机监测"
    };
    p.text(
        229,
        25,
        216,
        14,
        SUB,
        format!("{label}    {:.1} FPS", f.fps),
    );
    let tw = if c.h24 { 117 } else { 159 };
    p.right(778, 25, tw, 22, FG, &time.time);
    p.right(774 - tw, 25, 325 - tw, 14, SUB, &time.zone);
    p.line(16, 424, 768);
    let requests = d.items();
    for (n, (label, page)) in [
        ("首页", Page::Home),
        (if d.demo { "待审批" } else { "待处理" }, Page::Queue),
        ("设置", Page::Settings),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 132 + n as i32 * 266;
        let color = if n == 0 { BLUE } else { SUB };
        p.center(x, 451, 104, 17, color, label);
        let left = x - if n == 1 { 56 } else { 48 };
        match n {
            0 => {
                for dx in [0, 10] {
                    for dy in [0, 10] {
                        p.rect([left + dx, 443 + dy, 7, 7], 2, color)
                    }
                }
            }
            1 => {
                p.rect([left, 442, 16, 20], 3, color);
                p.rect([left + 1, 443, 14, 18], 2, BG);
                for y in [447, 452, 457] {
                    p.rect([left + 4, y, 8, 1], 0, color)
                }
                if !requests.is_empty() {
                    p.rect([x + 36, 441, 34, 22], 10, 0x493a20);
                    p.center(x + 53, 451, 33, 14, GOLD, requests.len().to_string())
                }
            }
            _ => {
                for (y, dx) in [(445, 6), (451, 14), (457, 9)] {
                    p.rect([left, y, 19, 2], 1, color);
                    p.rect([left + dx - 2, y - 2, 5, 6], 2, color)
                }
            }
        }
        p.hit(
            [266 * n as i32, 425, if n == 2 { 268 } else { 266 }, 55],
            Cmd::Page(page),
        )
    }
    let n = d.visible().count();
    if n == 0 {
        if c.clock {
            p.center(400, 136, 730, 19, BLUE, time.zone);
            p.center(400, 204, 770, 76, FG, time.time);
            p.center(400, 277, 730, 22, SUB, time.date);
        }
        p.center(
            400,
            if c.clock { 350 } else { 218 },
            711,
            17,
            MUTED,
            if a.live.as_ref().is_some_and(|m| m.probe_error) {
                "无法读取应用列表，正在重试"
            } else if a.live.as_ref().is_some_and(|m| !m.ready()) {
                "正在检测应用…"
            } else {
                "当前没有运行中的 AI"
            },
        );
        return;
    }
    for (idx, i) in d.visible().enumerate() {
        let top = 52 + (idx * 370 / n) as i32;
        let h = 52 + ((idx + 1) * 370 / n) as i32 - top - 6;
        let mid = top + h / 2;
        let size = [0, 112, 80, 64, 52, 44][n];
        let fs = i32::from(c.font) * 2;
        let j = d.current(i).unwrap();
        let s = j.state;
        p.displayed[i] = Some(s.label());
        let accent = s.color();
        let opt = c.options[i];
        p.rect(
            [12, top, 776, h],
            12,
            if s == Status::Danger {
                0x50303c
            } else {
                0x202734
            },
        );
        p.rect([13, top + 1, 774, h - 2], 11, CARD);
        p.hit([12, top, 776, h], Cmd::Open(j.key.clone()));
        let light = |p: &mut Canvas, sy| {
            p.lamp(494, sy, [0, 10, 9, 8, 7, 7][n], s, a.tick, c.pulse);
            p.bold(
                514,
                sy,
                111,
                (if n <= 3 { 18 } else { 16 }) + fs,
                accent,
                s.label(),
            )
        };
        if s == Status::Idle {
            p.icon(logos, i, 35 + size / 2, mid, size);
            p.bold(
                55 + size,
                mid,
                380 - size,
                (if n <= 2 { 26 } else { 20 }) + fs,
                FG,
                NAMES[i],
            );
            light(p, mid);
            continue;
        }
        let index = d.cycles[i].index(&d.groups[i]);
        let number = d.groups[i].len();
        let mut title = j.summary(c.content(i));
        if j.stale {
            title = format!("最后更新 {}   ·   {title}", win::result_time(j.stamp()))
        }
        let sy;
        if n == 1 {
            sy = top + 83;
            p.icon(logos, i, 108, top + 91, 112);
            p.bold(200, top + 60, 270, 34, FG, NAMES[i]);
            if number > 1 {
                p.text(
                    200,
                    top + 115,
                    272,
                    17,
                    SUB,
                    format!("工作会话  {}/{number}", index + 1),
                )
            } else if c.privacy != "仅状态" {
                p.text(200, top + 115, 270, 17, SUB, j.source)
            }
            p.line(44, top + 168, 710);
            p.text(48, top + 209, 96, 17, SUB, field(j));
            p.bold(155, top + 209, 572, 21 + fs, FG, title);
            progress(p, j, c, 48, top + 276, 705);
            if c.privacy != "仅状态" {
                if let Some(v) = j.tools {
                    p.text(48, top + 323, 346, 16, SUB, format!("工具调用    {v} 次"))
                }
                if let Some(v) = j.tokens.filter(|_| opt[3]) {
                    p.right(
                        748,
                        top + 323,
                        346,
                        17,
                        SUB,
                        format!("Token    {}", commas(v)),
                    )
                }
            }
        } else {
            p.icon(logos, i, 35 + size / 2, mid, size);
            let x = 55 + size;
            sy = mid - [0, 0, 42, 20, 16, 13][n];
            let ty = mid + [0, 0, 4, 19, 16, 13][n];
            p.bold(x, sy, 232, (if n < 4 { 24 } else { 20 }) + fs, FG, NAMES[i]);
            if number > 1 {
                let bx = (x + [102, 78, 70, 139, 166][i] + fs * 5).min(391);
                p.rect([bx, sy - 11, 67, 23], 6, SOFT);
                p.center(bx + 33, sy, 63, 14, BLUE, format!("{}/{number}", index + 1))
            }
            let progress_value = count(j, c);
            p.text(
                x,
                ty,
                if n >= 3 && !progress_value.is_empty() {
                    648 - x
                } else {
                    739 - x
                },
                (if n <= 3 { 18 } else { 15 }) + fs,
                SUB,
                title,
            );
            if n >= 3 {
                p.right(741, ty, 85, 17 + fs, accent, progress_value)
            } else {
                progress(p, j, c, x, top + h - 39, 739 - x)
            }
        }
        light(p, sy);
        if opt[2] && !j.stale {
            p.right(
                744,
                sy,
                118,
                if n < 4 { 21 } else { 18 },
                FG,
                j.elapsed(a.now),
            )
        }
        p.center(766, mid, 22, 24, MUTED, "›");
        if let Some(item) = requests.iter().find(|q| q.key == j.key && !q.stale()) {
            p.hit([468, sy - 23, 156, 46], Cmd::Request(item.clone()))
        }
    }
}

fn decision(a: &Host, p: &mut Canvas, item: &Item, inline: bool) {
    let d = &a.d;
    if !d.demo {
        p.text(30, 434, 493, 16, SUB, "真实请求请在原软件中处理");
        if let Some(j) = d.find(&item.key).filter(|j| d.can_focus(j)) {
            p.choice(
                [530, 401, 244, 61],
                if item.kind == "input" {
                    "在原应用回答"
                } else {
                    "在原应用审批"
                },
                Cmd::Focus(j.key.clone()),
                true,
            )
        }
        return;
    }
    if !d.can_decide(item) {
        p.center(400, 434, 720, 16, SUB, "请求内容已隐藏，模拟操作不可用");
        return;
    }
    if item.kind == "input" {
        for (k, title) in CHOICES.iter().enumerate() {
            p.choice(
                [26 + 253 * k as i32, 403, 242, 59],
                title,
                Cmd::Decide(item.clone(), k as i32 + 1),
                k == 0,
            )
        }
        return;
    }
    let held = a
        .down
        .as_ref()
        .filter(|h| item.high && h.hit.cmd == Cmd::Decide(item.clone(), 1) && h.epoch == d.epoch)
        .map(|h| a.tick.saturating_sub(h.at));
    let label = if let Some(t) = held {
        if t >= 1500 {
            "松开允许".to_string()
        } else {
            format!("继续按住 {:.1} 秒", 1.5 - t as f64 / 1000.)
        }
    } else if item.high {
        "长按 1.5 秒允许".into()
    } else {
        "本次允许".into()
    };
    let w = if inline { 367 } else { 241 };
    p.button(
        [26, 403, w, 60],
        label,
        Cmd::Decide(item.clone(), 1),
        if item.high { 0x822e40 } else { PRIMARY },
        FG,
    );
    p.button(
        [if inline { 407 } else { 280 }, 403, w, 60],
        "拒绝",
        Cmd::Decide(item.clone(), 0),
        SOFT,
        RED,
    );
    if !inline {
        p.choice([533, 403, 241, 60], "稍后", Cmd::Page(Page::Home), false)
    }
    if let Some(t) = held {
        p.rect(
            [38, 455, ((w - 24) as u64 * t.min(1500) / 1500) as i32, 3],
            1,
            FG,
        )
    }
}
fn details(a: &Host, f: &Full, p: &mut Canvas, icons: &mut Icons, key: &Key) {
    let d = &a.d;
    let Some(j) = d.find(key) else { return };
    let i = key.app;
    let n = d.groups[i].len();
    let pos = d.groups[i].iter().position(|x| x.key == *key).unwrap_or(0) + 1;
    let title = if n > 1 {
        format!("{}   {pos}/{n}", NAMES[i])
    } else {
        NAMES[i].into()
    };
    p.header(
        &title,
        if n > 1 {
            Cmd::Next(key.clone())
        } else {
            Cmd::None
        },
    );
    p.icon(icons, i, if n > 1 { 262 } else { 290 }, 27, 30);
    let c = &d.cfg;
    let opt = c.options[i];
    let fs = i32::from(c.font) * 2;
    p.text(33, 92, 112, 17, SUB, field(j));
    p.bold(151, 92, 616, 20 + fs, FG, j.summary(c.content(i)));
    p.text(
        33,
        138,
        112,
        17,
        SUB,
        if j.previous {
            "任务结果"
        } else {
            "当前状态"
        },
    );
    p.lamp(161, 138, 8, j.state, a.tick, c.pulse);
    p.bold(183, 138, 142, 19, j.state.color(), j.state.label());
    if !j.window.is_empty() {
        p.text(330, 138, 197, 16, SUB, format!("窗口状态  {}", j.window))
    }
    if j.stale {
        p.right(
            767,
            138,
            236,
            16,
            SUB,
            format!("最后更新  {}", win::result_time(j.stamp())),
        )
    }
    let mut stats = vec![];
    let elapsed = j.elapsed(a.now);
    if opt[2] && !elapsed.is_empty() {
        stats.push(("工作时间", elapsed))
    }
    if c.privacy != "仅状态" {
        if let Some(t) = j.tools {
            stats.push(("工具调用", format!("{t} 次")))
        }
        if let Some(t) = j.tokens.filter(|_| opt[3]) {
            stats.push(("Token", commas(t)))
        }
        if !j.model.is_empty() {
            stats.push(("当前模型", j.model.clone()))
        }
    }
    for (n, (k, val)) in stats.iter().enumerate() {
        let x = 32 + 190 * n as i32;
        p.text(x, 187, 170, 14, MUTED, k);
        p.bold(x, 215, 174, 17, FG, val)
    }
    p.line(28, 243, 743);
    if j.stale {
        if let Some((id, desc)) = d
            .review(j)
            .filter(|(_, s)| !s.contains("monitor.json") || c.full())
        {
            if p.wrap([42, 273, 706, 132], 20, FG, desc) {
                p.read = Some(id);
                p.center(400, 434, 722, 16, SUB, "待复核，返回后收起此条本地提醒")
            } else {
                p.center(400, 434, 722, 16, SUB, "说明未完整显示，请在原软件中核实")
            }
            return;
        }
        p.center(400, 335, 720, 21, FG, j.state.label());
        p.center(
            400,
            384,
            720,
            16,
            SUB,
            "目前仅显示上次记录，请在原软件中核实",
        );
        return;
    }
    if d.demo || d.can_focus(j) {
        p.hit([0, 243, 800, 237], Cmd::Focus(key.clone()))
    }
    if let Some(q) = d.items().iter().find(|q| q.key == *key && !q.stale()) {
        let color = if q.high { RED } else { GOLD };
        p.rect([26, 256, 748, 130], 12, CARD);
        p.bold(
            46,
            280,
            361,
            15,
            color,
            if q.kind == "input" {
                "等待输入"
            } else if d.demo {
                "模拟审批"
            } else {
                "审批请求"
            },
        );
        p.right(
            750,
            280,
            300,
            15,
            color,
            format!("等待   {}", duration(a.now - q.at)),
        );
        p.wrap([46, 303, 695, 76], 18, FG, q.desc(c));
        decision(a, p, q, true);
    } else if !j.steps.is_empty() && opt[1] && c.content(i) {
        let offset = f.scroll.min(j.steps.len().saturating_sub(5));
        for (k, s) in j.steps.iter().skip(offset).take(5).enumerate() {
            let y = 269 + k as i32 * 46;
            match s.state {
                StepState::Todo => {
                    p.dot(45, y, 8, MUTED);
                    p.dot(45, y, 6, BG)
                }
                StepState::Run => p.lamp(45, y, 8, Status::Run, a.tick, c.pulse),
                StepState::Done => p.lamp(45, y, 8, Status::Done, a.tick, c.pulse),
            }
            p.text(
                74,
                y,
                675,
                18 + fs,
                if s.state == StepState::Todo { SUB } else { FG },
                &s.label,
            )
        }
        if j.steps.len() > 5 {
            p.rect([783, 256, 4, 208], 2, LINE);
            p.rect(
                [
                    783,
                    256 + (208 * offset / j.steps.len()) as i32,
                    4,
                    (1040 / j.steps.len()).max(4) as i32,
                ],
                2,
                MUTED,
            )
        }
    } else {
        p.center(400, 337, 720, 22, FG, j.summary(c.content(i)));
        if c.privacy != "仅状态" {
            p.center(400, 384, 720, 15, SUB, j.source)
        }
    }
}
fn queue(a: &Host, f: &Full, p: &mut Canvas, icons: &mut Icons) {
    let d = &a.d;
    let items = d.items();
    let total = items.len();
    p.header(
        &if total > 4 {
            format!("待处理    {}/{}", f.queue + 1, total.div_ceil(4))
        } else {
            format!("待处理   {total}")
        },
        if total > 4 { Cmd::NextQueue } else { Cmd::None },
    );
    if total == 0 {
        p.center(400, 237, 720, 21, SUB, "暂无待处理请求")
    }
    for (idx, item) in items.iter().skip(4 * f.queue).take(4).enumerate() {
        let i = item.key.app;
        let Some(j) = d.find(&item.key) else { continue };
        let y = 65 + 103 * idx as i32;
        p.rect([15, y, 770, 95], 12, CARD);
        p.icon(icons, i, 66, y + 47, 53);
        p.bold(120, y + 29, 177, 20, FG, NAMES[i]);
        if d.groups[i].len() > 1 {
            let index = d.groups[i]
                .iter()
                .position(|s| s.key == item.key)
                .unwrap_or(0);
            p.text(
                300,
                y + 29,
                126,
                15,
                SUB,
                format!("会话 {}/{}", index + 1, d.groups[i].len()),
            )
        }
        p.text(120, y + 65, 597, 16, SUB, item.desc(&d.cfg));
        if item.stale() {
            p.right(735, y + 29, 300, 17, GOLD, "待复核   ·   仅供查看")
        } else {
            p.lamp(492, y + 29, 7, j.state, a.tick, false);
            p.bold(514, y + 29, 111, 17, j.state.color(), j.state.label());
            p.right(735, y + 29, 109, 19, FG, duration(a.now - item.at))
        }
        p.center(757, y + 47, 24, 22, SUB, "›");
        p.hit([15, y, 770, 95], Cmd::Request(item.clone()))
    }
}
fn request(a: &Host, p: &mut Canvas, icons: &mut Icons, q: &Item) {
    let d = &a.d;
    let list = d.items();
    let req: Vec<_> = list.iter().filter(|v| !v.stale()).collect();
    let i = q.key.app;
    let Some(j) = d.find(&q.key) else { return };
    let input = q.kind == "input";
    p.header(
        if input {
            "等待输入"
        } else {
            "审批请求"
        },
        if req.len() > 1 {
            Cmd::NextRequest(q.clone())
        } else {
            Cmd::None
        },
    );
    p.icon(icons, i, 63, 109, 54);
    p.bold(109, 101, 384, 24, FG, NAMES[i]);
    p.text(
        110,
        132,
        360,
        14,
        BLUE,
        if d.demo {
            "模拟请求"
        } else {
            "本机请求 · 只读"
        },
    );
    p.lamp(584, 94, 8, j.state, a.tick, false);
    p.bold(
        606,
        94,
        180,
        18,
        j.state.color(),
        format!("等待  {}", duration(a.now - q.at)),
    );
    if req.len() > 1 {
        p.right(
            747,
            133,
            164,
            17,
            SUB,
            format!(
                "{}/{}",
                req.iter().position(|v| **v == *q).unwrap_or(0) + 1,
                req.len()
            ),
        )
    }
    p.text(35, 181, 118, 17, SUB, "请求类型");
    p.bold(
        157,
        181,
        610,
        18,
        if q.high { RED } else { FG },
        if input {
            "用户选择或回答"
        } else if q.high {
            "高危操作"
        } else {
            "操作确认"
        },
    );
    p.text(35, 223, 118, 17, SUB, "当前任务");
    p.text(157, 223, 600, 18, FG, j.summary(d.cfg.content(i)));
    p.rect([26, 255, 748, 136], 12, CARD);
    p.text(46, 281, 634, 16, SUB, "请求说明");
    p.wrap([46, 306, 680, 78], 18, FG, q.desc(&d.cfg));
    if d.demo || d.can_focus(j) {
        p.center(744, 323, 22, 20, BLUE, "›");
        p.hit([0, 248, 800, 232], Cmd::Focus(q.key.clone()))
    }
    decision(a, p, q, false)
}
pub(super) fn paint(a: &Host, f: &Full, p: &mut Canvas, icons: &mut Icons) {
    let d = &a.d;
    p.reset(BG);
    if d.locked || d.asleep || f.supply == Supply::Off {
        p.reset(0);
        if !d.locked && d.cfg.wake && f.supply == Supply::On {
            p.hit([0, 0, 800, 480], Cmd::DeviceSim(8))
        }
    } else if let Supply::Boot(t) = f.supply {
        let elapsed = a.tick.saturating_sub(t);
        p.center(400, 211, 550, 32, FG, "AI Monitor");
        p.center(
            400,
            263,
            520,
            16,
            SUB,
            if elapsed < 600 {
                "正在启动"
            } else {
                "正在同步电脑状态"
            },
        );
        p.rect([278, 302, 244, 5], 2, LINE);
        p.rect(
            [278, 302, (elapsed * 244 / 1200).min(244) as i32, 5],
            2,
            BLUE,
        )
    } else if d.offline && !matches!(f.page, Page::Usb | Page::Test) {
        p.lamp(400, 145, 12, Status::Failed, a.tick, false);
        p.center(400, 202, 700, 24, FG, "模拟连接中断");
        p.center(
            400,
            250,
            666,
            17,
            SUB,
            format!(
                "等待恢复    {}",
                duration(a.tick.saturating_sub(f.off_at) as i64)
            ),
        );
        p.choice([184, 311, 210, 50], "重新连接", Cmd::DeviceSim(3), true);
        p.choice([405, 311, 210, 50], "连接设置", Cmd::Page(Page::Usb), false)
    } else {
        match &f.page {
            Page::Home => home(a, f, p, icons),
            Page::Detail(k) => details(a, f, p, icons, k),
            Page::Queue => queue(a, f, p, icons),
            Page::Request(q) => request(a, p, icons, q),
            Page::Exited(i, t) => {
                p.icon(icons, *i, 400, 156, 76);
                p.center(400, 240, 690, 25, FG, format!("{} 已退出", NAMES[*i]));
                p.center(
                    400,
                    298,
                    621,
                    17,
                    SUB,
                    format!(
                        "{} 秒后返回主界面",
                        t.saturating_sub(a.tick).div_ceil(1000).max(1)
                    ),
                );
                p.hit([0, 0, 800, 480], Cmd::Page(Page::Home))
            }
            page => super::settings::paint(a, f, p, icons, page),
        }
    }
    p.adjust(
        if matches!(f.page, Page::Solid(_)) {
            100
        } else {
            d.cfg.bright
        },
        d.cfg.rotate,
    );
}
