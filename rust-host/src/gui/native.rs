//! Win32 plumbing. Application state is exclusively owned by the outer pump.
//! Window procedures enqueue input, never re-enter a mutable Host reference.
use super::*;
use crate::win::{wide, Instance};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::EM_LIMITTEXT, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, Shell::*,
        WindowsAndMessaging::*,
    },
};
const TRAY: u32 = WM_APP + 41;
const HEALTH: u32 = WM_APP + 42;
const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
const CLASS: &str = "AI-Monitor-Rust-Companion";
#[derive(Debug)]
enum Event {
    Close,
    Show,
    Exit(&'static str),
    ResetTray,
    Menu,
    Power(bool),
    Lock(bool),
    Press(i32, i32),
    Release(i32, i32),
    Move(i32, i32),
    Cancel,
    Wheel(i32),
    Key(u16),
    Resize,
}
thread_local! {
 static EVENTS:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};
 static FRAMES:RefCell<Option<shell::Frames>>=const{RefCell::new(None)};
 static FENCE:RefCell<Option<crate::usb::link::LockSignal>>=const{RefCell::new(None)};
 static TASKBAR:Cell<u32>=const{Cell::new(0)};
 static LOCKED:Cell<bool>=const{Cell::new(true)};
 static NUMBERS:Cell<[isize;10]>=const{Cell::new([0;10])};
}
fn queue(e: Event) {
    EVENTS.with_borrow_mut(|q| {
        if q.len() > 256 && matches!(e, Event::Move(..)) {
            return;
        }
        if q.len() >= 1024 {
            q.retain(|v| matches!(v, Event::Lock(_) | Event::Power(_) | Event::Exit(_)));
            q.push_back(Event::Cancel)
        }
        q.push_back(e)
    })
}
fn privacy() {
    LOCKED.set(true);
    FENCE.with_borrow(|f| {
        if let Some(f) = f {
            f.blank()
        }
    })
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if TASKBAR.get() != 0 && msg == TASKBAR.get() {
        queue(Event::ResetTray);
        return 0;
    }
    let x = l as i16 as i32;
    let y = (l >> 16) as i16 as i32;
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            if !dc.is_null() {
                let mut shown = false;
                if !LOCKED.get() {
                    FRAMES.with(|cell| {
                        if let Ok(frames) = cell.try_borrow() {
                            if let Some(f) = frames.as_ref() {
                                f.out.blit(dc, [0, 0, r.right, r.bottom]);
                                shown = true
                            }
                        }
                    })
                }
                if !shown {
                    FillRect(dc, &r, GetStockObject(BLACK_BRUSH) as HBRUSH);
                }
            }
            EndPaint(h, &ps);
        }
        WM_CLOSE => queue(Event::Close),
        WM_SYSCOMMAND if (w as u32 & 0xfff0) == SC_MINIMIZE => queue(Event::Close),
        WM_SIZE if w == SIZE_MINIMIZED as usize => queue(Event::Close),
        WM_DESTROY => queue(Event::Exit("window_destroyed")),
        WM_QUERYENDSESSION => {
            privacy();
            return 1;
        }
        WM_ENDSESSION => {
            if w != 0 {
                privacy();
                queue(Event::Exit("windows_session_end"))
            } else {
                queue(Event::Lock(false))
            }
        }
        WM_WTSSESSION_CHANGE => match w {
            2 | 4 | 6 | 7 => {
                privacy();
                queue(Event::Lock(true));
                InvalidateRect(h, null(), 0);
            }
            1 | 3 | 5 | 8 => queue(Event::Lock(false)),
            _ => {}
        },
        WM_POWERBROADCAST => {
            match w {
                0x8013 => {
                    if let Some(on) = desktop::Power::display(l) {
                        queue(Event::Power(on))
                    }
                }
                4 => {
                    privacy();
                    queue(Event::Lock(true));
                    queue(Event::Power(false))
                }
                7 | 18 => {
                    queue(Event::Lock(false));
                    queue(Event::Power(true))
                }
                _ => {}
            }
            return 1;
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => queue(Event::Resize),
        TRAY => {
            if w == 1 {
                match l as u32 {
                    WM_LBUTTONUP => queue(Event::Show),
                    WM_RBUTTONUP => queue(Event::Menu),
                    _ => {}
                }
            }
        }
        // Numeric counters only. No port, serial number, titles or session data.
        HEALTH => return NUMBERS.get().get(w).copied().unwrap_or_default(),
        WM_LBUTTONDOWN => {
            SetCapture(h);
            queue(Event::Press(x, y))
        }
        WM_LBUTTONUP => {
            queue(Event::Release(x, y));
            ReleaseCapture();
        }
        WM_MOUSEMOVE if w & 1 == 1 => queue(Event::Move(x, y)),
        WM_CAPTURECHANGED | WM_CANCELMODE => queue(Event::Cancel),
        WM_MOUSEWHEEL => queue(Event::Wheel(if (w >> 16) as i16 > 0 { -1 } else { 1 })),
        WM_KEYDOWN | WM_SYSKEYDOWN
            if matches!(
                w as u16,
                VK_ESCAPE | VK_F2 | VK_F8 | VK_F9 | VK_F10 | VK_RETURN | VK_NEXT | VK_PRIOR
            ) =>
        {
            if l & (1 << 30) == 0 {
                queue(Event::Key(w as u16))
            }
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}

struct Window {
    hwnd: HWND,
    icon: HICON,
    module: HINSTANCE,
    edit: HWND,
    edit_font: HFONT,
    power: Option<desktop::Power>,
    tray: tray::Tray,
    geometry: (i32, i32, u32, bool),
    visible: bool,
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            self.power = None;
            self.remove();
            self.end_edit();
            if IsWindow(self.hwnd) != 0 {
                DestroyWindow(self.hwnd);
            }
            UnregisterClassW(wide(CLASS).as_ptr(), self.module);
        }
        EVENTS.with_borrow_mut(|q| q.clear());
        FRAMES.with_borrow_mut(|v| *v = None);
        FENCE.with_borrow_mut(|v| *v = None);
        NUMBERS.set([0; 10]);
        TASKBAR.set(0);
        LOCKED.set(true);
    }
}
impl Window {
    fn create() -> io::Result<Self> {
        unsafe {
            let module = GetModuleHandleW(null());
            if module.is_null() {
                return Err(io::Error::last_os_error());
            }
            // MAKEINTRESOURCEW(1) selects the executable's star-shield group.
            let icon = LoadIconW(module, std::ptr::without_provenance(1));
            if icon.is_null() {
                return Err(io::Error::last_os_error());
            }
            let name = wide(CLASS);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: module,
                hIcon: icon,
                hIconSm: icon,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: name.as_ptr(),
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 {
                return Err(io::Error::last_os_error());
            }
            TASKBAR.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
            let hwnd = CreateWindowExW(
                0,
                name.as_ptr(),
                wide("AI Monitor   ·   设备连接").as_ptr(),
                STYLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                520,
                570,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            if hwnd.is_null() {
                let err = io::Error::last_os_error();
                UnregisterClassW(name.as_ptr(), module);
                return Err(err);
            }
            Ok(Self {
                hwnd,
                icon,
                module,
                edit: null_mut(),
                edit_font: null_mut(),
                power: Some(desktop::Power::subscribe(hwnd)),
                tray: tray::Tray::default(),
                geometry: (0, 0, 0, false),
                visible: false,
            })
        }
    }
    fn refresh_tray(&mut self, a: &mut Host) {
        let state = a.status.state;
        let hwnd = self.hwnd;
        let icon = self.icon;
        let available = self
            .tray
            .poll(a.tick, state, |op| Self::shell_op(hwnd, icon, op, state));
        if a.tray != available {
            a.tray = available;
            a.dirty = true;
            runtime_log::record(if available {
                "tray status=available"
            } else {
                "tray status=retrying"
            });
        }
    }
    fn shell_op(hwnd: HWND, icon: HICON, op: tray::Op, state: State) -> bool {
        use tray::Op;
        if op == Op::Probe {
            let id = NOTIFYICONIDENTIFIER {
                cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: hwnd,
                uID: 1,
                ..Default::default()
            };
            let hr = unsafe { Shell_NotifyIconGetRect(&id, &mut RECT::default()) };
            if hr < 0 {
                runtime_log::record(&format!(
                    "tray action=Probe result=failed hresult=0x{hr:08x}"
                ))
            }
            return hr >= 0;
        }
        let command = match op {
            Op::Add => NIM_ADD,
            Op::Update => NIM_MODIFY,
            Op::Delete => NIM_DELETE,
            Op::Probe => return false,
        };
        let mut n = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: icon,
            ..Default::default()
        };
        if op != Op::Delete {
            let tip = format!("AI Monitor  V{}   ·   {}", crate::VERSION, state.label());
            for (slot, c) in n.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
                *slot = c;
            }
        }
        // Shell_NotifyIconW does not guarantee a last-error code. Never reuse a stale one.
        let (ok, code) = unsafe {
            SetLastError(0);
            let ok = Shell_NotifyIconW(command, &n) != 0;
            (ok, GetLastError())
        };
        if !ok {
            let value = if code == 0 {
                "none".into()
            } else {
                code.to_string()
            };
            runtime_log::record(&format!(
                "tray action={op:?} result=failed last_error={value}"
            ));
        } else if op != Op::Update {
            runtime_log::record(&format!("tray action={op:?} result=ok"));
        }
        ok
    }
    fn remove(&mut self) {
        // A timed-out notification may still be registered under our own HWND.
        Self::shell_op(self.hwnd, self.icon, tray::Op::Delete, State::Stopped);
        self.tray = tray::Tray::default();
    }
    fn create_menu() -> HMENU {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return null_mut();
            }
            if AppendMenuW(menu, MF_STRING, 1, wide("显示主程序").as_ptr()) == 0
                || AppendMenuW(menu, MF_STRING, 2, wide("退出").as_ptr()) == 0
            {
                DestroyMenu(menu);
                return null_mut();
            }
            menu
        }
    }
    fn menu(&self) {
        unsafe {
            let menu = Self::create_menu();
            if menu.is_null() {
                queue(Event::Show);
                return;
            }
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            SetForegroundWindow(self.hwnd);
            let answer = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                point.x,
                point.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            match answer {
                1 => queue(Event::Show),
                2 => queue(Event::Exit("tray_exit")),
                _ => {}
            }
        }
    }
    fn layout(&mut self, a: &Host) {
        let (w, h) = a.size();
        let zoom = a.ui.as_ref().map_or(100, |u| u.scale);
        let pin = a.ui.as_ref().is_some_and(|u| u.top);
        if self.geometry == (w, h, zoom, pin) {
            return;
        }
        let first = self.geometry.0 == 0;
        self.geometry = (w, h, zoom, pin);
        unsafe {
            let mut area = RECT::default();
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                &mut info,
            ) != 0
            {
                area = info.rcWork
            } else {
                SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
            }
            let mut r = RECT::default();
            AdjustWindowRectEx(&mut r, STYLE, 0, 0);
            let width = (area.right - area.left).max(480);
            let height = (area.bottom - area.top).max(390);
            let dx = r.right - r.left;
            let dy = r.bottom - r.top;
            let dpi = GetDpiForWindow(self.hwnd).max(96);
            let requested = if a.ui.is_some() {
                zoom as f64 / 100.
            } else {
                dpi as f64 / 96.
            };
            let scale = requested
                .min((width - dx - 12) as f64 / w as f64)
                .min((height - dy - 12) as f64 / h as f64);
            let ww = (w as f64 * scale).round() as i32 + dx;
            let wh = (h as f64 * scale).round() as i32 + dy;
            let mut prev = RECT::default();
            GetWindowRect(self.hwnd, &mut prev);
            let cx = if first {
                area.left + width / 2
            } else {
                (prev.left + prev.right) / 2
            };
            let cy = if first {
                area.top + height / 2
            } else {
                (prev.top + prev.bottom) / 2
            };
            SetWindowPos(
                self.hwnd,
                if pin { HWND_TOPMOST } else { HWND_NOTOPMOST },
                (cx - ww / 2).clamp(area.left, area.left + width - ww),
                (cy - wh / 2).clamp(area.top, area.top + height - wh),
                ww,
                wh,
                SWP_NOACTIVATE,
            );
            SetWindowTextW(self.hwnd, wide(a.header()).as_ptr());
        }
    }
    fn show(&mut self, a: &mut Host) {
        self.layout(a);
        a.dirty = true;
        unsafe {
            ShowWindow(self.hwnd, SW_RESTORE);
            // STARTF_USESHOWWINDOW can override the first ShowWindow call.
            if IsWindowVisible(self.hwnd) == 0 {
                ShowWindow(self.hwnd, SW_SHOW);
            }
            self.visible = IsWindowVisible(self.hwnd) != 0;
            SetForegroundWindow(self.hwnd);
        }
    }
    fn hide(&mut self, a: &mut Host) {
        self.visible = false;
        a.down = None;
        if let Some(f) = &mut a.ui {
            f.opened = None;
            f.since = a.tick;
            f.frames = 0
        }
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
        FRAMES.with_borrow_mut(|f| *f = None);
    }
    fn client(&self) -> (i32, i32) {
        let mut r = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut r);
        }
        (r.right.max(1), r.bottom.max(1))
    }
    fn pos(&self, x: i32, y: i32) -> (i32, i32) {
        let (w, h) = self.client();
        (
            (x * self.geometry.0).div_euclid(w),
            (y * self.geometry.1).div_euclid(h),
        )
    }
    fn end_edit(&mut self) {
        unsafe {
            if !self.edit.is_null() {
                DestroyWindow(self.edit);
                self.edit = null_mut();
            }
            if !self.edit_font.is_null() {
                DeleteObject(self.edit_font);
                self.edit_font = null_mut();
            }
        }
    }
    fn sync_editor(&mut self, a: &mut Host) {
        if !self.visible || !matches!(a.overlay, Overlay::Editor(..)) || a.host_lock {
            self.end_edit();
            return;
        }
        if !self.edit.is_null() {
            return;
        }
        let (w, h) = self.client();
        let (width, height) = a.size();
        unsafe {
            self.edit = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                wide("EDIT").as_ptr(),
                wide(a.input.as_deref().unwrap_or("")).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                (width - 466) * w / (2 * width),
                ((height - 540) / 2 + 219) * h / height,
                466 * w / width,
                43 * h / height,
                self.hwnd,
                null_mut(),
                self.module,
                null(),
            );
            if self.edit.is_null() {
                a.action(Cmd::Cancel, 0);
                a.note("无法打开编辑框");
                return;
            }
            self.edit_font = CreateFontW(
                -19 * h / height,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                wide("Microsoft YaHei UI").as_ptr(),
            );
            SendMessageW(self.edit, WM_SETFONT, self.edit_font as usize, 1);
            SendMessageW(self.edit, EM_LIMITTEXT, 140, 0);
            SetFocus(self.edit);
        }
    }
    fn read_editor(&self, a: &mut Host) {
        if !self.edit.is_null() {
            let mut raw = [0; 282];
            unsafe {
                GetWindowTextW(self.edit, raw.as_mut_ptr(), 282);
            }
            a.input = Some(win::text(&raw))
        }
    }
    fn key(&mut self, a: &mut Host, k: u16) {
        if a.host_lock {
            return;
        }
        let cmd = match k {
            VK_ESCAPE => Cmd::Back,
            VK_RETURN if !self.edit.is_null() => Cmd::Apply,
            VK_F10 if a.ui.is_some() => Cmd::Lite,
            VK_F2 if a.overlay == Overlay::None => Cmd::Panel,
            VK_F8 => Cmd::Audit,
            VK_F9 => Cmd::Device,
            VK_PRIOR => {
                a.wheel(-1);
                return;
            }
            VK_NEXT => {
                a.wheel(1);
                return;
            }
            _ => return,
        };
        a.action(cmd, 0)
    }
    fn handle(&mut self, a: &mut Host, event: Event) {
        self.read_editor(a);
        match event {
            Event::Close => {
                if !a.tray && self.visible {
                    runtime_log::record("window action=hide tray=unavailable");
                }
                self.hide(a)
            }
            Event::Show if !a.host_lock => self.show(a),
            Event::Exit(reason) => a.exit = Some(reason),
            Event::ResetTray => {
                self.tray.reset();
                runtime_log::record("tray action=TaskbarCreated");
            }
            Event::Menu if !a.host_lock => self.menu(),
            Event::Lock(locked) => {
                a.host_lock = locked || desktop::session_locked();
                a.sync_power();
                LOCKED.set(a.host_lock);
                a.dirty = true
            }
            Event::Power(on) => {
                a.screen_on = on;
                a.sync_power()
            }
            Event::Resize => {
                self.geometry.0 = 0;
                a.dirty = true
            }
            Event::Press(x, y) if self.visible => {
                let (x, y) = self.pos(x, y);
                let hit = FRAMES.with_borrow(|f| f.as_ref().and_then(|f| f.out.at(x, y)).cloned());
                a.press(hit, x, y)
            }
            Event::Release(x, y) if self.visible => {
                let (x, y) = self.pos(x, y);
                let hit = FRAMES.with_borrow(|f| f.as_ref().and_then(|f| f.out.at(x, y)).cloned());
                a.release(hit.as_ref(), x, y)
            }
            Event::Move(x, y) => {
                let (x, y) = self.pos(x, y);
                a.drag(x, y)
            }
            Event::Cancel => a.down = None,
            Event::Wheel(n) if self.visible => a.wheel(n),
            Event::Key(k) if self.visible => self.key(a, k),
            _ => {}
        }
    }
    fn paint(&mut self, a: &mut Host) -> io::Result<()> {
        self.layout(a);
        self.sync_editor(a);
        FRAMES.with_borrow_mut(|v| -> io::Result<()> {
            if v.is_none() {
                *v = Some(shell::Frames::new()?)
            }
            v.as_mut().unwrap().paint(a)
        })?;
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
            UpdateWindow(self.hwnd);
        }
        Ok(())
    }
    fn counts(&mut self, a: &Host) {
        let s = &a.status;
        let (syncs, pongs) = (s.syncs as isize, s.pongs as isize);
        NUMBERS.set([
            a.tray as isize,
            self.visible as isize,
            a.ui.is_some() as isize,
            (s.state == State::Ready) as isize,
            syncs,
            pongs,
            s.retries as isize,
            s.rejected as isize,
            a.live.as_ref().map_or(0, |m| m.active()) as isize,
            a.d.demo as isize,
        ]);
    }
}

