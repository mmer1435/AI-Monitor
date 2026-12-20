//! Both shipped checks are disconnected, offscreen and have no persistence.
use super::*;
use std::path::Path;
fn require(value: bool, why: &'static str) -> io::Result<()> {
    if value {
        Ok(())
    } else {
        Err(io::Error::other(why))
    }
}
pub(super) fn isolated(root: &Path) -> Host {
    let cfg = Settings {
        auto_connect: false,
        ..Default::default()
    };
    let mut host = Host::new(
        Store { root: root.into() },
        root.join("AI Monitor.exe"),
        None,
        root.into(),
        cfg,
    );
    host.tray = true;
    host
}
fn click(a: &mut Host, p: &mut shell::Frames, x: i32, y: i32, held: u64) -> io::Result<()> {
    let hit = p
        .out
        .at(x, y)
        .cloned()
        .ok_or_else(|| io::Error::other("no control at this point"))?;
    a.press(Some(hit), x, y);
    a.tick += held;
    a.now += held as i64;
    a.release(p.out.at(x, y), x, y);
    p.paint(a)
}
pub fn self_check(root: &Path, full: bool) -> io::Result<()> {
    let mut a = isolated(root);
    let mut p = shell::Frames::new()?;
    p.paint(&mut a)?;
    require(
        !p.loaded() && a.live.is_none() && a.link.is_none(),
        "compact startup",
    )?;
    require(
        p.out.at(433, 493).is_some_and(|h| h.cmd == Cmd::Full),
        "compact navigation",
    )?;
    click(&mut a, &mut p, 79, 497, 50)?;
    require(a.overlay == Overlay::Quick, "quick settings")?;
    click(&mut a, &mut p, 59, 125, 30)?;
    require(
        a.quick.as_ref().is_some_and(|c| !c.watch[1]) && a.d.cfg.watch[1],
        "isolated settings",
    )?;
    click(&mut a, &mut p, 101, 494, 30)?;
    require(a.quick.is_none() && a.d.cfg.watch[1], "cancel")?;
    require(demo::loopback() == [true; 5], "protocol loopback")?;
    if !full {
        return Ok(());
    }
    click(&mut a, &mut p, 434, 494, 80)?;
    require(
        p.loaded() && p.assets() && a.d.demo && a.d.visible().count() == 5,
        "preview assets or mode",
    )?;
    require(p.out.displayed.iter().all(Option::is_some), "five cards")?;
    click(&mut a, &mut p, 332, 146, 50)?;
    require(
        matches!(a.ui.as_ref().unwrap().page, Page::Detail(_)),
        "open session",
    )?;
    click(&mut a, &mut p, 56, 82, 50)?;
    require(a.ui.as_ref().unwrap().page == Page::Home, "back")?;
    for n in 0..demo::SCENES.len() {
        a.action(Cmd::Scene(n), 0);
        p.paint(&mut a)?;
        let mut v = View::default();
        let packet = v.snapshot(&a.d, a.now, a.tick);
        require(wire::snapshot_valid(&packet), "simulation frame")?;
    }
    a.action(Cmd::Scene(5), 0);
    p.paint(&mut a)?;
    click(&mut a, &mut p, 167, 490, 1499)?;
    require(!a.d.items().is_empty(), "short hold must fail")?;
    click(&mut a, &mut p, 167, 490, 1500)?;
    require(a.d.items().is_empty(), "long simulated hold")?;
    a.action(Cmd::Audit, 0);
    p.paint(&mut a)?;
    require(
        a.ui.as_ref().is_some_and(|u| u.audit.is_some()),
        "diagnostics",
    )?;
    // Exercise the F9 controls without opening a port or touching the login
    // directory. The normal Device command also enumerates real COM devices.
    a.overlay = Overlay::Device;
    p.paint(&mut a)?;
    let x = (p.out.w - 808) / 2 + 668;
    let y = (p.out.h - 540) / 2 + 495;
    require(
        p.out.at(x, y).is_some_and(|h| h.cmd == Cmd::Lite),
        "F9 return",
    )?;
    click(&mut a, &mut p, x, y, 40)?;
    require(
        !p.loaded() && a.ui.is_none() && !a.d.demo && a.live.is_none() && a.link.is_none(),
        "compact release",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_owned()
    }
    #[test]
    fn isolated_release_checks() {
        self_check(&project(), false).unwrap();
        self_check(&project(), true).unwrap()
    }
}

