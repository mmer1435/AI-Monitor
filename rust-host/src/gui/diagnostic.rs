//! Compare the actual home renderer and a separate serialized snapshot with
//! the selected task. This is a local projection check, not a panel readback.
use super::*;
use crate::audit::Projection;
pub(super) fn measure(a: &mut Host, canvas: &mut Canvas, icons: &mut Icons) {
    let Some(f) = &a.ui else { return };
    let Some(audit) = &f.audit else { return };
    if audit.paused
        || a.d.demo
        || a.d.locked
        || !a.d.interactive()
        || audit.projected[0].at > 0
            && a.now - audit.projected[0].at < 500
            && a.now >= audit.projected[0].at
    {
        return;
    }
    canvas.reset(BG);
    screen::home(a, f, canvas, icons);
    let packet = View::default().snapshot(&a.d, a.now, a.tick);
    let copy = wire::encode(1, "FULL_SYNC", &packet)
        .ok()
        .and_then(|v| serde_json::from_slice::<serde_json::Value>(&v).ok());
    let audit = a.ui.as_mut().unwrap().audit.as_mut().unwrap();
    for i in 0..5 {
        let expected =
            a.d.current(i)
                .filter(|_| a.d.cfg.watch[i])
                .map_or("—", |j| j.state.label());
        let preview = canvas.displayed[i].unwrap_or("—");
        let wire_label = copy
            .as_ref()
            .and_then(|v| v["data"]["apps"].as_array())
            .and_then(|cards| cards.iter().find(|c| c["id"] == i))
            .and_then(|c| c["status"].as_str());
        let usb = if copy.is_none() {
            "编码失败"
        } else if wire_label == Some(expected) {
            expected
        } else if wire_label.is_none() {
            "—"
        } else {
            "状态差异"
        };
        let prev = &audit.projected[i];
        let consecutive = if preview == expected && usb == expected {
            0
        } else if (prev.selected, prev.preview, prev.usb) == (expected, preview, usb) {
            prev.consecutive.saturating_add(1)
        } else {
            1
        };
        audit.projected[i] = Projection {
            at: a.now,
            selected: expected,
            preview,
            usb,
            consecutive,
        };
    }
}
fn label(v: &str) -> &str {
    if v.is_empty() {
        "—"
    } else {
        v
    }
}
pub(super) fn panel(a: &Host, p: &mut Canvas) {
    let Some(f) = &a.ui else { return };
    let Some(diag) = &f.audit else { return };
    let w = p.w;
    let h = p.h;
    p.reset(0x10151e);
    let limited = a.host_lock || a.d.locked || a.d.offline || a.d.asleep || f.supply != Supply::On;
    p.bold(23, 30, 232, 21, FG, "F8   交叉比对");
    let blocked = a.d.demo || limited;
    for (k, (title, cmd)) in [
        (
            if f.audit_detail {
                "返回比对"
            } else {
                "轮询指标"
            },
            Cmd::AuditPage,
        ),
        (
            if diag.record() {
                "停止记录"
            } else {
                "本机记录"
            },
            if blocked { Cmd::None } else { Cmd::Record },
        ),
        (
            if diag.paused { "继续" } else { "暂停" },
            if limited { Cmd::None } else { Cmd::Pause },
        ),
        (
            "立即核对",
            if blocked || diag.paused {
                Cmd::None
            } else {
                Cmd::Force
            },
        ),
        ("导出报告", if blocked { Cmd::None } else { Cmd::Export }),
        ("关闭", Cmd::Cancel),
    ]
    .into_iter()
    .enumerate()
    {
        p.choice([w - 578 + 93 * k as i32, 12, 87, 36], title, cmd, k == 5)
    }
    if limited {
        p.center(w / 2, h / 2, w - 80, 18, SUB, "当前已暂停核对和导出");
        return;
    }
    let metrics = &diag.health;
    p.text(23,70,w-48,14,if blocked{GOLD}else{SUB},if a.d.demo{"演示数据不参与本机复核".into()}else if diag.paused{"已暂停独立复核，主监测继续运行".into()}else{
  format!("已核对 {} 轮    ·    来源差异 {} 次    ·    工作集 {:.1} MB    私有提交 {:.1} MB    CPU {:.2}%    线程 {}    句柄 {}",
  diag.rounds,diag.diff,metrics.bytes.working as f64/1e6,metrics.bytes.private as f64/1e6,metrics.cpu_pct,metrics.bytes.threads,metrics.bytes.handles)
 });
    let header = if f.audit_detail {
        [
            "应用",
            "已扫描",
            "耗时 / ms",
            "最长 / ms",
            "迟到",
            "已解析",
            "监听",
        ]
    } else {
        [
            "应用",
            "来源复核",
            "本机采集",
            "首页绘制",
            "模拟 USB",
            "核对结果",
            "会话数",
        ]
    };
    let width = (w - 40) / 7;
    p.rect([18, 96, w - 36, 249], 12, CARD);
    for (k, title) in header.into_iter().enumerate() {
        p.center(
            20 + width / 2 + width * k as i32,
            115,
            width - 4,
            14,
            SUB,
            title,
        )
    }
    for (i, &name) in NAMES.iter().enumerate() {
        let y = 154 + i as i32 * 41;
        p.line(29, y - 19, w - 58);
        let row = &diag.rows[i];
        let proj = &diag.projected[i];
        let s = diag.stats[i];
        let streak = diag.streak[i].max(proj.consecutive);
        let summary = if proj.consecutive > 0 {
            "展示差异"
        } else {
            label(row.match_state)
        };
        let cells = if f.audit_detail {
            [
                name.into(),
                s.scans.to_string(),
                s.last_ms.to_string(),
                s.max_ms.to_string(),
                s.late.to_string(),
                s.parsed.to_string(),
                if s.watching {
                    "已启用"
                } else if s.running {
                    "轮询"
                } else {
                    "—"
                }
                .into(),
            ]
        } else {
            [
                name.into(),
                label(row.reference).into(),
                label(proj.selected).into(),
                label(proj.preview).into(),
                label(proj.usb).into(),
                summary.into(),
                row.count.to_string(),
            ]
        };
        for (k, text) in cells.iter().enumerate() {
            let color = if k != 5 || f.audit_detail {
                FG
            } else if streak >= 2 {
                RED
            } else if summary == "一致" {
                TEAL
            } else {
                GOLD
            };
            p.center(
                20 + width / 2 + width * k as i32,
                y,
                width - 4,
                if w < 900 { 13 } else { 15 },
                color,
                text,
            );
        }
    }
    let s = &a.status;
    p.text(
        23,
        371,
        w - 48,
        14,
        SUB,
        format!(
            "USB {}   ·   发送 {}   接收 {}   重试 {}   拒绝 {}   板端丢弃 {}     {}",
            s.state.label(),
            s.tx,
            s.rx,
            s.retries,
            s.rejected,
            s.drops,
            if s.reject.is_empty() {
                s.reason
            } else {
                s.reject
            }
        ),
    );
    p.bold(
        23,
        407,
        w - 48,
        16,
        FG,
        format!(
            "状态变化记录   {} / 2500    ·    最近 4 条",
            diag.changes.len()
        ),
    );
    if diag.changes.is_empty() {
        p.text(23, 450, w - 50, 15, MUTED, "等待监测数据")
    }
    for (k, (t, r)) in diag.changes.iter().rev().take(4).enumerate() {
        let y = 440 + 27 * k as i32;
        let time = win::result_time(*t);
        p.text(23,y,w-48,14,SUB,format!("{time}      {}      采集 {}      来源 {}      {}      {} 会话     审批 {}   选择 {}",r.name,r.app_state,r.reference,r.match_state,r.count,r.approval,r.input));
    }
    p.line(21, 548, w - 42);
    p.text(
        23,
        572,
        w - 46,
        14,
        if diag.notice.is_empty() { MUTED } else { BLUE },
        if diag.notice.is_empty() {
            "连续两轮相同差异标红。模拟 USB 只核对发送前数据，实体屏以设备确认和实际显示为准。"
        } else {
            &diag.notice
        },
    )
}
