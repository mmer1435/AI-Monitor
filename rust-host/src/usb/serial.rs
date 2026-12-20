//! Windows COM transport. The bridge ID filters candidates only. The board
//! model and identity are checked after a read-only wait for DEVICE_READY.
use crate::{
    config::valid_port,
    win::{text, wide, Owned},
};
use std::{
    io::{self, Read, Write},
    ptr::{null, null_mut},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Devices::{Communication::*, DeviceAndDriverInstallation::*},
        Foundation::*,
        Storage::FileSystem::*,
        System::Registry::*,
    },
};
#[derive(Clone, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    identity: String,
    pub supported: bool,
}
impl Port {
    pub fn from_instance(name: String, id: &str) -> Self {
        let identity = id.to_ascii_uppercase();
        let supported = [
            "VID_1A86&PID_55D3",
            "VID_1A86&PID_55D4",
            "VID_303A&PID_1001",
            "VID_303A&PID_4001",
        ]
        .iter()
        .any(|s| identity.contains(s));
        Self {
            name,
            identity,
            supported,
        }
    }
}
struct Devs(HDEVINFO);
impl Drop for Devs {
    fn drop(&mut self) {
        unsafe {
            SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}
pub fn ports() -> io::Result<Vec<Port>> {
    let mut out = vec![];
    unsafe {
        let devs = SetupDiGetClassDevsW(
            &GUID::from_u128(0x4d36e978_e325_11ce_bfc1_08002be10318),
            null(),
            null_mut(),
            DIGCF_PRESENT,
        );
        if devs == -1 {
            return Err(io::Error::last_os_error());
        }
        let devs = Devs(devs);
        for i in 0..1024 {
            let mut info = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(devs.0, i, &mut info) == 0 {
                if GetLastError() == ERROR_NO_MORE_ITEMS {
                    break;
                }
                return Err(io::Error::last_os_error());
            }
            let key = SetupDiOpenDevRegKey(
                devs.0,
                &info,
                DICS_FLAG_GLOBAL,
                0,
                DIREG_DEV,
                KEY_QUERY_VALUE,
            );
            if key == INVALID_HANDLE_VALUE || key.is_null() {
                continue;
            }
            let mut buf = [0u16; 64];
            let mut size = std::mem::size_of_val(&buf) as u32;
            let result = RegGetValueW(
                key,
                null(),
                wide("PortName").as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            );
            RegCloseKey(key);
            if result != 0 {
                continue;
            }
            let name = text(&buf).to_ascii_uppercase();
            if !valid_port(&name) {
                continue;
            }
            let mut id = [0u16; 1024];
            if SetupDiGetDeviceInstanceIdW(
                devs.0,
                &info,
                id.as_mut_ptr(),
                id.len() as u32,
                null_mut(),
            ) == 0
            {
                continue;
            }
            out.push(Port::from_instance(name, &text(&id)));
        }
    }
    out.sort_by_key(|p| p.name[3..].parse::<u16>().unwrap_or_default());
    Ok(out)
}
pub fn select<'a>(ports: &'a [Port], explicit: &str, bound: Option<&Port>) -> Option<&'a Port> {
    let mut candidates = ports.iter().filter(|p| {
        valid_port(&p.name)
            && match bound {
                Some(old) => p.identity == old.identity && (p.supported || p.name == explicit),
                None if !explicit.is_empty() => p.name == explicit,
                None => p.supported,
            }
    });
    let first = candidates.next()?;
    if candidates.next().is_some() {
        None
    } else {
        Some(first)
    }
}
pub struct Serial(Owned);
impl Serial {
    pub fn open(name: &str) -> io::Result<Self> {
        if !valid_port(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        unsafe {
            let h = Owned::new(CreateFileW(
                wide(format!(r"\\.\{name}")).as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            ))?;
            let mut d = DCB {
                DCBlength: std::mem::size_of::<DCB>() as u32,
                ..Default::default()
            };
            if GetCommState(h.0, &mut d) == 0 {
                return Err(io::Error::last_os_error());
            }
            // fBinary only. DTR/RTS disabled, no software or hardware flow control.
            d.BaudRate = 921600;
            d.ByteSize = 8;
            d.Parity = NOPARITY;
            d.StopBits = ONESTOPBIT;
            d._bitfield = 1;
            let timeouts = COMMTIMEOUTS {
                ReadIntervalTimeout: u32::MAX,
                ReadTotalTimeoutMultiplier: u32::MAX,
                ReadTotalTimeoutConstant: 15,
                WriteTotalTimeoutConstant: 350,
                WriteTotalTimeoutMultiplier: 0,
            };
            if SetCommState(h.0, &d) == 0 || SetCommTimeouts(h.0, &timeouts) == 0 {
                return Err(io::Error::last_os_error());
            }
            SetupComm(h.0, 16384, 16384);
            if PurgeComm(h.0, PURGE_RXCLEAR | PURGE_TXCLEAR) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut verify = d;
            if GetCommState(h.0, &mut verify) == 0
                || verify.BaudRate != 921600
                || verify.ByteSize != 8
                || verify.Parity != NOPARITY
                || verify.StopBits != ONESTOPBIT
            {
                return Err(io::Error::other("invalid UART settings"));
            }
            Ok(Self(h))
        }
    }
}
impl Read for Serial {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut bytes = 0;
        if unsafe {
            ReadFile(
                self.0 .0,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut bytes,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(bytes as usize)
    }
}
impl Write for Serial {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut n = 0;
        if unsafe {
            WriteFile(
                self.0 .0,
                buf.as_ptr(),
                buf.len() as u32,
                &mut n,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if n as usize != buf.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(n as usize)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn port_selection_is_unambiguous() {
        let a = Port::from_instance("COM3".into(), "USB\\VID_1A86&PID_55D3\\A");
        let b = Port::from_instance("COM4".into(), "USB\\VID_1A86&PID_55D3\\B");
        let c = Port::from_instance("COM1".into(), "ACPI");
        assert!(select(&[a.clone(), b.clone()], "", None).is_none());
        assert_eq!(
            select(&[c.clone(), b.clone()], "", None).unwrap().name,
            "COM4"
        );
        assert!(select(&[c, b], "COM3", Some(&a)).is_none());
        assert!(Serial::open("..\\not-port").is_err())
    }
}
