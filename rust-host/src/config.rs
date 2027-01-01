//! Portable preferences. A read is side-effect free, including on corruption.
use crate::win::wide;
use serde::{
    de::{MapAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use serde_json::{Map, Value};
use std::{
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

pub const SLEEP: [&str; 5] = ["跟随主屏", "永不休眠", "5分钟", "10分钟", "30分钟"];
pub const PRIVACY: [&str; 3] = ["完整显示", "标准模式", "仅状态"];
pub const REPEAT: [&str; 5] = ["关闭", "30秒", "1分钟", "3分钟", "5分钟"];
pub const OPTIONS: [&str; 6] = [
    "任务内容",
    "步骤进度",
    "工作时间",
    "Token 用量",
    "审批提醒",
    "窗口跳转",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    pub bright: u8,
    pub font: u8,
    pub pulse: bool,
    pub anim: bool,
    pub rotate: bool,
    pub sec: bool,
    pub zone: bool,
    pub h24: bool,
    pub sleep: String,
    pub awake: bool,
    pub attention: bool,
    pub clock: bool,
    pub lock: bool,
    pub wake: bool,
    pub repeat: String,
    pub reminder: bool,
    pub danger: bool,
    pub failure: bool,
    pub done: bool,
    pub auto: bool,
    pub sound: bool,
    pub wakealert: bool,
    pub privacy: String,
    pub title: bool,
    pub content: bool,
    pub paths: bool,
    pub explain: bool,
    pub protect: bool,
    pub auto_connect: bool,
    pub background: bool,
    pub port: String,
    pub order: [usize; 5],
    pub watch: [bool; 5],
    pub options: [[bool; 6]; 5],
    pub reconnect: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            bright: 80,
            font: 0,
            pulse: true,
            anim: true,
            rotate: false,
            sec: true,
            zone: true,
            h24: true,
            sleep: SLEEP[0].into(),
            awake: true,
            attention: true,
            clock: true,
            lock: true,
            wake: true,
            repeat: REPEAT[0].into(),
            reminder: true,
            danger: true,
            failure: true,
            done: true,
            auto: false,
            sound: false,
            wakealert: true,
            privacy: PRIVACY[0].into(),
            title: true,
            content: true,
            paths: true,
            explain: true,
            protect: true,
            auto_connect: true,
            background: false,
            port: String::new(),
            order: [0, 1, 2, 3, 4],
            watch: [true; 5],
            options: [[true; 6]; 5],
            reconnect: true,
        }
    }
}

pub fn valid_port(s: &str) -> bool {
    s.strip_prefix("COM").is_some_and(|p| {
        (1..=4).contains(&p.len()) && !p.starts_with('0') && p.bytes().all(|b| b.is_ascii_digit())
    })
}

// Do not allow a second field to silently overwrite a privacy choice.
pub struct Object(pub Map<String, Value>);
impl<'de> Deserialize<'de> for Object {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Obj;
        impl<'de> Visitor<'de> for Obj {
            type Value = Object;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("object with unique keys")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut m: M) -> Result<Object, M::Error> {
                let mut out = Map::new();
                while let Some((key, v)) = m.next_entry::<String, Value>()? {
                    if out.insert(key, v).is_some() {
                        return Err(serde::de::Error::custom("duplicate key"));
                    }
                }
                Ok(Object(out))
            }
        }
        d.deserialize_map(Obj)
    }
}
impl Settings {
    pub fn content(&self, i: usize) -> bool {
        self.privacy != "仅状态" && self.title && self.content && self.options[i][0]
    }
    pub fn explain(&self) -> bool {
        self.privacy != "仅状态" && self.explain
    }
    pub fn full(&self) -> bool {
        self.privacy == "完整显示" && self.paths
    }
    pub fn valid(&self) -> bool {
        let mut a = self.order;
        a.sort_unstable();
        a == [0, 1, 2, 3, 4]
            && SLEEP.contains(&self.sleep.as_str())
            && REPEAT.contains(&self.repeat.as_str())
            && PRIVACY.contains(&self.privacy.as_str())
            && (10..=100).contains(&self.bright)
            && self.font < 3
            && (self.port.is_empty() || valid_port(&self.port))
    }
    pub fn decode(raw: &[u8]) -> (Self, bool) {
        let raw = raw.strip_prefix(&[239, 187, 191]).unwrap_or(raw);
        let source = serde_json::from_slice::<Object>(raw)
            .ok()
            .map(|o| o.0)
            .unwrap_or_default();
        let mut cfg = Self::default();
        let mut v = serde_json::to_value(&cfg).unwrap();
        let mut bad = !source.contains_key("privacy");
        let mut watch_ok = false;
        let mut options_ok = false;
        for (k, value) in source {
            let Some(old) = v.get(&k).cloned() else {
                continue;
            };
            v[&k] = value;
            if let Some(next) = serde_json::from_value::<Self>(v.clone())
                .ok()
                .filter(Self::valid)
            {
                watch_ok |= k == "watch";
                options_ok |= k == "options";
                cfg = next;
            } else {
                bad = true;
                v[&k] = old
            }
        }
        if bad {
            cfg.privacy = PRIVACY[2].into();
            cfg.title = false;
            cfg.content = false;
            cfg.explain = false;
            cfg.paths = false;
            cfg.protect = true;
            cfg.lock = true;
            if !watch_ok {
                cfg.watch = [false; 5]
            }
            if !options_ok {
                cfg.options = [[false; 6]; 5]
            }
        }
        (cfg, bad)
    }
}

