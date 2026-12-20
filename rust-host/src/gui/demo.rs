//! Deterministic examples. They never contact an AI service or run a tool.
use super::*;
use crate::model::Status::*;
pub const SCENES: [&str; 12] = [
    "单个软件工作",
    "五个同时工作",
    "全部完成",
    "全部退出",
    "普通审批",
    "高危审批",
    "多个审批",
    "审批过期",
    "多工作会话",
    "执行失败",
    "网络重试",
    "内容受限",
];
pub const DEVICES: [&str; 13] = [
    "拔出 USB",
    "重新插入",
    "仅断开通信",
    "恢复通信",
    "跟随系统",
    "模拟夏令时",
    "模拟跨天",
    "立即休眠",
    "唤醒屏幕",
    "模拟锁屏",
    "模拟解锁",
    "跟随熄屏",
    "跟随亮屏",
];
pub const STATES: [Status; 14] = [
    Run, Thinking, Generating, Done, Approve, Danger, Input, Retry, Stopped, Failed, Idle, Unknown,
    Silent, Error,
];
pub fn sample(i: usize, state: Status, n: usize, now: i64) -> Job {
    let mut j = Job::new(i, format!("demo-{i}-{n}"));
    j.source = MOCK;
    j.state = state;
    j.window = "窗口运行";
    if matches!(state, Idle | Unknown | Error) {
        return j;
    }
    j.key.start = now - 1000 * ([206, 78, 35, 336, 36][i] + 12 * n as i64);
    j.key.turn = format!("demo-{}", wire::random());
    j.updated = now;
    let names: [&[&str]; 5] = [
        &[
            "读取项目结构",
            "核对接口定义",
            "编写通信模块",
            "测试程序功能",
            "生成最终结果",
        ],
        &["读取显示配置", "修改配置文件", "检查运行结果"],
        &["分析文稿", "生成会议摘要", "核对要点", "整理格式"],
        &[
            "收集文件",
            "检查依赖",
            "核对目录",
            "分析模块",
            "汇总结果",
            "输出报告",
        ],
        &["扫描归档目录", "检查重复项", "归档旧文件", "生成清单"],
    ];
    j.steps = names[i]
        .iter()
        .map(|s| Step {
            label: s.to_string(),
            state: StepState::Todo,
        })
        .collect();
    progress(&mut j, [3, 2, 2, 6, 2][i], names[i].len());
    j.tools = Some(16 + i as u64);
    j.tokens = Some(12680 + i as u64 * 430);
    j.model = ["GPT-6", "DeepSeek", "Doubao", "Kimi", "WorkBuddy"][i].into();
    let task = [
        "开发桌面监控程序",
        "更新配置文件",
        "整理会议要点",
        "分析项目文件",
        "整理归档目录",
    ][i];
    j.title = if n == 0 {
        [
            "正在编写通信模块",
            "更新配置文件",
            "正在生成会议摘要",
            "分析项目文件",
            "正在整理归档目录",
        ][i]
            .into()
    } else {
        format!("{task} · 会话 {}", n + 1)
    };
    if state.request() {
        let (kind, text) = match state {
            Input => (Kind::Input, "请选择希望生成的内容格式"),
            Danger => (Kind::Danger, "批量删除旧归档，仅用于测试长按确认。"),
            _ => (
                Kind::Approval,
                "更新 monitor.json 中的界面布局与文字大小，并检查新配置是否有效。",
            ),
        };
        j.request(Request {
            id: format!("mock-{}", wire::random()),
            at: now - 36_000,
            kind,
            labels: vec![(0, text.into())],
            incomplete: vec![],
        });
        j.overlay();
        j.title = match state {
            Input => "等待选择内容格式",
            Danger => "请求批量删除归档文件",
            _ => "请求修改显示配置",
        }
        .into();
    } else if state.terminal() {
        j.finish(now, state);
        if state == Done {
            j.title = format!("{task} · 已完成")
        }
    } else if state == Retry {
        j.title = "连接中断，正在重新尝试".into()
    } else if state == Silent {
        j.stale = true;
        j.updated = now - 60_000;
        j.key.start = j.start().min(j.updated)
    }
    j
}
pub fn progress(j: &mut Job, step: usize, total: usize) {
    j.steps.resize_with(total, Step::default);
    j.total = total;
    j.step = if j.state == Done {
        total
    } else {
        step.max(1).min(total)
    };
    for (k, s) in j.steps.iter_mut().enumerate() {
        if s.label.is_empty() {
            s.label = format!("任务步骤 {}", k + 1)
        }
        s.state = if k + 1 < j.step || j.state == Done {
            StepState::Done
        } else if k + 1 == j.step {
            StepState::Run
        } else {
            StepState::Todo
        }
    }
}
pub fn groups(now: i64) -> Groups {
    std::array::from_fn(|i| vec![sample(i, [Run, Approve, Generating, Done, Idle][i], 0, now)])
}
pub fn scene(d: &mut Dashboard, ui: &mut Full, n: usize, now: i64, tick: u64) {
    if !d.demo {
        return;
    }
    let i = ui.which;
    ui.page = Page::Home;
    ui.scroll = 0;
    ui.queue = 0;
    ui.opened = None;
    ui.check = None;
    d.invalidate();
    d.offline = false;
    d.groups = groups(now);
    d.cycles = Default::default();
    if matches!(n, 1 | 2 | 4..=7) {
        d.groups = std::array::from_fn(|k| vec![sample(k, if n == 2 { Done } else { Run }, 0, now)])
    }
    match n {
        0 => {
            d.groups = Default::default();
            d.groups[i] = vec![sample(i, Run, 0, now)]
        }
        3 => d.groups = Default::default(),
        4..=6 => {
            d.groups[i] = vec![sample(i, if n == 5 { Danger } else { Approve }, 0, now)];
            if n == 6 {
                for (delta, s) in [(1, Danger), (2, Approve)] {
                    let k = (i + delta) % 5;
                    d.groups[k] = vec![sample(k, s, 0, now)]
                }
                ui.page = Page::Queue
            } else if let Some(item) = d.items().first() {
                ui.page = Page::Request(item.clone())
            }
        }
        7 => {
            d.groups[i] = vec![sample(i, Approve, 0, now)];
            ui.expire = Some((d.groups[i][0].key.clone(), tick + 2200));
            if let Some(q) = d.items().first() {
                ui.page = Page::Request(q.clone())
            }
        }
        8..=11 => {
            d.groups[i] = if n == 8 {
                [Run, Approve, Done]
                    .iter()
                    .enumerate()
                    .map(|(k, &s)| sample(i, s, k, now))
                    .collect()
            } else {
                vec![sample(i, [Failed, Retry, Run][n - 9], 0, now)]
            };
            if n == 11 {
                let j = &mut d.groups[i][0];
                j.title.clear();
                progress(j, 0, 0)
            }
            if d.cfg.watch[i] {
                ui.page = Page::Detail(d.groups[i][0].key.clone())
            }
        }
        _ => {}
    }
    d.rotate(tick, true, None)
}
pub fn loopback() -> [bool; 5] {
    use serde_json::json;
    let frame = |seq, cmd, data| {
        let raw = wire::encode(seq, cmd, &data).ok()?;
        let mut decoder = wire::Decoder::default();
        let mut out = vec![];
        for bytes in raw.chunks(3) {
            out.extend(decoder.feed(bytes))
        }
        out.pop()?
            .ok()
            .filter(|f| f.seq == seq && f.cmd == cmd && f.data == data)
    };
    let text = "正在执行 · 测试中文";
    let touch = json!({"action":"PAGE","target":"test","value":1,"rev":2});
    [
        frame(1, "HELLO", json!({"boot":"1234abcd","link":"12345678"})).is_some(),
        frame(2, "ACK", json!({"ack":1})).is_some_and(|f| f.data["ack"] == 1),
        frame(3, "CLOCK", json!({"time":"23:59:59","zone":"UTC+08:00"})).is_some(),
        frame(4, "LABEL", json!({"title":text})).is_some_and(|f| f.data["title"] == text),
        frame(5, "TOUCH", touch)
            .and_then(|f| wire::Touch::parse(&f.data))
            .is_some_and(|e| e.action == wire::Action::Page && e.value == 1 && e.rev == 2),
    ]
}
