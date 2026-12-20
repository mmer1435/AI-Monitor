//! Protocol v2. Strict flat device input. Only navigation can survive a
//! telemetry-only revision, and only while the original target is continuous.
use crate::config::Object;
use serde::Deserialize;
use serde_json::{json, Value as V};
use std::{
    collections::{HashSet, VecDeque},
    io,
};
pub const MAX: usize = 8192;
pub fn random() -> u64 {
    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(handle: *mut std::ffi::c_void, p: *mut u8, n: u32, flags: u32) -> i32;
    }
    let mut raw = [0u8; 8];
    if unsafe { BCryptGenRandom(std::ptr::null_mut(), raw.as_mut_ptr(), 8, 2) } != 0 {
        use std::hash::{BuildHasher, Hasher};
        return std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish();
    }
    u64::from_le_bytes(raw)
}
pub fn encode(seq: u32, cmd: &str, data: &V) -> io::Result<Vec<u8>> {
    if !data.is_object() || !name(cmd) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut line = serde_json::to_vec(&json!({"v":2,"seq":seq,"cmd":cmd,"data":data}))?;
    if line.len() > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    line.push(b'\n');
    Ok(line)
}
fn name(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.as_bytes()[0].is_ascii_uppercase()
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}
fn token(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
pub fn number(v: &V) -> Option<u32> {
    u32::try_from(v.as_u64()?).ok()
}
pub fn rev(v: &V) -> u32 {
    number(&v["rev"]).unwrap_or_default()
}
pub fn snapshot_valid(data: &V) -> bool {
    if data == &json!({"locked":true}) {
        return true;
    }
    if !data.is_object() || data.get("locked").is_some_and(|v| v != false) || rev(data) == 0 {
        return false;
    }
    let mut v = data.clone();
    v["link"] = json!("00000000");
    v["boot"] = json!("00000000");
    encode(u32::MAX, "FULL_SYNC", &v).is_ok()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    v: u8,
    seq: u32,
    cmd: String,
    data: Object,
}
pub struct Incoming {
    pub seq: u32,
    pub cmd: String,
    pub data: V,
}
fn decode(line: &[u8]) -> Option<Incoming> {
    let raw = line.strip_suffix(b"\r").unwrap_or(line);
    if raw.len() > MAX || raw.contains(&b'\r') {
        return None;
    }
    let f: Frame = serde_json::from_slice(raw).ok()?;
    if f.v != 2 || !name(&f.cmd) || f.data.0.values().any(|v| v.is_object() || v.is_array()) {
        return None;
    }
    Some(Incoming {
        seq: f.seq,
        cmd: f.cmd,
        data: V::Object(f.data.0),
    })
}
#[derive(Default)]
pub struct Decoder {
    partial: Vec<u8>,
    discard: bool,
}
impl Decoder {
    pub fn feed(&mut self, buf: &[u8]) -> Vec<Result<Incoming, &'static str>> {
        let mut rows = vec![];
        for &b in buf {
            if b == 10 {
                if !self.discard {
                    rows.push(decode(&self.partial).ok_or("串口 帧格式"))
                }
                self.partial.clear();
                self.discard = false;
            } else if !self.discard {
                if self.partial.len() < MAX || self.partial.len() == MAX && b == 13 {
                    self.partial.push(b)
                } else {
                    self.discard = true;
                    self.partial.clear();
                    rows.push(Err("串口 帧过长"))
                }
            }
        }
        rows
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Page,
    FocusSession,
    FocusApp,
    Request,
    Settings,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touch {
    pub action: Action,
    pub target: String,
    pub rev: u32,
    pub value: i32,
}
impl Touch {
    pub fn parse(v: &V) -> Option<Self> {
        let action = match v["action"].as_str()? {
            "PAGE" => Action::Page,
            "FOCUS_SESSION" => Action::FocusSession,
            "FOCUS_APP" => Action::FocusApp,
            "REQUEST_ACTION" => Action::Request,
            "SETTINGS" => Action::Settings,
            _ => return None,
        };
        let target = v["target"].as_str()?;
        if !token(target) || rev(v) == 0 {
            return None;
        }
        Some(Self {
            action,
            target: target.into(),
            rev: rev(v),
            value: i32::try_from(v["value"].as_i64()?).ok()?,
        })
    }
}
#[derive(Clone, Hash, PartialEq, Eq, Debug)]
struct Route {
    action: Action,
    target: String,
    detail: Option<(String, u32, Vec<u32>, u32, u32)>,
}
fn evidence(v: &V) -> HashSet<Route> {
    let mut out = HashSet::new();
    if v["demo"] != false || v["locked"] == true || v["asleep"] == true {
        return out;
    }
    let Some(cards) = v["apps"].as_array() else {
        return out;
    };
    let layout = cards
        .iter()
        .filter_map(|a| number(&a["id"]))
        .collect::<Vec<_>>();
    let valid = layout.len() == cards.len()
        && (1..=5).contains(&cards.len())
        && layout.iter().all(|&n| n < 5)
        && layout.iter().collect::<HashSet<_>>().len() == cards.len();
    for row in cards {
        if row["stale"] != false {
            continue;
        }
        let Some(t) = row["target"].as_str().filter(|s| token(s)) else {
            continue;
        };
        out.insert(Route {
            action: Action::FocusSession,
            target: t.into(),
            detail: None,
        });
        let (Some(turn), Some(id), Some(index), Some(count)) = (
            row["turn"].as_str(),
            number(&row["id"]),
            number(&row["index"]),
            number(&row["count"]),
        ) else {
            continue;
        };
        if valid
            && token(turn)
            && index > 0
            && index <= count
            && cards.iter().filter(|x| x["target"] == t).count() == 1
            && matches!(
                row["status"].as_str(),
                Some("执行中" | "思考中" | "生成中" | "重试中" | "已完成")
            )
            && row.get("permit").is_none_or(|v| v == "")
            && row.get("danger").is_none_or(|v| v == false)
            && row.get("can_decide").is_none_or(|v| v == false)
        {
            out.insert(Route {
                action: Action::Page,
                target: t.into(),
                detail: Some((turn.into(), id, layout.clone(), index, count)),
            });
        }
    }
    for row in v["requests"].as_array().into_iter().flatten() {
        if row["stale"] == false && row["target"] == v["selected"] {
            if let Some(s) = row["target"].as_str().filter(|t| token(t)) {
                out.insert(Route {
                    action: Action::FocusApp,
                    target: s.into(),
                    detail: None,
                });
            }
        }
    }
    out
}
#[derive(Default)]
pub struct Navigation {
    current: HashSet<Route>,
    old: VecDeque<(u32, u64, HashSet<Route>)>,
    rev: u32,
}
impl Navigation {
    pub fn remember(&mut self, v: &V, now: u64) {
        let next = evidence(v);
        let n = rev(v);
        if next.is_empty() {
            self.old.clear()
        } else if n != self.rev && !self.current.is_empty() {
            if self.old.len() >= 12 {
                self.old.pop_front();
            }
            self.old
                .push_back((self.rev, now, std::mem::take(&mut self.current)));
        }
        self.old.retain_mut(|(_, t, set)| {
            set.retain(|p| next.contains(p));
            !set.is_empty() && now.saturating_sub(*t) <= 2000
        });
        self.rev = n;
        self.current = next
    }
    pub fn allows(&self, t: &Touch, now: u64) -> bool {
        if !matches!(
            (t.action, t.value),
            (Action::Page, 2) | (Action::FocusApp | Action::FocusSession, 0)
        ) {
            return false;
        }
        let Some(route) = self
            .current
            .iter()
            .find(|r| r.action == t.action && r.target == t.target)
        else {
            return false;
        };
        t.rev == self.rev
            || self.old.iter().any(|(r, at, set)| {
                *r == t.rev && now.saturating_sub(*at) <= 2000 && set.contains(route)
            })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decode_resync() {
        let mut dec = Decoder::default();
        let mut line = encode(3, "ACK", &json!({"ack":10})).unwrap();
        line.pop();
        assert!(dec.feed(&line).is_empty());
        assert_eq!(dec.feed(b"\r\n")[0].as_ref().unwrap().seq, 3);
        let mut bad = vec![b'x'; MAX + 2];
        bad.push(10);
        bad.extend(encode(8, "PONG", &json!({})).unwrap());
        let frames = dec.feed(&bad);
        assert!(frames[0].is_err() && frames[1].is_ok())
    }
    #[test]
    fn strict_shape() {
        for s in [
            r#"{"v":2,"cmd":"ACK","seq":true,"data":{}}"#,
            r#"{"v":2,"cmd":"ACK","seq":1,"seq":2,"data":{}}"#,
            r#"{"v":2,"cmd":"ACK","seq":1,"data":{"ack":1,"ack":2}}"#,
            r#"{"v":2,"cmd":"ACK","seq":1,"data":{"x":{"y":1}}}"#,
        ] {
            assert!(decode(s.as_bytes()).is_none())
        }
        assert!(encode(1, "bad", &json!({})).is_err());
        assert!(encode(1, "PING", &json!({"x":"a".repeat(MAX)})).is_err())
    }
}
