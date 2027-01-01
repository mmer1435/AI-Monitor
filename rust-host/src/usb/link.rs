//! An exclusive serial thread owns the handle. Publication is latest-only;
//! lock epochs preempt queued writes even when unlock follows immediately.
use super::{
    serial::{self, Port, Serial},
    wire::{self, number, rev, Decoder, Incoming, Navigation, Touch},
};
use serde_json::{json, Value as V};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    sync::{Arc, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Stopped,
    Searching,
    Listening,
    Hello,
    Syncing,
    Ready,
    Locked,
    Error,
}
impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stopped => "已断开",
            Self::Searching => "正在查找设备",
            Self::Listening => "等待小屏响应",
            Self::Hello => "正在握手",
            Self::Syncing => "正在同步",
            Self::Ready => "连接正常",
            Self::Locked => "已连接 · 画面已清空",
            Self::Error => "连接异常",
        }
    }
    pub fn connected(self) -> bool {
        matches!(self, Self::Ready | Self::Locked | Self::Syncing)
    }
}
#[derive(Default, Debug, Clone)]
pub struct Status {
    pub state: State,
    pub port: String,
    pub firmware: String,
    pub rx: u64,
    pub tx: u64,
    pub retries: u64,
    pub rejected: u64,
    pub rtt: Option<u64>,
    pub error: &'static str,
    pub reject: &'static str,
    pub drops: u32,
    pub reason: &'static str,
    pub session: u64,
    pub acked_rev: u32,
    pub syncs: u64,
    pub blanks: u64,
    pub pongs: u64,
}
struct Shared {
    status: Status,
    stop: bool,
    reconnect: bool,
    device: String,
    bound: Option<Port>,
    touches: VecDeque<(u64, Touch)>,
    epoch: u64,
    snapshot: V,
    nav: Navigation,
}
fn blank() -> V {
    json!({"locked":true})
}
impl Shared {
    fn new(reconnect: bool) -> Self {
        Self {
            status: Status::default(),
            stop: false,
            reconnect,
            device: String::new(),
            bound: None,
            touches: VecDeque::new(),
            epoch: 0,
            snapshot: blank(),
            nav: Default::default(),
        }
    }
    fn reject(&mut self, why: &'static str) {
        self.status.rejected += 1;
        self.status.reject = why
    }
    fn clear(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.touches.clear();
        self.snapshot = blank();
        self.nav = Navigation::default();
        self.status.acked_rev = 0
    }
    fn reset(&mut self, state: State, why: &'static str) {
        self.clear();
        self.status.state = state;
        self.status.port.clear();
        self.status.firmware.clear();
        self.status.rtt = None;
        self.status.error = why
    }
    fn publish(&mut self, session: u64, data: V, now: u64) -> bool {
        if session != self.status.session || self.stop || !self.status.state.connected() {
            return false;
        }
        let valid = wire::snapshot_valid(&data);
        let value = if valid {
            data
        } else {
            self.reject("快照编码或长度");
            blank()
        };
        if self.snapshot != value {
            if rev(&value) == 0 {
                self.clear();
                self.status.state = State::Syncing
            } else {
                self.nav.remember(&value, now);
                self.snapshot = value
            }
        }
        valid
    }
    fn poll(&mut self, session: u64, tick: u64) -> Vec<Touch> {
        if self.status.session != session || self.status.state != State::Ready {
            return vec![];
        }
        let mut events = vec![];
        while let Some((at, event)) = self.touches.pop_front() {
            if tick.saturating_sub(at) > 2000 {
                self.reject("队列 超过两秒")
            } else if event.rev == rev(&self.snapshot) || self.nav.allows(&event, tick) {
                events.push(event)
            } else {
                self.reject("队列 目标失效")
            }
        }
        events
    }
}
type SharedRef = Arc<Mutex<Shared>>;
fn lock(s: &SharedRef) -> MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Link {
    shared: SharedRef,
    thread: Option<JoinHandle<()>>,
    start: Instant,
}
/// For checking that two acknowledged connections reached the same board.
/// Keep both hardware identifiers private, out of logs and off disk.
#[derive(PartialEq, Eq)]
pub struct DeviceProof(Port, String);
/// Allows the window procedure to cancel sensitive output during modal OS
/// loops (title-bar drag, tray menu), before the next application tick.
pub struct LockSignal(std::sync::Weak<Mutex<Shared>>);
impl LockSignal {
    pub fn blank(&self) {
        if let Some(shared) = self.0.upgrade() {
            let mut s = lock(&shared);
            if s.status.state.connected() {
                s.clear();
                s.status.state = State::Syncing
            }
        }
    }
}
impl Link {
    pub fn lock_signal(&self) -> LockSignal {
        LockSignal(Arc::downgrade(&self.shared))
    }
    pub fn connect(port: &str, reconnect: bool) -> io::Result<Self> {
        if !port.is_empty() && !crate::config::valid_port(port) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let shared = Arc::new(Mutex::new(Shared::new(reconnect)));
        let shared_copy = shared.clone();
        let explicit = port.to_owned();
        let start = Instant::now();
        lock(&shared).status.state = State::Searching;
        let thread = thread::Builder::new()
            .name("aim-usb".into())
            .spawn(move || run(shared_copy, start, explicit))?;
        Ok(Self {
            shared,
            thread: Some(thread),
            start,
        })
    }
    pub fn status(&self) -> Status {
        lock(&self.shared).status.clone()
    }
    pub fn device_proof(&self) -> Option<DeviceProof> {
        let s = lock(&self.shared);
        if !s.status.state.connected() || s.stop || s.device.is_empty() {
            return None;
        }
        Some(DeviceProof(s.bound.clone()?, s.device.clone()))
    }
    pub fn publish(&self, session: u64, data: V) -> bool {
        lock(&self.shared).publish(session, data, ms(self.start))
    }
    pub fn poll(&self, session: u64) -> Vec<Touch> {
        lock(&self.shared).poll(session, ms(self.start))
    }
    pub fn reject(&self, reason: &'static str) {
        lock(&self.shared).reject(reason)
    }
    pub fn reconnect(&self, on: bool) {
        lock(&self.shared).reconnect = on
    }
    pub fn close(&mut self) {
        if let Some(t) = self.thread.take() {
            {
                let mut s = lock(&self.shared);
                s.stop = true;
                s.clear()
            }
            t.thread().unpark();
            let _ = t.join();
            lock(&self.shared).status.state = State::Stopped
        }
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        self.close()
    }
}
fn ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}
fn run(shared: SharedRef, start: Instant, explicit: String) {
    loop {
        let bound = {
            let s = lock(&shared);
            if s.stop {
                break;
            }
            s.bound.clone()
        };
        let result = (|| -> io::Result<&'static str> {
            let ports = serial::ports()?;
            let Some(port) = serial::select(&ports, &explicit, bound.as_ref()) else {
                return Ok(
                    if explicit.is_empty() && ports.iter().filter(|p| p.supported).count() > 1 {
                        "发现多个候选设备，请手动选择串口"
                    } else {
                        "请连接小屏的 UART 数据口"
                    },
                );
            };
            let mut stream = Serial::open(&port.name)?;
            let mut session = Session::new(shared.clone(), port.clone(), ms(start));
            session.listen(&mut stream, start)?;
            Ok("")
        })();
        {
            let mut s = lock(&shared);
            if s.stop {
                break;
            }
            let (state, reason) = match result {
                Ok(text) => (State::Searching, text),
                Err(e) if e.kind() == io::ErrorKind::TimedOut => (State::Searching, "设备响应超时"),
                Err(_) => (
                    State::Error,
                    "串口不可用或已断开，请关闭烧录工具并检查 UART 数据线",
                ),
            };
            if !s.reconnect && s.status.session > 0 {
                s.reset(State::Stopped, "设备已断开，自动重连已关闭");
                break;
            }
            s.reset(state, reason)
        }
        thread::park_timeout(Duration::from_secs(1))
    }
}
struct Pending {
    seq: u32,
    cmd: &'static str,
    data: V,
    raw: Vec<u8>,
    epoch: u64,
    due: u64,
    retries: u8,
}
struct Session {
    shared: SharedRef,
    port: Port,
    decoder: Decoder,
    seq: u32,
    boot: String,
    link: String,
    id: String,
    start: u64,
    active: bool,
    pending: Option<Pending>,
    confirmed: V,
    epoch: u64,
    history: Navigation,
    pings: VecDeque<(u32, u64)>,
    last_pong: u64,
    next_ping: u64,
    previous: Option<u32>,
}
fn firmware(s: &str) -> bool {
    let parts = s.split('.').collect::<Vec<_>>();
    (2..=3).contains(&parts.len())
        && parts[0] == "5"
        && parts[1..]
            .iter()
            .all(|v| (1..=2).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit()))
}
impl Session {
    fn new(shared: SharedRef, port: Port, now: u64) -> Self {
        {
            let mut s = lock(&shared);
            s.reset(State::Listening, "");
            s.status.port = port.name.clone()
        }
        Self {
            shared,
            port,
            decoder: Default::default(),
            seq: 0,
            boot: String::new(),
            link: String::new(),
            id: String::new(),
            start: now,
            active: false,
            pending: None,
            confirmed: V::Null,
            epoch: 0,
            history: Default::default(),
            pings: VecDeque::new(),
            last_pong: 0,
            next_ping: 0,
            previous: None,
        }
    }
    fn listen(&mut self, stream: &mut (impl Read + Write), start: Instant) -> io::Result<()> {
        let mut buf = [0; 4096];
        while !lock(&self.shared).stop {
            let n = stream.read(&mut buf)?;
            if lock(&self.shared).stop {
                break;
            }
            let tick = ms(start);
            self.feed(&buf[..n], tick, stream)?;
            self.advance(ms(start), stream)?
        }
        if self.active {
            let raw = self.frame("PC_LOCK", &blank())?;
            stream.write_all(&raw)?
        }
        Ok(())
    }
    fn frame(&mut self, cmd: &str, data: &V) -> io::Result<Vec<u8>> {
        self.seq = self.seq.wrapping_add(1);
        let mut v = data.clone();
        v["boot"] = json!(self.boot);
        v["link"] = json!(self.link);
        wire::encode(self.seq, cmd, &v)
    }
    fn request(
        &mut self,
        cmd: &'static str,
        data: V,
        epoch: u64,
        now: u64,
        stream: &mut impl Write,
    ) -> io::Result<()> {
        let raw = self.frame(cmd, &data)?;
        self.pending = Some(Pending {
            seq: self.seq,
            cmd,
            data,
            raw,
            epoch,
            due: 0,
            retries: 0,
        });
        self.write(now, stream)
    }
    fn write(&mut self, now: u64, stream: &mut impl Write) -> io::Result<()> {
        let p = self.pending.as_mut().unwrap();
        let started = Instant::now();
        if p.cmd == "FULL_SYNC" {
            for (n, chunk) in p.raw.chunks(128).enumerate() {
                if n > 0 {
                    thread::sleep(Duration::from_micros(2500))
                }
                let cancel = {
                    let s = lock(&self.shared);
                    s.stop || s.epoch != p.epoch
                };
                if cancel {
                    if n > 0 {
                        stream.write_all(b"!\n")?
                    }
                    return Ok(());
                }
                stream.write_all(chunk)?
            }
        } else {
            stream.write_all(&p.raw)?
        }
        p.due = now + 539 + ms(started);
        lock(&self.shared).status.tx += 1;
        Ok(())
    }
    fn feed(&mut self, bytes: &[u8], now: u64, stream: &mut impl Write) -> io::Result<()> {
        for row in self.decoder.feed(bytes) {
            match row {
                Err(why) => lock(&self.shared).reject(why),
                Ok(msg) => {
                    lock(&self.shared).status.rx += 1;
                    if !self.receive(msg, now, stream)? {
                        lock(&self.shared).reject("格式、连接、目标或序号不符")
                    }
                }
            }
        }
        Ok(())
    }
    fn hello(&mut self, d: &V, now: u64, stream: &mut impl Write) -> io::Result<bool> {
        let (Some(boot), Some(id), Some(fw)) = (
            d["boot"].as_str(),
            d["device"].as_str(),
            d["firmware"].as_str(),
        ) else {
            return Ok(false);
        };
        if d["model"] != "AIM-S3-43"
            || d.get("link").is_some()
            || boot.len() != 8
            || !boot
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || id.len() != 12
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
            || !firmware(fw)
        {
            return Ok(false);
        }
        let id = id.to_ascii_lowercase();
        {
            let mut s = lock(&self.shared);
            if !s.device.is_empty() && s.device != id || !self.id.is_empty() && self.id != id {
                return Ok(false);
            }
            if self.boot == boot && !self.active {
                return Ok(true);
            }
            s.clear();
            s.status.state = State::Hello;
            s.status.firmware = fw.into();
            s.status.rtt = None
        }
        self.boot = boot.into();
        self.id = id;
        self.link = format!("{:08x}", wire::random() as u32);
        self.active = false;
        self.confirmed = V::Null;
        self.previous = None;
        self.pings.clear();
        self.history = Default::default();
        self.request("HELLO", json!({}), 0, now, stream)?;
        Ok(true)
    }

