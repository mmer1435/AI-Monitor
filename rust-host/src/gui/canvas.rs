//! Windows GDI back buffers only. No access to desktop or other windows' pixels.
use super::Cmd;
use crate::{model::Status, win::wide};
use std::{collections::HashMap, io, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{
        DestroyIcon, DrawIconEx, LoadImageW, DI_NORMAL, IMAGE_ICON, LR_LOADFROMFILE,
    },
};
pub const BG: u32 = 0x0b0e14;
pub const CARD: u32 = 0x151a23;
pub const LINE: u32 = 0x2b3340;
pub const FG: u32 = 0xf5f7fa;
pub const SUB: u32 = 0xa2adbd;
pub const MUTED: u32 = 0x8491a3;
pub const BLUE: u32 = 0x78aeff;
pub const TEAL: u32 = 0x4bd5b0;
pub const RED: u32 = 0xff7887;
pub const GOLD: u32 = 0xffca57;
pub const SOFT: u32 = 0x202836;
pub const SEL: u32 = 0x203864;
pub const PRIMARY: u32 = 0x275cd6;
pub type Area = [i32; 4];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub area: Area,
    pub cmd: Cmd,
}
impl Hit {
    pub fn inside(&self, x: i32, y: i32) -> bool {
        let [l, t, w, h] = self.area;
        x >= l && y >= t && x < l + w && y < t + h
    }
}
fn win_color(v: u32) -> u32 {
    v.swap_bytes() >> 8
}
fn blend(a: u32, b: u32, f: u32) -> u32 {
    let f = f.min(256);
    let m = 256 - f;
    (((a & 0xff00ff) * m + (b & 0xff00ff) * f) & 0xff00ff00
        | (((a & 0xff00) * m + (b & 0xff00) * f) & 0xff0000))
        >> 8
}
struct Icon {
    w: i32,
    h: i32,
    data: Vec<u8>,
}
fn decode(path: &Path) -> Option<Icon> {
    let bytes = crate::config::limited_read(path, 2 << 20).ok()?;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = decoder.read_info().ok()?;
    let mut data = vec![0; r.output_buffer_size().filter(|n| *n <= 4 << 20)?];
    let info = r.next_frame(&mut data).ok()?;
    let w = info.width as i32;
    let h = info.height as i32;
    if info.color_type != png::ColorType::Rgba
        || info.bit_depth != png::BitDepth::Eight
        || w < 1
        || h < 1
        || w > 1024
        || h > 1024
    {
        return None;
    }
    let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
    for (i, p) in data.as_chunks::<4>().0.iter().enumerate() {
        if p[3] != 0 {
            let x = i as i32 % w;
            let y = i as i32 / w;
            left = left.min(x);
            right = right.max(x + 1);
            top = top.min(y);
            bottom = bottom.max(y + 1)
        }
    }
    if right <= left || bottom <= top {
        return None;
    }
    let mut crop = vec![];
    for y in top..bottom {
        crop.extend_from_slice(&data[((y * w + left) * 4) as usize..((y * w + right) * 4) as usize])
    }
    Some(Icon {
        w: right - left,
        h: bottom - top,
        data: crop,
    })
}
impl Icon {
    fn resized(&self, size: i32) -> Self {
        let scale = size as f32 / self.w.max(self.h) as f32;
        let (w, h) = (
            ((self.w as f32 * scale).round() as i32).max(1),
            ((self.h as f32 * scale).round() as i32).max(1),
        );
        let mut data = vec![];
        for y in 0..h {
            for x in 0..w {
                let mut a = 0;
                let mut rgb = [0; 3];
                let mut n = 0;
                for row in y * self.h / h..((y + 1) * self.h / h).max(y * self.h / h + 1) {
                    for col in x * self.w / w..((x + 1) * self.w / w).max(x * self.w / w + 1) {
                        let idx = ((row * self.w + col) * 4) as usize;
                        let opacity = u32::from(self.data[idx + 3]);
                        for (j, c) in rgb.iter_mut().enumerate() {
                            *c += u32::from(self.data[idx + j]) * opacity
                        }
                        a += opacity;
                        n += 1;
                    }
                }
                for c in rgb {
                    data.push((c / a.max(1)) as u8)
                }
                data.push((a / n) as u8)
            }
        }
        Self { w, h, data }
    }
}
pub struct Icons {
    original: [Option<Icon>; 5],
    cache: HashMap<(usize, i32), Icon>,
    codex: *mut std::ffi::c_void,
}
impl Icons {
    pub fn load(root: &Path) -> Self {
        let base = root.join("assets/icons");
        let codex = unsafe {
            LoadImageW(
                null_mut(),
                wide(base.join("codex-light.ico")).as_ptr(),
                IMAGE_ICON,
                128,
                128,
                LR_LOADFROMFILE,
            )
        };
        Self {
            original: std::array::from_fn(|i| decode(&base.join(format!("{i}.png")))),
            cache: HashMap::new(),
            codex,
        }
    }
    pub fn complete(&self) -> bool {
        self.original.iter().all(Option::is_some) && !self.codex.is_null()
    }
}
impl Drop for Icons {
    fn drop(&mut self) {
        if !self.codex.is_null() {
            unsafe {
                DestroyIcon(self.codex);
            }
        }
    }
}
pub struct Canvas {
    dc: HDC,
    old: HGDIOBJ,
    bmp: HBITMAP,
    ptr: *mut u32,
    fonts: HashMap<(i32, bool), HFONT>,
    pub w: i32,
    pub h: i32,
    pub hits: Vec<Hit>,
    pub displayed: [Option<&'static str>; 5],
    pub read: Option<u64>,
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
            for f in self.fonts.values() {
                DeleteObject(*f);
            }
        }
    }
}
impl Canvas {
    pub fn new(w: i32, h: i32) -> io::Result<Self> {
        if !(1..=2048).contains(&w) || !(1..=1536).contains(&h) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut ptr = null_mut();
            let bmp = CreateDIBSection(dc, &header, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
            if bmp.is_null() || ptr.is_null() {
                DeleteDC(dc);
                return Err(io::Error::last_os_error());
            }
            let old = SelectObject(dc, bmp);
            if old.is_null() {
                DeleteObject(bmp);
                DeleteDC(dc);
                return Err(io::Error::last_os_error());
            }
            SetBkMode(dc, TRANSPARENT as i32);
            SelectObject(dc, GetStockObject(DC_BRUSH));
            SelectObject(dc, GetStockObject(DC_PEN));
            Ok(Self {
                dc,
                old,
                bmp,
                ptr: ptr.cast(),
                fonts: HashMap::new(),
                w,
                h,
                hits: vec![],
                displayed: [None; 5],
                read: None,
            })
        }
    }
    pub fn reset(&mut self, color: u32) {
        self.hits.clear();
        self.displayed = [None; 5];
        self.read = None;
        self.rect([0, 0, self.w, self.h], 0, color);
    }
    pub fn pixels(&mut self) -> &mut [u32] {
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.ptr, (self.w * self.h) as usize)
        }
    }
    pub fn fade(&mut self, old: &[u32], n: u32) {
        for (c, &src) in self.pixels().iter_mut().zip(old.iter()) {
            *c = blend(src, *c, n)
        }
    }
    pub fn adjust(&mut self, bright: u8, rotated: bool) {
        if bright != 100 {
            let f = 128 + u32::from(bright) * 128 / 100;
            for c in self.pixels() {
                *c = blend(0, *c, f)
            }
        }
        if rotated {
            self.pixels().reverse();
            for hit in &mut self.hits {
                let [x, y, w, h] = hit.area;
                hit.area = [self.w - x - w, self.h - y - h, w, h]
            }
        }
    }
    /// # Safety
    /// The destination must be a valid private or BeginPaint DC for this process.
    pub unsafe fn blit(&self, dest: HDC, [x, y, w, h]: Area) {
        if self.w == w && self.h == h {
            BitBlt(dest, x, y, w, h, self.dc, 0, 0, SRCCOPY);
        } else {
            SetStretchBltMode(dest, HALFTONE);
            SetBrushOrgEx(dest, 0, 0, null_mut());
            StretchBlt(dest, x, y, w, h, self.dc, 0, 0, self.w, self.h, SRCCOPY);
        }
    }
    pub fn place(&mut self, child: &Canvas, x: i32, y: i32) {
        unsafe { child.blit(self.dc, [x, y, child.w, child.h]) }
        self.hits.extend(child.hits.iter().cloned().map(|mut h| {
            h.area[0] += x;
            h.area[1] += y;
            h
        }));
        self.read = child.read;
        self.displayed = child.displayed;
    }
    pub fn hit(&mut self, area: Area, cmd: Cmd) {
        if cmd != Cmd::None {
            self.hits.push(Hit { area, cmd })
        }
    }
    pub fn at(&self, x: i32, y: i32) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.inside(x, y))
    }
    pub fn rect(&self, [x, y, w, h]: Area, r: i32, c: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            SetDCBrushColor(self.dc, win_color(c));
            SetDCPenColor(self.dc, win_color(c));
            if r == 0 {
                Rectangle(self.dc, x, y, x + w, y + h);
            } else {
                RoundRect(self.dc, x, y, x + w, y + h, 2 * r, 2 * r);
            }
        }
    }
    pub fn line(&self, x: i32, y: i32, w: i32) {
        self.rect([x, y, w, 1], 0, LINE)
    }
    pub fn dot(&self, x: i32, y: i32, r: i32, c: u32) {
        unsafe {
            SetDCBrushColor(self.dc, win_color(c));
            SetDCPenColor(self.dc, win_color(c));
            Ellipse(self.dc, x - r, y - r, x + r, y + r);
        }
    }
    pub fn lamp(&self, x: i32, y: i32, r: i32, s: Status, tick: u64, pulse: bool) {
        let f = if pulse && s.breathes() {
            (190.0 + 66.0 * ((tick % 2300) as f32 * std::f32::consts::TAU / 2300.0).cos()) as u32
        } else {
            256
        };
        let c = blend(CARD, s.color(), f);
        self.dot(x, y, r + 4, blend(CARD, c, 35));
        self.dot(x, y, r, c);
    }
    pub fn icon(&mut self, set: &mut Icons, i: usize, x: i32, y: i32, size: i32) {
        if i == 0 && !set.codex.is_null() {
            self.rect(
                [x - size / 2, y - size / 2, size, size],
                size * 23 / 100,
                0xf7f9fd,
            );
            let n = size * 3 / 4;
            unsafe {
                DrawIconEx(
                    self.dc,
                    x - n / 2,
                    y - n / 2,
                    set.codex,
                    n,
                    n,
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
            }
            return;
        }
        let Some(original) = &set.original[i] else {
            self.dot(x, y, size / 2, SEL);
            self.center(
                x,
                y,
                size,
                (size / 2).min(30),
                FG,
                crate::model::NAMES[i].chars().next().unwrap().to_string(),
            );
            return;
        };
        let icon = set
            .cache
            .entry((i, size))
            .or_insert_with(|| original.resized(size));
        unsafe {
            GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(self.ptr, (self.w * self.h) as usize);
            for (idx, p) in icon.data.as_chunks::<4>().0.iter().enumerate() {
                let dx = x - icon.w / 2 + idx as i32 % icon.w;
                let dy = y - icon.h / 2 + idx as i32 / icon.w;
                if p[3] == 0 || dx < 0 || dy < 0 || dx >= self.w || dy >= self.h {
                    continue;
                }
                let c = &mut pixels[(dy * self.w + dx) as usize];
                let src = u32::from_be_bytes([0, p[0], p[1], p[2]]);
                *c = blend(*c, src, u32::from(p[3]) + 1)
            }
        }
    }
    fn font(&mut self, size: i32, bold: bool) -> HFONT {
        *self.fonts.entry((size, bold)).or_insert_with(|| unsafe {
            CreateFontW(
                -size,
                0,
                0,
                0,
                if bold { 650 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                wide("Microsoft YaHei UI").as_ptr(),
            )
        })
    }
    fn label(
        &mut self,
        [x, y, w, h]: Area,
        size: i32,
        bold: bool,
        c: u32,
        v: &str,
        mode: u32,
    ) -> bool {
        if w <= 0 || v.is_empty() {
            return false;
        }
        let raw = wide(v);
        let font = self.font(size, bold);
        let mut area = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            SelectObject(self.dc, font);
            SetTextColor(self.dc, win_color(c));
            let mut measured = area;
            let n = (raw.len() - 1) as i32;
            let flags = DT_NOPREFIX | mode;
            DrawTextW(self.dc, raw.as_ptr(), n, &mut measured, flags | DT_CALCRECT);
            DrawTextW(self.dc, raw.as_ptr(), n, &mut area, flags | DT_END_ELLIPSIS);
            measured.right - measured.left <= w && measured.bottom - measured.top <= h
        }
    }
    pub fn text(&mut self, x: i32, y: i32, w: i32, size: i32, c: u32, v: impl AsRef<str>) {
        self.label(
            [x, y - size, w, size * 2],
            size,
            false,
            c,
            v.as_ref(),
            DT_SINGLELINE | DT_VCENTER,
        );
    }
    pub fn bold(&mut self, x: i32, y: i32, w: i32, size: i32, c: u32, v: impl AsRef<str>) {
        self.label(
            [x, y - size, w, size * 2],
            size,
            true,
            c,
            v.as_ref(),
            DT_SINGLELINE | DT_VCENTER,
        );
    }
    pub fn right(&mut self, x: i32, y: i32, w: i32, size: i32, c: u32, v: impl AsRef<str>) {
        self.label(
            [x - w, y - size, w, size * 2],
            size,
            false,
            c,
            v.as_ref(),
            DT_SINGLELINE | DT_RIGHT | DT_VCENTER,
        );
    }
    pub fn center(&mut self, x: i32, y: i32, w: i32, size: i32, c: u32, v: impl AsRef<str>) {
        self.label(
            [x - w / 2, y - size, w, size * 2],
            size,
            true,
            c,
            v.as_ref(),
            DT_SINGLELINE | DT_CENTER | DT_VCENTER,
        );
    }
    pub fn wrap(&mut self, area: Area, size: i32, c: u32, v: impl AsRef<str>) -> bool {
        self.label(
            area,
            size,
            false,
            c,
            v.as_ref(),
            DT_WORDBREAK | DT_EDITCONTROL,
        )
    }
    pub fn button(&mut self, area: Area, label: impl AsRef<str>, cmd: Cmd, bg: u32, fg: u32) {
        let [x, y, w, h] = area;
        self.rect(area, 8, bg);
        self.center(
            x + w / 2,
            y + h / 2,
            w - 10,
            if h >= 50 {
                17
            } else if h >= 37 {
                15
            } else {
                14
            },
            if cmd == Cmd::None { MUTED } else { fg },
            label,
        );
        self.hit(area, cmd)
    }
    pub fn choice(&mut self, area: Area, label: impl AsRef<str>, cmd: Cmd, on: bool) {
        self.button(
            area,
            label,
            cmd,
            if on { SEL } else { SOFT },
            if on { BLUE } else { FG },
        )
    }
    pub fn toggle(&mut self, x: i32, y: i32, on: bool, area: Area, cmd: Cmd) {
        self.rect(
            [x - 21, y - 12, 42, 24],
            12,
            if on { PRIMARY } else { 0x384457 },
        );
        self.dot(x + if on { 9 } else { -9 }, y, 9, FG);
        self.hit(area, cmd);
    }
    pub fn header(&mut self, title: &str, next: Cmd) {
        self.line(0, 54, 800);
        self.bold(20, 27, 100, 17, BLUE, "‹   返回");
        self.hit([0, 0, 126, 54], Cmd::Back);
        self.center(400, 27, 450, 20, FG, title);
        if next != Cmd::None {
            self.right(777, 27, 122, 17, BLUE, "下一页>");
            self.hit([655, 0, 145, 54], next)
        }
    }
}
