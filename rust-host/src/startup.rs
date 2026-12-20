//! IShellLinkW for a single current-user startup shortcut. No shell commands.
use crate::win::{text, wide};
use std::{
    ffi::c_void,
    fs, io,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::{
    core::GUID,
    Win32::{System::Com::*, UI::Shell::SHGetFolderPathW},
};
const NAME: &str = "AI Monitor.lnk";
const MARK: &str = "AI Monitor | Windows companion | 4.7";
type P = *mut c_void;
fn check(hr: i32) -> io::Result<()> {
    if hr < 0 {
        Err(io::Error::from_raw_os_error(hr))
    } else {
        Ok(())
    }
}
pub fn folder() -> io::Result<PathBuf> {
    let mut buf = [0u16; 260];
    check(unsafe { SHGetFolderPathW(null_mut(), 7, null_mut(), 0, buf.as_mut_ptr()) })?;
    if buf[0] == 0 {
        return Err(io::Error::other("startup folder"));
    }
    Ok(text(&buf).into())
}
struct Link {
    obj: P,
    store: P,
}
// The slots below are the Windows SDK IUnknown / IShellLinkW / IPersistFile ABI.
// Only objects produced by the shell are used with this vtable.
macro_rules! method {
    ($object:expr,$slot:expr,$ty:ty) => {
        std::mem::transmute::<P, $ty>(*(*($object as *const *const P)).add($slot))
    };
}
impl Link {
    fn new() -> io::Result<Self> {
        unsafe {
            check(CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32))?;
            let mut l = Link {
                obj: null_mut(),
                store: null_mut(),
            };
            check(CoCreateInstance(
                &GUID::from_u128(0x00021401_0000_0000_c000_000000000046),
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &GUID::from_u128(0x000214f9_0000_0000_c000_000000000046),
                &mut l.obj,
            ))?;
            check(method!(
                l.obj,
                0,
                unsafe extern "system" fn(P, *const GUID, *mut P) -> i32
            )(
                l.obj,
                &GUID::from_u128(0x0000010b_0000_0000_c000_000000000046),
                &mut l.store,
            ))?;
            Ok(l)
        }
    }
    fn verify(&self, path: &Path, exe: &Path) -> io::Result<bool> {
        unsafe {
            check(method!(
                self.store,
                5,
                unsafe extern "system" fn(P, *const u16, u32) -> i32
            )(self.store, wide(path).as_ptr(), 0))?;
            let mut b = vec![0u16; 32768];
            check(method!(
                self.obj,
                3,
                unsafe extern "system" fn(P, *mut u16, i32, P, u32) -> i32
            )(
                self.obj, b.as_mut_ptr(), b.len() as i32, null_mut(), 4
            ))?;
            if text(&b).to_lowercase() != exe.to_string_lossy().to_lowercase() {
                return Ok(false);
            }
            for (slot, want) in [(6, MARK), (10, "--startup")] {
                check(method!(
                    self.obj,
                    slot,
                    unsafe extern "system" fn(P, *mut u16, i32) -> i32
                )(self.obj, b.as_mut_ptr(), b.len() as i32))?;
                if text(&b) != want {
                    return Ok(false);
                }
            }
            Ok(true)
        }
    }
    fn save(&self, path: &Path, exe: &Path) -> io::Result<()> {
        unsafe {
            for (slot, value) in [
                (20, wide(exe)),
                (9, wide(exe.parent().ok_or(io::ErrorKind::InvalidInput)?)),
                (7, wide(MARK)),
                (11, wide("--startup")),
            ] {
                check(method!(
                    self.obj,
                    slot,
                    unsafe extern "system" fn(P, *const u16) -> i32
                )(self.obj, value.as_ptr()))?;
            }
            check(method!(
                self.obj,
                17,
                unsafe extern "system" fn(P, *const u16, i32) -> i32
            )(self.obj, wide(exe).as_ptr(), 0))?;
            check(method!(
                self.store,
                6,
                unsafe extern "system" fn(P, *const u16, i32) -> i32
            )(self.store, wide(path).as_ptr(), 1))
        }
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        unsafe {
            for p in [self.store, self.obj] {
                if !p.is_null() {
                    method!(p, 2, unsafe extern "system" fn(P) -> u32)(p);
                }
            }
            CoUninitialize()
        }
    }
}
pub fn enabled(exe: &Path, root: &Path) -> io::Result<bool> {
    let path = root.join(NAME);
    if path.is_symlink() {
        return Err(io::Error::other("unexpected link"));
    }
    if !path.try_exists()? {
        return Ok(false);
    }
    if !Link::new()?.verify(&path, exe)? {
        return Err(io::Error::other("shortcut belongs to a different program"));
    }
    Ok(true)
}
pub fn set(exe: &Path, root: &Path, on: bool) -> io::Result<()> {
    if enabled(exe, root)? == on {
        return Ok(());
    }
    let path = root.join(NAME);
    if !on {
        fs::remove_file(&path)?
    } else {
        if !exe.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let dir = root.join(format!(".aim-{}-{}", std::process::id(), crate::now_ms()));
        fs::create_dir(&dir)?;
        let tmp = dir.join(NAME);
        let result = (|| {
            Link::new()?.save(&tmp, exe)?;
            if !Link::new()?.verify(&tmp, exe)? {
                return Err(io::Error::other("shortcut validation failed"));
            }
            if unsafe {
                windows_sys::Win32::Storage::FileSystem::MoveFileW(
                    wide(&tmp).as_ptr(),
                    wide(&path).as_ptr(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })();
        if tmp.exists() {
            fs::remove_file(&tmp)?
        }
        fs::remove_dir(dir)?;
        result?;
    }
    if enabled(exe, root)? != on {
        return Err(io::Error::other("shortcut verification failed"));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Store, test_support::Sandbox};
    #[test]
    fn startup_requires_explicit_opt_in() {
        let tmp = Sandbox::new();
        let root = tmp.0.as_path();
        let exe = std::env::current_exe().unwrap();
        let store = Store {
            root: root.to_owned(),
        };
        let (mut cfg, invalid) = store.read();
        assert!(!invalid && !cfg.background && !store.file().exists());
        assert!(!enabled(&exe, root).unwrap());
        set(&exe, root, true).unwrap();
        assert!(enabled(&exe, root).unwrap());
        cfg.background = true;
        store.save(&cfg, true).unwrap();
        cfg.background = false;
        let original = fs::read(store.file()).unwrap();
        store.save(&cfg, false).unwrap();
        assert_eq!(
            fs::read(store.file().with_file_name("previous.json")).unwrap(),
            original
        );
        assert!(set(&root.join("another.exe"), root, false).is_err());
        assert!(enabled(&exe, root).unwrap());
        set(&exe, root, false).unwrap();
        assert!(!enabled(&exe, root).unwrap() && !store.read().0.background);
        fs::write(root.join(NAME), b"conflict").unwrap();
        assert!(set(&exe, root, true).is_err());
        assert_eq!(fs::read(root.join(NAME)).unwrap(), b"conflict");
    }
}