    fn receive(&mut self, msg: Incoming, now: u64, stream: &mut impl Write) -> io::Result<bool> {
        let d = &msg.data;
        if msg.cmd == "DEVICE_READY" {
            return self.hello(d, now, stream);
        }
        if self.link.is_empty() || d["boot"] != self.boot || d["link"] != self.link {
            return Ok(false);
        }
        let ack = number(&d["ack"]);
        match msg.cmd.as_str() {
            "ACK" if self.pending.as_ref().is_some_and(|p| Some(p.seq) == ack) => {
                let p = self.pending.take().unwrap();
                let mut s = lock(&self.shared);
                if p.cmd == "HELLO" {
                    s.bound = Some(self.port.clone());
                    s.device = self.id.clone();
                    s.status.session += 1;
                    s.clear();
                    self.epoch = s.epoch;
                    self.active = true;
                    self.last_pong = now;
                    self.next_ping = now + 1000;
                    s.status.state = State::Syncing;
                } else {
                    self.confirmed = p.data;
                    self.history.remember(&self.confirmed, now);
                    self.epoch = p.epoch;
                    if self.epoch == s.epoch {
                        s.status.acked_rev = rev(&self.confirmed);
                        if p.cmd == "PC_LOCK" {
                            s.status.blanks += 1;
                            s.status.state = State::Locked
                        } else {
                            s.status.syncs += 1;
                            s.status.state = State::Ready
                        }
                    }
                }
                Ok(true)
            }
            "PONG" => {
                let Some(pos) = self.pings.iter().position(|(n, _)| Some(*n) == ack) else {
                    return Ok(false);
                };
                let (_, sent) = self.pings.remove(pos).unwrap();
                self.last_pong = now;
                let mut s = lock(&self.shared);
                s.status.rtt = Some(now.saturating_sub(sent));
                s.status.pongs += 1;
                if let (Some(drops), Some(reason)) = (number(&d["drops"]), number(&d["reason"])) {
                    if let Some(label) =
                        ["", "连接或锁屏", "超过两秒", "版本过期", "目标变化"].get(reason as usize)
                    {
                        s.status.drops = drops;
                        s.status.reason = label
                    }
                }
                Ok(true)
            }
            "TOUCH" if self.active => {
                let Some(t) = Touch::parse(d) else {
                    return Ok(false);
                };
                if self
                    .previous
                    .is_some_and(|n| !(1..0x80000000).contains(&msg.seq.wrapping_sub(n)))
                {
                    return Ok(false);
                }
                self.previous = Some(msg.seq);
                let mut s = lock(&self.shared);
                if s.status.state != State::Ready
                    || self.epoch != s.epoch
                    || rev(&self.confirmed) == 0
                {
                    return Ok(false);
                }
                if (t.rev != rev(&self.confirmed) || t.rev != rev(&s.snapshot))
                    && !(self.history.allows(&t, now) && s.nav.allows(&t, now))
                {
                    return Ok(false);
                }
                if s.touches.len() >= 16 {
                    s.reject("队列 已满");
                    s.touches.pop_front();
                }
                s.touches.push_back((now, t));
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    fn advance(&mut self, now: u64, stream: &mut impl Write) -> io::Result<()> {
        if self.link.is_empty() {
            if now.saturating_sub(self.start) > 4000 {
                return Err(io::ErrorKind::TimedOut.into());
            }
            return Ok(());
        }
        if self.active {
            if now.saturating_sub(self.last_pong) > 3250 {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let request = {
                let mut s = lock(&self.shared);
                if s.stop {
                    return Ok(());
                }
                if s.epoch != self.epoch && self.pending.as_ref().is_none_or(|p| p.epoch != s.epoch)
                {
                    s.status.state = State::Syncing;
                    Some(("PC_LOCK", blank(), s.epoch))
                } else if self.pending.is_none() && s.snapshot != self.confirmed {
                    let locked = rev(&s.snapshot) == 0;
                    if locked || rev(&self.confirmed) == 0 {
                        s.status.state = State::Syncing
                    }
                    Some((
                        if locked { "PC_LOCK" } else { "FULL_SYNC" },
                        s.snapshot.clone(),
                        s.epoch,
                    ))
                } else {
                    None
                }
            };
            if let Some((cmd, data, epoch)) = request {
                self.request(cmd, data, epoch, now, stream)?
            }
            if now >= self.next_ping {
                self.next_ping = now + 1000;
                self.pings.retain(|(_, t)| now.saturating_sub(*t) < 3000);
                let line = self.frame("PING", &json!({}))?;
                self.pings.push_back((self.seq, now));
                stream.write_all(&line)?;
                lock(&self.shared).status.tx += 1
            }
        }
        if let Some(p) = self.pending.as_mut().filter(|p| p.due <= now) {
            if p.retries >= 2 {
                return Err(io::ErrorKind::TimedOut.into());
            }
            p.retries += 1;
            self.write(now, stream)?;
            lock(&self.shared).status.retries += 1
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shared() -> SharedRef {
        Arc::new(Mutex::new(Shared::new(true)))
    }
    fn fixture(s: &SharedRef) -> Session {
        Session::new(s.clone(), Port::from_instance("COM3".into(), "mock"), 0)
    }
    fn ready() -> V {
        json!({"boot":"abcd1234","firmware":"5.1.9","device":"000000012345","model":"AIM-S3-43"})
    }
    fn resend(session: &mut Session, now: u64, seq: u32, cmd: &str, mut data: V) {
        data["link"] = json!(session.link);
        data["boot"] = json!(session.boot);
        session
            .feed(&wire::encode(seq, cmd, &data).unwrap(), now, &mut vec![])
            .unwrap()
    }
    fn ack(s: &mut Session, now: u64) {
        let n = s.pending.as_ref().unwrap().seq;
        resend(s, now, 11, "ACK", json!({"ack":n}))
    }
    fn handshake(s: &mut Session) {
        assert!(s.hello(&ready(), 0, &mut vec![]).unwrap());
        ack(s, 10);
        s.advance(10, &mut vec![]).unwrap();
        ack(s, 15);
        assert_eq!(lock(&s.shared).status.state, State::Locked)
    }
    fn card(rev: u32, token: &str) -> V {
        json!({"rev":rev,"demo":false,"asleep":false,"apps":[{"id":0,"index":1,"count":1,"target":token,"turn":"same","status":"执行中","stale":false}]})
    }
    fn send(s: &mut Session, v: V, t: u64) {
        assert!(lock(&s.shared).publish(1, v, t));
        s.advance(t, &mut vec![]).unwrap();
        ack(s, t + 1)
    }
    #[test]
    fn board_comparison_requires_current_handshake() {
        let sh = shared();
        let link = Link {
            shared: sh.clone(),
            thread: None,
            start: Instant::now(),
        };
        let mut s = fixture(&sh);
        assert!(link.device_proof().is_none());
        handshake(&mut s);
        let first = link.device_proof().unwrap();
        let mut next = fixture(&sh);
        assert!(link.device_proof().is_none());
        handshake(&mut next);
        assert!(link.device_proof().as_ref() == Some(&first));
        lock(&sh).stop = true;
        assert!(link.device_proof().is_none());
    }
    #[test]
    fn boot_checks_identity_and_ack() {
        let sh = shared();
        let mut s = fixture(&sh);
        for (field, value) in [
            ("model", "other"),
            ("firmware", "6.0.1"),
            ("boot", "zzzzzzzz"),
            ("device", "abc"),
            ("link", "aa"),
        ] {
            let mut r = ready();
            r[field] = json!(value);
            assert!(!s.hello(&r, 0, &mut vec![]).unwrap())
        }
        handshake(&mut s);
        let mut other = ready();
        other["device"] = json!("123456789abc");
        assert!(!s.hello(&other, 100, &mut vec![]).unwrap());
        assert!(!lock(&sh).publish(9, card(1, "abc"), 100));
        send(&mut s, card(1, "abc"), 100);
        assert_eq!(lock(&sh).status.state, State::Ready);
        let mut next = fixture(&sh);
        handshake(&mut next);
        assert_eq!(lock(&sh).status.session, 2);
        assert!(!lock(&sh).publish(1, card(2, "abc"), 130))
    }
    #[test]
    fn identical_confirmed_snapshot_does_not_need_another_ack() {
        let sh = shared();
        let mut s = fixture(&sh);
        handshake(&mut s);
        let first = card(1, "first");
        send(&mut s, first.clone(), 100);
        assert!(lock(&sh).publish(1, first, 120));
        let mut bytes = vec![];
        s.advance(120, &mut bytes).unwrap();
        assert!(bytes.is_empty() && s.pending.is_none());
        assert_eq!(lock(&sh).status.syncs, 1);
        send(&mut s, card(2, "second"), 180);
        assert_eq!(lock(&sh).status.syncs, 2);
    }
    #[test]
    fn unconfirmed_ack_retries_identical_then_timeout() {
        let sh = shared();
        let mut s = fixture(&sh);
        let mut hello = vec![];
        s.hello(&ready(), 0, &mut hello).unwrap();
        for tick in [600, 1200] {
            let mut out = vec![];
            s.advance(tick, &mut out).unwrap();
            assert_eq!(out, hello)
        }
        assert!(s.advance(1800, &mut vec![]).is_err());
        assert_eq!(lock(&sh).status.retries, 2)
    }
    #[test]
    fn pong_timeout_and_board_drops() {
        let mut s = fixture(&shared());
        handshake(&mut s);
        s.advance(1100, &mut vec![]).unwrap();
        let n = s.seq;
        resend(
            &mut s,
            1115,
            43,
            "PONG",
            json!({"ack":n,"drops":4,"reason":3}),
        );
        let status = lock(&s.shared).status.clone();
        assert_eq!(
            (status.drops, status.rtt, status.reason),
            (4, Some(15), "版本过期")
        );
        assert!(s.advance(4400, &mut vec![]).is_err())
    }
    #[test]
    fn lock_before_next_frame_and_stale_ack() {
        let sh = shared();
        let mut s = fixture(&sh);
        handshake(&mut s);
        send(&mut s, card(1, "a"), 20);
        assert!(lock(&sh).publish(1, card(2, "a"), 50));
        s.advance(51, &mut vec![]).unwrap();
        let old = s.seq;
        assert!(lock(&sh).publish(1, blank(), 53));
        assert!(lock(&sh).publish(1, card(3, "b"), 54));
        s.advance(60, &mut vec![]).unwrap();
        assert_eq!(s.pending.as_ref().unwrap().cmd, "PC_LOCK");
        resend(&mut s, 62, 8, "ACK", json!({"ack":old}));
        assert_eq!(lock(&sh).status.state, State::Syncing);
        ack(&mut s, 64);
        s.advance(65, &mut vec![]).unwrap();
        assert_eq!(s.pending.as_ref().unwrap().cmd, "FULL_SYNC");
        ack(&mut s, 68);
        assert_eq!(lock(&sh).status.acked_rev, 3);
    }
    #[test]
    fn overlong_publish_clears_and_partial_send_interrupted() {
        let sh = shared();
        let mut s = fixture(&sh);
        handshake(&mut s);
        assert!(!lock(&sh).publish(1, json!({"rev":1,"oversize":"x".repeat(8200)}), 100));
        assert_eq!(lock(&sh).snapshot, blank());
        struct LockOnWrite(SharedRef, Vec<u8>);
        impl Write for LockOnWrite {
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                self.1.extend_from_slice(data);
                lock(&self.0).publish(1, blank(), 110);
                Ok(data.len())
            }
        }
        let mut output = LockOnWrite(sh.clone(), vec![]);
        lock(&sh).publish(1, card(2, "live"), 108);
        s.advance(109, &mut output).unwrap();
        assert_eq!(output.1.len(), 130);
        assert!(output.1.ends_with(b"!\n"));
        s.advance(115, &mut vec![]).unwrap();
        assert_eq!(s.pending.as_ref().unwrap().cmd, "PC_LOCK")
    }
    #[test]
    fn touch_sequence_bounded_and_compatible() {
        let sh = shared();
        let mut s = fixture(&sh);
        handshake(&mut s);
        send(&mut s, card(1, "abc"), 20);
        let touch = |value| json!({"action":"PAGE","rev":1,"target":"abc","value":value});
        resend(&mut s, 30, u32::MAX, "TOUCH", touch(2));
        resend(&mut s, 31, u32::MAX, "TOUCH", touch(2));
        send(&mut s, card(2, "abc"), 40);
        resend(&mut s, 50, 0, "TOUCH", touch(2));
        resend(&mut s, 51, 1, "TOUCH", touch(1));
        assert_eq!(lock(&sh).poll(1, 70).len(), 2);
        resend(&mut s, 80, 2, "TOUCH", touch(2));
        send(&mut s, card(3, "new"), 90);
        assert!(lock(&sh).poll(1, 99).is_empty());
        send(&mut s, card(4, "abc"), 110);
        resend(&mut s, 115, 3, "TOUCH", touch(2));
        assert!(lock(&sh).poll(1, 117).is_empty())
    }
    #[test]
    fn touch_bound_16_and_timeout() {
        let sh = shared();
        let mut s = fixture(&sh);
        handshake(&mut s);
        send(&mut s, card(1, "a"), 20);
        for index in 0..18 {
            resend(
                &mut s,
                50,
                index,
                "TOUCH",
                json!({"action":"FOCUS_SESSION","rev":1,"target":"a","value":0}),
            )
        }
        assert_eq!(lock(&sh).touches.len(), 16);
        assert_eq!(lock(&sh).status.rejected, 2);
        assert_eq!(lock(&sh).poll(1, 2051).len(), 0);
        assert_eq!(lock(&sh).status.rejected, 18)
    }
}
