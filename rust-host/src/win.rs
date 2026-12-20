//! Small owned wrappers around Win32 handles. Paths remain UTF-16 when passed to Win32.
use std::{ffi::OsStr, io, os::windows::ffi::OsStrExt};
use windows_sys::Win32::{Foundation::*, System::Threading::*};
pub fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}
pub fn text(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&x| x == 0).unwrap_or(s.len())])
}
pub struct Owned(pub HANDLE);
impl Owned {
    pub fn new(h: HANDLE) -> io::Result<Self> {
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(h))
        }
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub struct Instance {
    _mutex: Owned,
    wake: Owned,
    pub first: bool,
}
impl Instance {
    pub fn open() -> io::Result<Self> {
        Self::named(
            r"Local\AI-Monitor-Desktop-4.5",
            r"Local\AI-Monitor-Wake-4.7",
        )
    }
    pub fn named(m: &str, e: &str) -> io::Result<Self> {
        unsafe {
            let wake = Owned::new(CreateEventW(std::ptr::null(), 0, 0, wide(e).as_ptr()))?;
            let m = wide(m);
            SetLastError(0);
            let mutex = CreateMutexW(std::ptr::null(), 0, m.as_ptr());
            let first = GetLastError() != ERROR_ALREADY_EXISTS;
            Ok(Self {
                _mutex: Owned::new(mutex)?,
                wake,
                first,
            })
        }
    }
    pub fn signal(&self) {
        unsafe {
            SetEvent(self.wake.0);
        }
    }
    pub fn pending(&self) -> bool {
        unsafe { WaitForSingleObject(self.wake.0, 0) == WAIT_OBJECT_0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_wake_per_signal() {
        let m = format!(r"Local\AIMTest-{}", std::process::id());
        let e = format!("{m}-wake");
        let a = Instance::named(&m, &e).unwrap();
        let b = Instance::named(&m, &e).unwrap();
        assert!(a.first && !b.first && !a.pending());
        b.signal();
        assert!(a.pending());
        assert!(!a.pending());
        drop((a, b));
        assert!(Instance::named(&m, &e).unwrap().first)
    }
}

use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
#[derive(Default, Clone)]
pub struct Clock {
    pub date: String,
    pub zone: String,
    pub time: String,
}
fn zone() -> (i32, bool, bool) {
    let mut t = TIME_ZONE_INFORMATION::default();
    let n = unsafe { GetTimeZoneInformation(&mut t) };
    let dst = n == 2;
    let bias = t.Bias
        + if dst {
            t.DaylightBias
        } else if n == 1 {
            t.StandardBias
        } else {
            0
        };
    (-bias, dst, n <= 2)
}
pub fn clock(cfg: &crate::config::Settings, ms: i64, mock: &str) -> Clock {
    use chrono::{DateTime, Datelike, TimeDelta};
    let (mut offset, mut dst, known) = zone();
    if mock == "夏令时" {
        offset = 60;
        dst = true
    }
    let mut now = DateTime::from_timestamp_millis(ms).unwrap_or_default()
        + TimeDelta::minutes(i64::from(offset));
    if mock == "跨天" {
        now += TimeDelta::days(1)
    }
    let date = format!(
        "{}  星期{}",
        now.format("%Y-%m-%d"),
        ["日", "一", "二", "三", "四", "五", "六"][now.weekday().num_days_from_sunday() as usize]
    );
    let time = now
        .format(match (cfg.h24, cfg.sec) {
            (true, true) => "%H:%M:%S",
            (true, false) => "%H:%M",
            (false, true) => "%I:%M:%S %p",
            _ => "%I:%M %p",
        })
        .to_string();
    let zone = if cfg.zone && known {
        format!(
            "UTC{}{:02}:{:02}{}",
            if offset >= 0 { '+' } else { '-' },
            offset.abs() / 60,
            offset.abs() % 60,
            if dst { " 夏令时" } else { "" }
        )
    } else {
        String::new()
    };
    Clock { date, time, zone }
}
pub fn result_time(ms: i64) -> String {
    use chrono::{DateTime, TimeDelta};
    let offset = TimeDelta::minutes(i64::from(zone().0));
    let t = DateTime::from_timestamp_millis(ms).unwrap_or_default() + offset;
    let now = DateTime::from_timestamp_millis(crate::now_ms()).unwrap_or_default() + offset;
    t.format(if t.date_naive() == now.date_naive() {
        "%H:%M:%S"
    } else {
        "%m-%d %H:%M:%S"
    })
    .to_string()
}