#[derive(Default, Debug)]
struct Args {
    full: bool,
    show: bool,
    auto: bool,
    offline: bool,
    startup: bool,
    port: Option<String>,
}
fn parse(raw: &[String]) -> Option<Args> {
    let mut list: Vec<_> = raw.iter().map(String::as_str).collect();
    let mut args = Args::default();
    if let [.., "--port", port] = list.as_slice() {
        let port = port.to_ascii_uppercase();
        if !config::valid_port(&port) {
            return None;
        }
        args.port = Some(port);
        list.truncate(list.len() - 2);
    }
    match list.as_slice() {
        [] => {}
        ["--startup"] => args.startup = true,
        ["--live"] => args.auto = true,
        ["--full"] | ["--full", "--connect"] | ["--full", "--offline"] => {
            args.full = true;
            args.show = true;
            args.auto = true
        }
        ["--show"] | ["--show", "--connect"] | ["--show", "--offline"] => args.show = true,
        _ => return None,
    }
    args.offline = list.contains(&"--offline");
    args.auto |= list.contains(&"--connect") || args.port.is_some();
    Some(args)
}
fn pump(a: &mut Host, instance: &Instance, background: bool) -> io::Result<()> {
    let mut window = Window::create()?;
    let start = Instant::now();
    window.refresh_tray(a);
    a.host_lock = desktop::session_locked();
    LOCKED.set(a.host_lock);
    a.sync_power();
    if !a.tray || !background {
        window.show(a)
    }
    let mut next_check = 0;
    let mut paint_next = 0;
    while a.exit.is_none() {
        let tick = start.elapsed().as_millis() as u64;
        a.tick = tick;
        a.now = crate::now_ms();
        FENCE.with_borrow_mut(|f| *f = a.link.as_ref().map(Link::lock_signal));
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..128 {
                if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                if msg.message == WM_QUIT {
                    a.exit = Some("wm_quit");
                    break;
                }
                if msg.hwnd == window.edit
                    && !window.edit.is_null()
                    && msg.message == WM_KEYDOWN
                    && matches!(msg.wParam as u16, VK_RETURN | VK_ESCAPE | VK_F10)
                {
                    queue(Event::Key(msg.wParam as u16));
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if tick >= next_check {
            next_check = tick + 750;
            let locked = desktop::session_locked();
            if locked != a.host_lock {
                if locked {
                    privacy()
                }
                queue(Event::Lock(locked))
            }
        }
        if instance.pending() {
            queue(Event::Show)
        }
        while let Some(e) = EVENTS.with_borrow_mut(VecDeque::pop_front) {
            window.handle(a, e);
            if a.exit.is_some() {
                break;
            }
        }
        if a.exit.is_some() {
            break;
        }
        a.update(tick, a.now);
        window.refresh_tray(a);
        if !window.visible {
            window.sync_editor(a)
        } else if a.dirty || tick >= paint_next {
            window.paint(a)?;
            paint_next = tick
                + if a.ui.is_none() {
                    400
                } else if a.overlay == Overlay::Diagnostic {
                    200
                } else if a.host_lock {
                    500
                } else {
                    33
                };
        }
        window.counts(a);
        a.dirty = false;
        let delay =
            if window.visible && a.ui.is_some() || a.live.is_some() || a.status.state.connected() {
                16
            } else {
                90
            };
        unsafe {
            MsgWaitForMultipleObjectsEx(0, null(), delay, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
    runtime_log::record(&format!(
        "exit_requested reason={}",
        a.exit.unwrap_or("unknown")
    ));
    a.send_blank();
    a.link = None;
    a.live = None;
    a.ui = None;
    Ok(())
}
fn run(args: Args) -> io::Result<()> {
    let instance = Instance::open()?;
    if !instance.first {
        if !args.startup {
            instance.signal()
        }
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let root = exe.parent().ok_or(io::ErrorKind::NotFound)?.to_owned();
    runtime_log::start(&root);
    let result = primary(args, exe, root, &instance);
    match &result {
        Ok(reason) => runtime_log::record(&format!("end reason={reason}")),
        Err(err) => runtime_log::record(&format!(
            "runtime_error kind={:?} code={:?}",
            err.kind(),
            err.raw_os_error()
        )),
    }
    result.map(|_| ())
}
fn primary(
    args: Args,
    exe: PathBuf,
    root: PathBuf,
    instance: &Instance,
) -> io::Result<&'static str> {
    let store = Store { root };
    let startup = crate::startup::folder().ok();
    let (mut cfg, bad) = store.read();
    if let Some(port) = args.port {
        cfg.port = port
    }
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?;
    let mut a = Host::new(store, exe, startup, home, cfg);
    a.refresh_startup();
    if bad {
        a.warning = "设置异常，已限制为仅状态，请重新检查监测设置".into()
    }
    if !args.offline && (args.auto || a.d.cfg.auto_connect) {
        a.connect()
    }
    if args.full {
        a.action(Cmd::Full, 0)
    }
    let background = a.d.cfg.background && !args.show && a.warning.is_empty();
    pump(&mut a, instance, background)?;
    Ok(a.exit.unwrap_or("unknown"))
}
pub fn launch(raw: &[String]) -> i32 {
    let Some(args) = parse(raw) else { return 2 };
    match run(args) {
        Ok(()) => 0,
        Err(_) => {
            unsafe {
                MessageBoxW(
                    null_mut(),
                    wide("启动失败。请检查文件是否完整、程序目录是否可写。").as_ptr(),
                    wide("AI Monitor").as_ptr(),
                    MB_ICONERROR,
                );
            }
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_the_supported_switches() {
        for args in [
            vec![],
            vec!["--show"],
            vec!["--full", "--offline"],
            vec!["--live"],
            vec!["--startup"],
            vec!["--show", "--connect", "--port", "COM17"],
        ] {
            let args: Vec<_> = args.into_iter().map(str::to_owned).collect();
            assert!(parse(&args).is_some());
        }
        for args in [
            vec!["--port", "COM0"],
            vec!["--port", "COM3/other"],
            vec!["--full", "--startup"],
            vec!["--show", "--offline", "--live"],
        ] {
            let args: Vec<_> = args.into_iter().map(str::to_owned).collect();
            assert!(parse(&args).is_none())
        }
    }
}

#[cfg(test)]
mod os_checks {
    use super::*;
    #[test]
    fn hidden_window_icon_tray_queue_and_exit() {
        let mut w = Window::create().unwrap();
        let h = w.hwnd;
        assert_eq!(unsafe { IsWindowVisible(h) }, 0);
        let mut a = super::super::check::isolated(std::path::Path::new(env!("CARGO_MANIFEST_DIR")));
        a.tray = false;
        w.refresh_tray(&mut a);
        assert!(a.tray);
        w.layout(&a);
        w.counts(&a);
        assert_eq!(unsafe { SendMessageW(h, HEALTH, 0, 0) }, 1);
        unsafe {
            SendMessageW(h, TRAY, 1, WM_LBUTTONUP as isize);
            SendMessageW(h, TRAY, 1, WM_RBUTTONUP as isize);
            SendMessageW(h, WM_CLOSE, 0, 0);
        }
        let events = EVENTS.with_borrow_mut(|q| q.drain(..).collect::<Vec<_>>());
        assert!(events
            .windows(3)
            .any(|v| matches!(v, [Event::Show, Event::Menu, Event::Close])));
        w.handle(&mut a, Event::Close);
        assert!(a.exit.is_none());
        w.handle(&mut a, Event::Key(VK_F8));
        assert!(a.ui.is_none());
        // Dispatch native messages while IsWindowVisible remains false. The
        // frame is rendered in the private DIB, never in the foreground.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        a.store.root = root.to_owned();
        w.visible = true;
        w.paint(&mut a).unwrap();
        let dispatch = |w: &mut Window, a: &mut Host, msg: u32, key: usize, lp: isize| {
            unsafe {
                SendMessageW(w.hwnd, msg, key, lp);
            }
            while let Some(e) = EVENTS.with_borrow_mut(VecDeque::pop_front) {
                w.handle(a, e)
            }
            assert_eq!(unsafe { IsWindowVisible(w.hwnd) }, 0);
        };
        let (cw, ch) = w.client();
        let xy = ((cw * 421 / 516) | ((ch * 495 / 540) << 16)) as isize;
        dispatch(&mut w, &mut a, WM_LBUTTONDOWN, 1, xy);
        dispatch(&mut w, &mut a, WM_LBUTTONUP, 0, xy);
        assert!(a.ui.is_some() && a.d.demo);
        w.paint(&mut a).unwrap();
        dispatch(&mut w, &mut a, WM_KEYDOWN, VK_F8 as usize, 0);
        assert_eq!(a.overlay, Overlay::Diagnostic);
        dispatch(&mut w, &mut a, WM_KEYDOWN, VK_F9 as usize, 0);
        assert_eq!(a.overlay, Overlay::Device);
        dispatch(&mut w, &mut a, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
        assert!(a.exit.is_none() && !w.visible && a.ui.is_some());
        w.visible = true;
        dispatch(&mut w, &mut a, WM_SYSKEYDOWN, VK_F10 as usize, 0);
        w.paint(&mut a).unwrap();
        assert!(a.ui.is_none() && a.overlay == Overlay::None);
        dispatch(&mut w, &mut a, WM_CLOSE, 0, 0);
        assert!(!w.visible && a.exit.is_none());
        unsafe {
            let menu = Window::create_menu();
            assert!(!menu.is_null() && GetMenuItemCount(menu) == 2);
            for (id, label) in [(1, "显示主程序"), (2, "退出")] {
                let mut name = [0u16; 32];
                assert_ne!(
                    GetMenuStringW(menu, id, name.as_mut_ptr(), 32, MF_BYCOMMAND),
                    0
                );
                assert_eq!(win::text(&name), label);
            }
            DestroyMenu(menu);
        }
        assert_eq!(unsafe { IsWindowVisible(h) }, 0);
        // Remove just the test icon behind the state machine's back, like an Explorer reset.
        assert!(Window::shell_op(
            w.hwnd,
            w.icon,
            tray::Op::Delete,
            State::Stopped
        ));
        a.tick += 30_001;
        w.refresh_tray(&mut a);
        assert!(!a.tray && !w.visible && a.exit.is_none());
        a.tick += 999;
        w.refresh_tray(&mut a);
        assert!(!a.tray);
        a.tick += 1;
        w.refresh_tray(&mut a);
        assert!(a.tray && !w.visible && a.exit.is_none());
        w.remove();
        a.tray = false;
        for full in [false, true] {
            if full {
                a.action(Cmd::Full, 0);
            }
            for (msg, arg) in [
                (WM_CLOSE, 0),
                (WM_SYSCOMMAND, SC_MINIMIZE as usize),
                (WM_SIZE, SIZE_MINIMIZED as usize),
                (WM_SYSCOMMAND, SC_CLOSE as usize),
            ] {
                w.visible = true;
                dispatch(&mut w, &mut a, msg, arg, 0);
                assert!(!w.visible && a.exit.is_none());
                assert_eq!(a.ui.is_some(), full);
            }
        }
        dispatch(&mut w, &mut a, TASKBAR.get(), 0, 0);
        w.refresh_tray(&mut a);
        assert!(a.tray && !w.visible && a.exit.is_none());
        w.handle(&mut a, Event::Exit("tray_exit"));
        assert_eq!(a.exit, Some("tray_exit"));
        drop(w);
        assert_eq!(unsafe { IsWindow(h) }, 0);
    }
}
