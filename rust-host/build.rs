//! A single COFF resource section keeps cross builds independent of rc.exe,
//! PowerShell, a large Windows SDK and a machine-specific icon path.
use std::{collections::BTreeMap, env, fs, path::PathBuf};
type Bytes = Vec<u8>;
fn w(b: &mut Bytes, n: u16) {
    b.extend(n.to_le_bytes())
}
fn d(b: &mut Bytes, n: u32) {
    b.extend(n.to_le_bytes())
}
fn align(b: &mut Bytes) {
    b.resize(b.len().next_multiple_of(4), 0)
}
fn wide(s: &str) -> Bytes {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
fn node(name: &str, text: bool, data: Bytes, children: Vec<Bytes>) -> Bytes {
    let mut b = vec![0, 0];
    w(&mut b, (data.len() / if text { 2 } else { 1 }) as u16);
    w(&mut b, text as u16);
    b.extend(wide(name));
    align(&mut b);
    b.extend(data);
    for c in children {
        align(&mut b);
        b.extend(c);
    }
    let len = u16::try_from(b.len()).unwrap();
    b[..2].copy_from_slice(&len.to_le_bytes());
    b
}
fn version() -> Bytes {
    let ver = env!("CARGO_PKG_VERSION");
    let nums: Vec<u32> = ver.split('.').map(|n| n.parse().unwrap()).collect();
    let hi = nums[0] << 16 | nums[1];
    let lo = nums[2] << 16;
    let fixed = [
        0xfeef04bdu32,
        0x10000,
        hi,
        lo,
        hi,
        lo,
        63,
        0,
        0x40004,
        1,
        0,
        0,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let fields = [
        ("FileDescription", "AI Monitor"),
        ("FileVersion", concat!(env!("CARGO_PKG_VERSION"), ".0")),
        ("ProductName", "AI Monitor"),
        ("ProductVersion", ver),
        ("OriginalFilename", "AI Monitor.exe"),
        ("InternalName", "AI Monitor"),
    ]
    .into_iter()
    .map(|(name, val)| node(name, true, wide(val), vec![]))
    .collect();
    let string = node(
        "StringFileInfo",
        true,
        vec![],
        vec![node("040904b0", true, vec![], fields)],
    );
    let translation = node("Translation", false, vec![9, 4, 176, 4], vec![]);
    let var = node("VarFileInfo", true, vec![], vec![translation]);
    node("VS_VERSION_INFO", false, fixed, vec![string, var])
}
fn append_dir(buf: &mut Bytes, count: usize) -> usize {
    let pos = buf.len();
    buf.resize(pos + 16 + count * 8, 0);
    buf[pos + 14..pos + 16].copy_from_slice(&(count as u16).to_le_bytes());
    pos
}
fn entry(buf: &mut [u8], pos: usize, i: usize, id: u32, to: usize, dir: bool) {
    let slot = pos + 16 + 8 * i;
    buf[slot..slot + 4].copy_from_slice(&id.to_le_bytes());
    buf[slot + 4..slot + 8].copy_from_slice(&((to as u32) | ((dir as u32) << 31)).to_le_bytes());
}
fn object(table: BTreeMap<u32, Vec<(u32, Bytes)>>) -> Bytes {
    let mut r = Bytes::new();
    let mut reloc = Bytes::new();
    let top = append_dir(&mut r, table.len());
    for (i, (ty, items)) in table.into_iter().enumerate() {
        let parent = append_dir(&mut r, items.len());
        entry(&mut r, top, i, ty, parent, true);
        for (j, (id, item)) in items.into_iter().enumerate() {
            let sub = append_dir(&mut r, 1);
            entry(&mut r, parent, j, id, sub, true);
            let leaf = r.len();
            entry(&mut r, sub, 0, 0x409, leaf, false);
            // IMAGE_REL_AMD64_ADDR32NB against the .rsrc section symbol.
            d(&mut reloc, leaf as u32);
            d(&mut reloc, 0);
            w(&mut reloc, 3);
            d(&mut r, leaf as u32 + 16);
            d(&mut r, item.len() as u32);
            d(&mut r, 0);
            d(&mut r, 0);
            r.extend(item);
            align(&mut r);
        }
    }
    let mut b = Bytes::new();
    w(&mut b, 0x8664);
    w(&mut b, 1);
    d(&mut b, 0);
    d(&mut b, (60 + r.len() + reloc.len()) as u32);
    d(&mut b, 1);
    d(&mut b, 0);
    let name = b".rsrc\0\0\0";
    b.extend(name);
    d(&mut b, 0);
    d(&mut b, 0);
    d(&mut b, r.len() as u32);
    d(&mut b, 60);
    d(&mut b, 60 + r.len() as u32);
    d(&mut b, 0);
    w(&mut b, (reloc.len() / 10) as u16);
    w(&mut b, 0);
    d(&mut b, 0x40300040);
    b.extend(r);
    b.extend(reloc);
    b.extend(name);
    d(&mut b, 0);
    w(&mut b, 1);
    w(&mut b, 0);
    b.extend([3, 0]);
    d(&mut b, 4);
    b
}
fn main() {
    assert_eq!(
        env::var("TARGET").unwrap(),
        "x86_64-pc-windows-gnu",
        "Use the Windows x64 GNU target"
    );
    println!("cargo:rerun-if-changed=../outputs/星盾/AI-Monitor.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let icon = fs::read("../outputs/星盾/AI-Monitor.ico").unwrap();
    assert_eq!(&icon[..4], &[0, 0, 1, 0]);
    let n = u16::from_le_bytes(icon[4..6].try_into().unwrap());
    let mut group = icon[..6].to_vec();
    let mut icons = vec![];
    for i in 0..n {
        let p = 6 + i as usize * 16;
        let num = |a| u32::from_le_bytes(icon[a..a + 4].try_into().unwrap()) as usize;
        let off = num(p + 12);
        icons.push((u32::from(i) + 1, icon[off..off + num(p + 8)].to_vec()));
        group.extend(&icon[p..p + 12]);
        w(&mut group, i + 1)
    }
    let manifest=br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<assemblyIdentity type="win32" name="AIMonitor.Windows" version="1.0.0.0" processorArchitecture="amd64"/>
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true</dpiAware><longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware></windowsSettings></application>
</assembly>"#;
    let bin = object(BTreeMap::from([
        (3, icons),
        (14, vec![(1, group)]),
        (16, vec![(1, version())]),
        (24, vec![(1, manifest.to_vec())]),
    ]));
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("aim.o");
    fs::write(&path, bin).unwrap();
    println!("cargo:rustc-link-arg={}", path.display());
}
