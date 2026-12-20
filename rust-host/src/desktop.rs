//! Top-level window/process inventory, power notifications and verified focus.
use crate::{
    lifecycle::Windows,
    model::*,
    win::{text, wide, Owned},
};
use std::{
    collections::HashMap,
    io,
    ptr::{null, null_mut},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::*,
        Graphics::Dwm::DwmGetWindowAttribute,
        System::{Diagnostics::ToolHelp::*, Power::*, RemoteDesktop::*},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
};

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct AppProcess {
    pub pids: Vec<u32>,
    pub handles: Vec<isize>,
    pub shown: Vec<isize>,
    pub front: Option<isize>,
}
impl AppProcess {
    pub fn changed(&self, old: &Self) -> bool {
        !self.pids.is_empty()
            && !old.pids.is_empty()
            && !self.pids.iter().any(|p| old.pids.contains(p))
    }
    pub fn label(&self) -> &'static str {
        if self.front.is_some() {
            "前台运行"
        } else if !self.shown.is_empty() {
            "窗口运行"
        } else if !self.handles.is_empty() {
            "已最小化"
        } else {
            "后台驻留"
        }
    }
}
pub type Inventory = [AppProcess; 5];
pub fn app_id(exe: &str) -> Option<App> {
    Some(match exe.to_ascii_lowercase().as_str() {
        "codex.exe" | "chatgpt.exe" => 0,
        "deepseek harness.exe" => 1,
        "doubao.exe" => 2,
        "kimi code.exe" => 3,
        "workbuddy-app.exe" => 4,
        _ => return None,
    })
}
struct Collector {
    processes: HashMap<u32, App>,
    out: Inventory,
}
unsafe extern "system" fn collect(hwnd: HWND, ctx: LPARAM) -> i32 {
    let c = &mut *(ctx as *mut Collector);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let Some(&app) = c.processes.get(&pid) else {
        return 1;
    };
    if IsWindowVisible(hwnd) == 0
        || !GetWindow(hwnd, GW_OWNER).is_null()
        || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
    {
        return 1;
    }
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(hwnd, 14, (&mut cloaked as *mut u32).cast(), 4);
    if cloaked != 0 {
        return 1;
    }
    let a = &mut c.out[app];
    a.handles.push(hwnd as isize);
    if IsIconic(hwnd) == 0 {
        a.shown.push(hwnd as isize);
        if GetForegroundWindow() == hwnd {
            a.front = Some(hwnd as isize)
        }
    }
    1
}
pub fn probe() -> io::Result<Inventory> {
    let mut c = Collector {
        processes: HashMap::new(),
        out: Default::default(),
    };
    unsafe {
        let h = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0))?;
        let mut row = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(h.0, &mut row) == 0 {
            return Err(io::Error::last_os_error());
        }
        loop {
            if let Some(i) = app_id(&text(&row.szExeFile)) {
                c.out[i].pids.push(row.th32ProcessID);
                c.processes.insert(row.th32ProcessID, i);
            }
            if Process32NextW(h.0, &mut row) == 0 {
                if GetLastError() != ERROR_NO_MORE_FILES {
                    return Err(io::Error::last_os_error());
                }
                break;
            }
        }
        if EnumWindows(Some(collect), (&mut c as *mut Collector) as isize) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(c.out)
}
#[derive(Default)]
pub struct Visibility {
    shown: Vec<isize>,
    hidden: Stamp,
    handles: Vec<(isize, Stamp)>,
}
impl Visibility {
    pub fn sample(&mut self, app: &AppProcess, now: Stamp) -> Windows {
        if !self.shown.is_empty() && app.shown.is_empty() {
            self.hidden = now
        }
        self.handles.retain(|(_, at)| now - *at <= HISTORY);
        for h in &self.shown {
            if !app.shown.contains(h) {
                self.handles.retain(|(id, _)| h != id);
                self.handles.push((*h, now))
            }
        }
        if self.handles.len() > 512 {
            self.handles.drain(..self.handles.len() - 512);
        }
        self.shown.clone_from(&app.shown);
        Windows {
            label: app.label(),
            hidden: self.hidden,
            per_window: self.handles.clone(),
            busy: false,
        }
    }
}
pub fn session_locked() -> bool {
    unsafe {
        let mut buf = null_mut();
        let mut bytes = 0;
        if WTSQuerySessionInformationW(null_mut(), u32::MAX, 25, &mut buf, &mut bytes) == 0
            || buf.is_null()
        {
            return true;
        }
        // WTSINFOEXW: DWORD Level, 4-byte pad; first three Level1 fields.
        let locked = bytes < 20
            || std::ptr::read_unaligned(buf.cast::<u32>()) != 1
            || std::ptr::read_unaligned(buf.cast::<u32>().add(4)) != 1;
        WTSFreeMemory(buf.cast());
        locked
    }
}
const DISPLAY: GUID = GUID::from_u128(0x2b84c20e_ad23_4ddf_93db_05ffbd7efca5);
pub struct Power {
    hwnd: HWND,
    handle: HPOWERNOTIFY,
}
impl Power {
    /// # Safety
    /// The window must belong to the calling thread for the subscription lifetime.
    pub unsafe fn subscribe(hwnd: HWND) -> Self {
        WTSRegisterSessionNotification(hwnd, 0);
        Self {
            hwnd,
            handle: RegisterPowerSettingNotification(hwnd, &DISPLAY, 0),
        }
    }
    /// # Safety
    /// Only call for a synchronous PBT_POWERSETTINGCHANGE notification.
    pub unsafe fn display(lp: LPARAM) -> Option<bool> {
        if lp == 0 {
            return None;
        }
        let p = lp as *const u8;
        if std::ptr::read_unaligned(p.cast::<u128>())
            != u128::from_le_bytes(std::mem::transmute::<GUID, [u8; 16]>(DISPLAY))
            || std::ptr::read_unaligned(p.add(16).cast::<u32>()) < 4
        {
            return None;
        }
        match std::ptr::read_unaligned(p.add(20).cast::<u32>()) {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}
impl Drop for Power {
    fn drop(&mut self) {
        unsafe {
            if self.handle != 0 {
                UnregisterPowerSettingNotification(self.handle);
            }
            WTSUnRegisterSessionNotification(self.hwnd);
        }
    }
}

pub const MESSAGES: [&str; 7] = [
    "正在请求切换",
    "已切换到应用窗口",
    "应用已在前台",
    "未切换，请点击电脑任务栏",
    "未找到应用窗口",
    "未确认切换，请在电脑查看",
    "目标已更新，请重新点击",
];
pub fn thread_uri(s: &str) -> Option<String> {
    (s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        }))
    .then(|| format!("codex://threads/{s}"))
}
fn activate(h: HWND) {
    unsafe {
        if IsWindow(h) == 0 || IsWindowEnabled(h) == 0 || IsHungAppWindow(h) != 0 {
            return;
        }
        if !crate::uia::focus(h as isize) && GetForegroundWindow() != h {
            SetForegroundWindow(h);
        }
    }
}
pub struct Activation {
    pub key: Key,
    pub previous: bool,
    pub target: String,
    handle: isize,
    pid: u32,
    restored: bool,
    at: u64,
    next: u64,
    code: u8,
}
impl Activation {
    pub fn begin(j: &Job, target: String, tick: u64) -> io::Result<Self> {
        let a = &probe()?[j.app()];
        let handle = a.front.or_else(|| a.handles.first().copied()).unwrap_or(0);
        let h = handle as HWND;
        let mut pid = 0;
        let mut code = 0;
        let mut restored = false;
        unsafe {
            if !h.is_null() {
                GetWindowThreadProcessId(h, &mut pid);
            }
            if !a.pids.contains(&pid) || session_locked() {
                code = 4
            } else {
                if j.app() == 0 && !j.previous {
                    if let Some(uri) = thread_uri(&j.key.sid) {
                        ShellExecuteW(
                            null_mut(),
                            null(),
                            wide(uri).as_ptr(),
                            null(),
                            null(),
                            SW_SHOWNORMAL,
                        );
                    }
                }
                if a.front.is_some() {
                    code = 2
                } else if IsIconic(h) != 0 {
                    ShowWindowAsync(h, SW_RESTORE);
                    restored = true
                } else {
                    activate(h)
                }
            }
        }
        Ok(Self {
            key: j.key.clone(),
            previous: j.previous,
            target,
            handle,
            pid,
            restored,
            at: tick,
            next: tick,
            code,
        })
    }
    pub fn poll(&mut self, tick: u64) -> u8 {
        if self.code != 0 || tick < self.next {
            return self.code;
        }
        self.next = tick + 65;
        let Ok(apps) = probe() else { return 5 };
        let a = &apps[self.key.app];
        let hwnd = self.handle as HWND;
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if pid != self.pid || !a.pids.contains(&pid) || !a.handles.contains(&self.handle) {
            return 6;
        }
        if a.front == Some(self.handle) {
            return 1;
        }
        if tick.saturating_sub(self.at) >= 1800 {
            let info = FLASHWINFO {
                cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                hwnd,
                dwFlags: FLASHW_TRAY,
                uCount: 3,
                dwTimeout: 0,
            };
            unsafe {
                FlashWindowEx(&info);
            }
            return 3;
        }
        if self.restored && a.shown.contains(&self.handle) && !session_locked() {
            self.restored = false;
            activate(hwnd)
        }
        0
    }
}