pub fn limited_read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let f = fs::File::open(path)?;
    let mut buf = vec![];
    f.take(limit + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Err(io::Error::other("file size"));
    }
    Ok(buf)
}
pub fn replace_file(tmp: &Path, dst: &Path) -> io::Result<()> {
    if unsafe {
        MoveFileExW(
            wide(tmp).as_ptr(),
            wide(dst).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn atomic(path: &Path, bytes: &[u8], create: bool) -> io::Result<()> {
    if path.is_symlink() {
        return Err(io::Error::other("unexpected link"));
    }
    let tmp = path.with_extension(format!("{}-{}.tmp", std::process::id(), crate::now_ms()));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)?;
    let result = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if fs::read(&tmp)? != bytes {
            return Err(io::Error::other("write verification"));
        }
        if create {
            if unsafe {
                MoveFileExW(
                    wide(&tmp).as_ptr(),
                    wide(path).as_ptr(),
                    MOVEFILE_WRITE_THROUGH,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
        } else {
            replace_file(&tmp, path)?
        }
        if fs::read(path)? != bytes {
            return Err(io::Error::other("read back"));
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[derive(Clone)]
pub struct Store {
    pub root: PathBuf,
}
impl Settings {
    /// Explicit defaults for a new portable installation or a user reset.
    pub fn first_run() -> Self {
        Self {
            privacy: PRIVACY[2].into(),
            ..Self::default()
        }
    }
}

impl Store {
    pub fn file(&self) -> PathBuf {
        self.root.join("config/settings.json")
    }
    pub fn read(&self) -> (Settings, bool) {
        let file = self.file();
        if !file.is_symlink()
            && matches!(file.try_exists(), Ok(false))
            && !file.with_file_name("previous.json").exists()
        {
            return (Settings::first_run(), false);
        }
        Settings::decode(&limited_read(&file, 262144).unwrap_or_default())
    }
    pub fn save(&self, cfg: &Settings, create: bool) -> io::Result<()> {
        if !cfg.valid() {
            return Err(io::Error::other("unacceptable settings"));
        }
        let path = self.file();
        let parent = path.parent().unwrap();
        if parent.is_symlink() || path.is_symlink() {
            return Err(io::Error::other("unexpected link"));
        }
        fs::create_dir_all(parent)?;
        if !create && path.try_exists()? {
            let old = limited_read(&path, 262144)?;
            if Settings::decode(&old) == (cfg.clone(), false) {
                return Ok(());
            }
            atomic(&path.with_file_name("previous.json"), &old, false)?;
        }
        let bytes = serde_json::to_vec_pretty(cfg)?;
        atomic(&path, &bytes, create)?;
        if self.read() != (cfg.clone(), false) {
            return Err(io::Error::other("settings verification"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefs_roundtrip() {
        let fresh = Settings::first_run();
        assert!(!fresh.background && fresh.auto_connect && fresh.reconnect);
        assert!(fresh.privacy == "仅状态");
        let s = Settings::default();
        assert_eq!(
            Settings::decode(&serde_json::to_vec(&s).unwrap()),
            (s, false)
        );
        assert!(!valid_port("COM0") && !valid_port("COM1/xyz") && valid_port("COM38"));
    }
    #[test]
    fn fail_closed() {
        for text in [
            "null",
            "{}",
            "{",
            r#"{"privacy":"完整显示","privacy":"完整显示"}"#,
            r#"{"privacy":"完整显示","font":false}"#,
            r#"{"privacy":"完整显示","order":[0,1,2,3,3]}"#,
            r#"{"privacy":"完整显示","port":"COM0"}"#,
        ] {
            let (s, bad) = Settings::decode(text.as_bytes());
            assert!(
                bad && s.privacy == "仅状态"
                    && s.watch == [false; 5]
                    && !s.content(0)
                    && !s.explain()
            );
        }
    }
    #[test]
    fn retain_opt_out() {
        let (s,bad)=Settings::decode(r#"{"privacy":"标准模式","auto_connect":false,"title":false,"watch":[true,false,false,true,false]}"#.as_bytes());
        assert!(!bad && !s.auto_connect && !s.content(0) && !s.watch[1]);
        let (s, bad) = Settings::decode(
            r#"{"watch":[true,false,true,false,false],"options":[[true]]}"#.as_bytes(),
        );
        assert!(bad && s.watch[0] && !s.watch[1] && s.options == [[false; 6]; 5]);
    }
}