#[cfg(test)]
mod behavior {
    use super::*;
    use crate::{model::Status::*, test_support::Sandbox};
    use std::{fs, io::BufWriter};
    fn setup() -> (Host, shell::Frames) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut a = isolated(root.parent().unwrap());
        a.action(Cmd::Full, 0);
        (a, shell::Frames::new().unwrap())
    }
    fn render(a: &mut Host, p: &mut shell::Frames) {
        a.tick += 300;
        a.now += 300;
        p.paint(a).unwrap();
        a.tick += 155;
        a.now += 155;
        p.paint(a).unwrap()
    }
    fn save(p: &mut shell::Frames, key: &str) {
        // Optional visual inspection of generated bitmaps. Never capture the desktop.
        if let Some(folder) = std::env::var_os("AIM_TEST_RENDER") {
            let path = PathBuf::from(folder);
            assert_eq!(path.parent().unwrap(), std::env::temp_dir());
            assert!(path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("aim-render-"));
            let file = fs::File::create_new(path.join(format!("{key}.png"))).unwrap();
            let mut encoder =
                png::Encoder::new(BufWriter::new(file), p.out.w as u32, p.out.h as u32);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let pixels = p
                .out
                .pixels()
                .iter()
                .flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8])
                .collect::<Vec<_>>();
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
    }
    #[test]
    fn device_overlay_counters_and_both_return_paths() {
        for side in [false, true] {
            let (mut a, mut p) = setup();
            a.ui.as_mut().unwrap().panel = side;
            a.overlay = Overlay::Device;
            a.status.state = State::Ready;
            a.status.firmware = "5.1.9".into();
            a.status.rtt = Some(17);
            a.status.port = "COM3".into();
            a.status.syncs = 1017;
            a.status.pongs = 897;
            a.status.tx = 1928;
            a.status.rx = 1932;
            a.status.retries = 1;
            a.status.rejected = 2;
            a.status.drops = 3;
            a.status.reject = "格式、连接、目标或序号不符";
            a.status.reason = "版本过期";
            render(&mut a, &mut p);
            assert!(a.ui.as_ref().unwrap().audit.is_none());
            let left = (p.out.w - 808) / 2;
            let y = (p.out.h - 540) / 2 + 495;
            for hit in &p.out.hits {
                let [x, y, w, h] = hit.area;
                assert!(x >= left && x + w <= left + 808 && y >= 0 && y + h <= p.out.h)
            }
            assert!(p
                .out
                .at(left + 418, y)
                .is_some_and(|h| h.cmd == Cmd::Cancel));
            assert!(p.out.at(left + 668, y).is_some_and(|h| h.cmd == Cmd::Lite));
            if !side {
                save(&mut p, "device-f9");
            }
            let prior = p.out.pixels().to_vec();
            a.status.syncs += 1;
            p.paint(&mut a).unwrap();
            let w = p.out.w as usize;
            let pixels = p.out.pixels();
            assert!((132..170).any(
                |y| (y * w + left as usize + 550..y * w + left as usize + 660)
                    .any(|i| prior[i] != pixels[i])
            ));
            click(&mut a, &mut p, left + 418, y, 10).unwrap();
            assert!(a.overlay == Overlay::None && a.ui.is_some() && p.loaded());
            a.overlay = Overlay::Device;
            p.paint(&mut a).unwrap();
            click(&mut a, &mut p, left + 668, y, 40).unwrap();
            assert!(a.overlay == Overlay::None && a.ui.is_none() && !p.loaded());
        }
    }
    #[test]
    fn all_pages_and_tools() {
        let (mut a, mut p) = setup();
        use Page::*;
        for page in [
            Home,
            Queue,
            Settings,
            Display,
            Time,
            Apps,
            Alerts,
            Sleep,
            Usb,
            Privacy,
            About,
            Sort,
            Individual(0),
            Individual(2),
            Reset,
            Hardware,
            Test,
            Solid(0),
            Touch,
            Fonts,
            Fps,
        ] {
            a.go(page.clone(), false);
            render(&mut a, &mut p);
            assert!(
                p.out.hits.iter().all(|v| {
                    let [x, y, w, h] = v.area;
                    x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= p.out.w && y + h <= p.out.h
                }),
                "{page:?}"
            );
            if !matches!(page, Home | Solid(_)) {
                assert_eq!(p.out.at(52, 82).unwrap().cmd, Cmd::Back)
            }
        }
        for n in 1..=5 {
            a.d.groups = demo::groups(a.now);
            for group in a.d.groups.iter_mut().skip(n) {
                group.clear()
            }
            a.go(Home, false);
            render(&mut a, &mut p);
            assert_eq!(p.out.displayed.iter().flatten().count(), n);
            for i in 0..n {
                let y = 59 + 52 + (370 * i + 130) / n;
                assert!(matches!(p.out.at(289, y as i32).unwrap().cmd, Cmd::Open(_)));
            }
        }
    }
    #[test]
    fn preview_design() {
        let (mut a, mut p) = setup();
        render(&mut a, &mut p);
        save(&mut p, "home");
        for (n, key) in [(0, "solo"), (5, "danger"), (8, "detail")] {
            a.action(Cmd::Scene(n), 0);
            render(&mut a, &mut p);
            save(&mut p, key)
        }
        a.action(Cmd::Page(Page::Settings), 0);
        render(&mut a, &mut p);
        save(&mut p, "settings");
        a.action(Cmd::Audit, 0);
        render(&mut a, &mut p);
        save(&mut p, "audit");
        a.action(Cmd::Lite, 0);
        render(&mut a, &mut p);
        save(&mut p, "lite");
        a.action(Cmd::Quick, 0);
        render(&mut a, &mut p);
        save(&mut p, "quick");
    }
    #[test]
    fn refresh_does_not_cancel_same_card_but_new_target_does() {
        let (mut a, mut p) = setup();
        render(&mut a, &mut p);
        a.press(p.out.at(311, 147).cloned(), 311, 147);
        a.d.groups[0][0].tool();
        render(&mut a, &mut p);
        a.release(p.out.at(311, 147), 311, 147);
        assert!(matches!(a.ui.as_ref().unwrap().page, Page::Detail(_)));
        a.go(Page::Home, false);
        render(&mut a, &mut p);
        a.press(p.out.at(311, 147).cloned(), 311, 147);
        a.d.groups[0][0] = demo::sample(0, Run, 1, a.now);
        render(&mut a, &mut p);
        a.release(p.out.at(311, 147), 311, 147);
        assert_eq!(a.ui.as_ref().unwrap().page, Page::Home)
    }
    #[test]
    fn detail_pin_and_exit_delay() {
        let (mut a, mut p) = setup();
        a.action(Cmd::Scene(8), 0);
        render(&mut a, &mut p);
        let before = a.ui.as_ref().unwrap().page.clone();
        a.update(6200, a.now + 6200);
        assert_eq!(before, a.ui.as_ref().unwrap().page);
        click(&mut a, &mut p, 762, 86, 10).unwrap();
        assert_ne!(before, a.ui.as_ref().unwrap().page);
        a.action(Cmd::Active(0), 0);
        a.update(6500, a.now);
        assert_eq!(a.ui.as_ref().unwrap().page, Page::Exited(0, 9500));
        a.update(9499, a.now);
        assert!(matches!(a.ui.as_ref().unwrap().page, Page::Exited(..)));
        a.update(9500, a.now);
        assert_eq!(a.ui.as_ref().unwrap().page, Page::Home)
    }
    #[test]
    fn dangerous_hold_cancel_move_lock_and_replacement() {
        for case in 0..3 {
            let (mut a, mut p) = setup();
            a.action(Cmd::Scene(5), 0);
            render(&mut a, &mut p);
            a.press(p.out.at(167, 490).cloned(), 167, 490);
            match case {
                0 => {
                    a.drag(789, 461);
                    a.drag(167, 490)
                }
                1 => {
                    a.host_lock = true;
                    a.sync_power();
                    a.host_lock = false;
                    a.sync_power()
                }
                _ => a.d.groups[0][0] = demo::sample(0, Danger, 0, a.now),
            }
            a.tick += 1600;
            a.release(p.out.at(167, 490), 167, 490);
            assert_eq!(a.d.items().len(), 1);
        }
    }
    #[test]
    fn inline_and_selection_keep_context() {
        for (status, button) in [(Input, 1), (Approve, 0), (Danger, 1)] {
            let (mut a, mut p) = setup();
            a.action(Cmd::Status(status), 0);
            let key = a.d.current(0).unwrap().key.clone();
            a.action(Cmd::Open(key.clone()), 0);
            render(&mut a, &mut p);
            let item = a.d.items().into_iter().find(|q| q.key == key).unwrap();
            let area = p
                .out
                .hits
                .iter()
                .find(|h| h.cmd == Cmd::Decide(item.clone(), button))
                .unwrap()
                .area;
            click(&mut a, &mut p, area[0] + 20, area[1] + 10, 1600).unwrap();
            assert_eq!(a.ui.as_ref().unwrap().page, Page::Detail(key.clone()));
            assert!(a.d.find(&key).unwrap().requests.is_empty())
        }
    }
    #[test]
    fn lock_clear_and_no_live_submission() {
        let (mut a, mut p) = setup();
        a.d.demo = false;
        for j in a.d.groups.iter_mut().flatten() {
            j.source = "本机"
        }
        let q = a.d.items()[0].clone();
        a.go(Page::Request(q.clone()), false);
        render(&mut a, &mut p);
        assert!(!p.out.hits.iter().any(|h| matches!(h.cmd, Cmd::Decide(..))));
        a.action(Cmd::Decide(q.clone(), 1), 3000);
        assert!(a.d.items().contains(&q));
        a.host_lock = true;
        a.sync_power();
        p.paint(&mut a).unwrap();
        assert!(
            p.out.hits.is_empty()
                && !p.loaded()
                && a.d.items().is_empty()
                && a.d.groups.iter().all(Vec::is_empty)
        );
    }
    #[test]
    fn rotate_and_touch_identity() {
        let (mut a, mut p) = setup();
        a.d.cfg.rotate = true;
        render(&mut a, &mut p);
        let (x, y) = (22 + 799 - 269, 59 + 479 - 88);
        assert!(matches!(p.out.at(x, y).unwrap().cmd, Cmd::Open(_)));
        click(&mut a, &mut p, x, y, 20).unwrap();
        assert!(matches!(a.ui.as_ref().unwrap().page, Page::Detail(_)));
        a.go(Page::Touch, false);
        render(&mut a, &mut p);
        a.press(p.out.at(x, y).cloned(), x, y);
        assert_eq!(a.ui.as_ref().unwrap().trail.back(), Some(&(269, 88)));
    }
    #[test]
    fn simulated_usb_and_time() {
        let (mut a, _) = setup();
        a.action(Cmd::DeviceSim(0), 0);
        assert!(a.d.offline);
        a.action(Cmd::DeviceSim(1), 0);
        a.update(1199, a.now);
        assert!(a.d.offline);
        a.update(1200, a.now);
        assert!(!a.d.offline);
        a.action(Cmd::DeviceSim(5), 0);
        assert!(win::clock(&a.d.cfg, a.now, a.d.mock_clock)
            .zone
            .contains("夏令时"));
        a.action(Cmd::DeviceSim(11), 0);
        assert!(a.d.asleep);
        a.action(Cmd::DeviceSim(8), 0);
        assert!(a.d.asleep);
        a.action(Cmd::DeviceSim(12), 0);
        assert!(!a.d.asleep);
        a.action(Cmd::DeviceSim(2), 0);
        a.update(6200, a.now);
        assert!(!a.d.offline && a.link.is_none())
    }
    #[test]
    fn review_requires_visible_single_record_and_manual_leave() {
        for cause in 0..4 {
            let (mut a, mut p) = setup();
            a.d.demo = false;
            let mut j = demo::sample(0, Input, 0, a.now);
            j.stale = true;
            j.state = Review;
            j.source = "本机";
            if cause == 1 {
                j.requests[0].labels.push((1, "另一个问题".into()))
            }
            let k = j.key.clone();
            a.d.groups[0] = vec![j];
            a.go(Page::Detail(k.clone()), false);
            render(&mut a, &mut p);
            if cause == 2 {
                a.host_lock = true;
                a.sync_power()
            } else if cause == 3 {
                a.d.cfg.privacy = "仅状态".into();
                render(&mut a, &mut p)
            }
            if cause != 2 {
                a.action(Cmd::Back, 0);
                assert_eq!(a.d.find(&k).is_none(), cause == 0)
            } else {
                assert!(a.ui.as_ref().unwrap().opened.is_none())
            }
        }
    }
    #[test]
    fn settings_commit_failure_and_cancel() {
        let (mut a, _) = setup();
        let tmp = Sandbox::new();
        a.store.root = tmp.0.clone();
        a.action(Cmd::Quick, 0);
        a.action(Cmd::Change(Change::Flag(Flag::Watch(0))), 0);
        a.action(Cmd::Cancel, 0);
        assert!(a.d.cfg.watch[0] && !a.store.file().exists());
        a.action(Cmd::Change(Change::Sleep(1)), 0);
        assert_eq!(a.store.read().0.sleep, "永不休眠");
        a.store.root = a.store.file();
        a.action(Cmd::Change(Change::Sleep(0)), 0);
        assert!(!a.warning.is_empty());
        assert_eq!(a.d.cfg.sleep, "永不休眠");
    }
    #[test]
    fn diagnostic_does_not_observe_real_desktop() {
        let (mut a, mut p) = setup();
        a.d.demo = false;
        a.action(Cmd::Audit, 0);
        render(&mut a, &mut p);
        let f = a.ui.as_ref().unwrap();
        let r = &f.audit.as_ref().unwrap().projected;
        assert!(r
            .iter()
            .all(|v| !v.selected.is_empty() && v.selected == v.preview && v.selected == v.usb));
        a.action(Cmd::Lite, 0);
        p.paint(&mut a).unwrap();
        assert!(!p.loaded() && a.ui.is_none())
    }
}

