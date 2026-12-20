//! Optional, scoped UI Automation. The only observed controls are WorkBuddy
//! buttons. Their names are matched against the stop set locally, never logged.
use crate::win::wide;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::*,
        System::{Com::*, LibraryLoader::*},
    },
};
type P = *mut c_void;
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
pub(crate) fn focus(h: isize) -> bool {
    unsafe fn call(h: isize) -> Option<bool> {
        if CoInitializeEx(null(), 2) < 0 {
            return None;
        }
        let _apt = Apartment;
        let dll = Module(LoadLibraryExW(
            wide("UIAutomationCore.dll").as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        ));
        if dll.0.is_null() {
            return None;
        }
        let get: unsafe extern "system" fn(HWND, *mut P) -> i32 =
            std::mem::transmute(GetProcAddress(dll.0, c"UiaNodeFromHandle".as_ptr().cast())?);
        let set: unsafe extern "system" fn(P) -> i32 =
            std::mem::transmute(GetProcAddress(dll.0, c"UiaSetFocus".as_ptr().cast())?);
        let release: unsafe extern "system" fn(P) -> i32 =
            std::mem::transmute(GetProcAddress(dll.0, c"UiaNodeRelease".as_ptr().cast())?);
        let mut node = null_mut();
        if get(h as HWND, &mut node) < 0 || node.is_null() {
            return None;
        }
        let result = set(node) >= 0;
        release(node);
        Some(result)
    }
    unsafe { call(h) }.unwrap_or(false)
}

#[repr(C)]
#[derive(Default)]
struct Variant {
    ty: u16,
    padding: [u16; 3],
    value: usize,
    extra: usize,
}
#[link(name = "oleaut32")]
extern "system" {
    fn VariantClear(v: *mut Variant) -> i32;
    fn SysStringLen(p: *const u16) -> u32;
}
impl Drop for Variant {
    fn drop(&mut self) {
        unsafe {
            VariantClear(self);
        }
    }
}
struct Obj(P);
macro_rules! method {
    ($obj:expr,$slot:expr,$ty:ty) => {
        std::mem::transmute::<P, $ty>(*(*($obj.0 as *const *const P)).add($slot))
    };
}
impl Drop for Obj {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                method!(self, 2, unsafe extern "system" fn(P) -> u32)(self.0);
            }
        }
    }
}
impl Obj {
    fn take(hr: i32, p: P) -> Option<Self> {
        let obj = Self(p);
        if hr < 0 || p.is_null() {
            None
        } else {
            Some(obj)
        }
    }
    unsafe fn property(&self, id: i32) -> Option<Variant> {
        let mut v = Variant::default();
        let hr = method!(
            self,
            10,
            unsafe extern "system" fn(P, i32, *mut Variant) -> i32
        )(self.0, id, &mut v);
        (hr >= 0).then_some(v)
    }
    unsafe fn stop_button(&self) -> bool {
        let Some(v) = self.property(30005) else {
            return false;
        };
        if v.ty != 8 || v.value == 0 {
            return false;
        }
        let p = v.value as *const u16;
        let n = SysStringLen(p) as usize;
        if n > 32 {
            return false;
        }
        let label = String::from_utf16_lossy(std::slice::from_raw_parts(p, n)).to_ascii_lowercase();
        matches!(
            label.as_str(),
            "停止回答"
                | "停止输出"
                | "停止生成"
                | "停止任务"
                | "停止思考"
                | "停止执行"
                | "停止响应"
                | "停止运行"
                | "stop generating"
                | "stop response"
        ) && self
            .property(30010)
            .is_some_and(|e| e.ty == 11 && e.value & 65535 != 0)
            && self
                .property(30022)
                .is_some_and(|e| e.ty == 11 && e.value & 65535 == 0)
    }
}
/// SDK slots: IUIAutomation::ElementFromHandle and CreatePropertyCondition,
/// IUIAutomationElement::FindAll, IUIAutomationElementArray::Length/GetElement.
pub(crate) fn workbuddy(h: isize) -> Option<bool> {
    if crate::desktop::session_locked() || !crate::desktop::probe().ok()?[4].handles.contains(&h) {
        return None;
    }
    unsafe {
        if CoInitializeEx(null(), 0) < 0 {
            return None;
        }
        let _apt = Apartment;
        let mut p = null_mut();
        let hr = CoCreateInstance(
            &GUID::from_u128(0xff48dba4_60ef_4201_aa87_54103eef594e),
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &GUID::from_u128(0x30cbe57d_d9d0_452a_ab13_7ac5ac4825ee),
            &mut p,
        );
        let client = Obj::take(hr, p)?;
        p = null_mut();
        let root = Obj::take(
            method!(client, 6, unsafe extern "system" fn(P, HWND, *mut P) -> i32)(
                client.0, h as HWND, &mut p,
            ),
            p,
        )?;
        p = null_mut();
        let value = Variant {
            ty: 3,
            value: 50000,
            ..Default::default()
        };
        let cond = Obj::take(
            method!(
                client,
                23,
                unsafe extern "system" fn(P, i32, Variant, *mut P) -> i32
            )(client.0, 30003, value, &mut p),
            p,
        )?;
        p = null_mut();
        let buttons = Obj::take(
            method!(root, 6, unsafe extern "system" fn(P, i32, P, *mut P) -> i32)(
                root.0, 4, cond.0, &mut p,
            ),
            p,
        )?;
        let mut n = 0;
        if method!(buttons, 3, unsafe extern "system" fn(P, *mut i32) -> i32)(buttons.0, &mut n) < 0
        {
            return None;
        }
        for i in 0..n.min(512) {
            p = null_mut();
            let b = Obj::take(
                method!(buttons, 4, unsafe extern "system" fn(P, i32, *mut P) -> i32)(
                    buttons.0, i, &mut p,
                ),
                p,
            )?;
            if b.stop_button() {
                return Some(true);
            }
        }
        Some(false)
    }
}