#[cfg(test)]
mod resources_after_switch {
    use super::*;
    use crate::audit::{resources, Resources};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS,
    };
    fn present(a: &mut Host, p: &mut shell::Frames, n: usize) -> Resources {
        for _ in 0..n {
            a.tick += 50;
            a.now += 50;
            p.paint(a).unwrap();
        }
        resources().unwrap()
    }
    fn gdi() -> u32 {
        unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) }
    }
    #[test]
    #[ignore = "isolated sampling, run in a dedicated release test process"]
    fn compact_full_compact() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut a = isolated(root.parent().unwrap());
        let mut p = shell::Frames::new().unwrap();
        let baseline = present(&mut a, &mut p, 15);
        println!(
            "initial ws={} private={} handles={} gdi={}",
            baseline.working,
            baseline.private,
            baseline.handles,
            gdi()
        );
        let mut compact = vec![];
        let mut full = vec![];
        let mut objects = vec![];
        for i in 0..30 {
            a.action(Cmd::Full, 0);
            a.action(Cmd::Scene(i % 12), 0);
            present(&mut a, &mut p, 7);
            a.action(Cmd::Audit, 0);
            full.push(present(&mut a, &mut p, 3));
            a.action(Cmd::Lite, 0);
            let lite = present(&mut a, &mut p, 6);
            assert!(!p.loaded() && a.ui.is_none() && a.live.is_none() && a.link.is_none());
            compact.push(lite);
            objects.push(gdi());
            if i % 5 == 0 || i == 29 {
                println!(
                    "return {} ws={} private={} handles={} threads={} gdi={}",
                    i + 1,
                    lite.working,
                    lite.private,
                    lite.handles,
                    lite.threads,
                    gdi()
                )
            }
        }
        let last = compact.last().unwrap();
        println!(
            "full_max ws={} private={} handles={} peak_ws={} peak_commit={}",
            full.iter().map(|s| s.working).max().unwrap(),
            full.iter().map(|s| s.private).max().unwrap(),
            full.iter().map(|s| s.handles).max().unwrap(),
            last.peak_working,
            last.peak_commit
        );
        assert!(full
            .iter()
            .chain(compact.iter())
            .all(|s| s.working.max(s.private) < 100_000_000));
        assert!(
            last.private < compact[4].private + 2_000_000
                && last.working < compact[4].working + 3_000_000
        );
        assert!(objects.last().unwrap() <= &objects[4] && last.handles <= compact[4].handles + 1);
    }
}
