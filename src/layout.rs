use crate::profile::Profile;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Power,
    Cpu,
    Ram,
    Gpu,
    App,
    Clock,
    Tray,
    TrayIcon(usize),
    Device(u64),
    Language,
    Wifi,
    Sound,
    Bluetooth,
    Calculator,
    Battery,
    Media,
    Trash,
    Notifications,
}
impl Action {
    pub fn key(self) -> String {
        match self {
            Self::Device(id) => crate::devices::token(id),
            Self::TrayIcon(_) => "tray".to_string(),
            Self::App => "active_app".to_string(),
            Self::Gpu => "vram".to_string(),
            Self::Language => "lang".to_string(),
            Self::Calculator => "calc".to_string(),
            other => format!("{other:?}").to_lowercase(),
        }
    }
    pub fn interactive(self) -> bool {
        !matches!(self, Self::App | Self::Gpu | Self::Ram | Self::Cpu)
    }
}
pub struct Button {
    pub id: Action,
    pub x: i32,
    pub w: i32,
}
pub fn bar_span(left: i32, right: i32, length: i32) -> (i32, i32) {
    let available = (right - left).max(1);
    let width = ((available * length + 50) / 100).max(1);
    (left + (available - width) / 2, width)
}
pub fn layout(
    width: i32,
    height: i32,
    p: &Profile,
    apps: usize,
    media_visible: bool,
    battery: bool,
    devices: &[u64],
) -> Vec<Button> {
    use Action::*;
    let unit = |n: i32| (n * height / 28).max(1);
    let cw = unit(if p.bar_date { 148 } else { 86 }).min(width / 2);
    let cx = (width - cw) / 2;
    let mut result = vec![Button {
        id: Clock,
        x: cx,
        w: cw,
    }];
    let cut = p.order.iter().position(|k| k == "clock").unwrap_or(0);
    for (left, keys) in [(true, &p.order[..cut]), (false, &p.order[cut + 1..])] {
        let mut entries = vec![];
        for key in keys {
            if let Some(id) = crate::devices::identify(key) {
                if devices.contains(&id) {
                    entries.push((Device(id), 34));
                }
                continue;
            }
            let (id, w, show) = match key.as_str() {
                "power" => (Power, 35, p.show_power),
                "cpu" => (Cpu, 44, p.cpu),
                "ram" => (Ram, 44, p.ram),
                "vram" => (Gpu, 48, p.vram),
                "active_app" => (App, 220, p.active_app),
                "media" if media_visible && p.show_media => (Media, 172, true),
                "tray" if p.bar_tray => {
                    entries.push((Tray, 28));
                    for i in 0..apps {
                        entries.push((TrayIcon(i), 32))
                    }
                    continue;
                }
                "lang" => (Language, 38, p.bar_tools && p.show_lang),
                "wifi" => (Wifi, 32, p.bar_tools && p.show_wifi),
                "bluetooth" => (Bluetooth, 32, p.bar_tools && p.show_bluetooth),
                "sound" => (Sound, 32, p.bar_tools && p.show_sound),
                "calc" => (Calculator, 32, p.bar_tools && p.show_calc),
                "battery" => (
                    Battery,
                    if p.battery_pct { 67 } else { 35 },
                    p.bar_tools && p.show_battery && battery,
                ),
                "trash" => (Trash, 32, p.bar_tools && p.show_trash),
                "notifications" => (Notifications, 32, p.bar_tools && p.show_notifications),
                _ => continue,
            };
            if show {
                entries.push((id, w))
            }
        }
        let space = cx - unit(9);
        let total = |v: &[(Action, i32)]| v.iter().map(|(_, n)| unit(*n)).sum::<i32>();
        let deficit = (total(&entries) - space).max(0);
        if let Some((_, w)) = entries.iter_mut().find(|e| e.0 == App) {
            *w = (*w - deficit * 28 / height - 1).max(38)
        }
        while total(&entries) > space && !entries.is_empty() {
            if let Some(i) = entries
                .iter()
                .rposition(|(id, _)| matches!(id, TrayIcon(_) | App | Gpu | Ram | Cpu))
            {
                entries.remove(i);
            } else if let Some(i) = entries.iter().rposition(|(id, _)| matches!(id, Device(_))) {
                entries.remove(i);
            } else {
                entries.pop();
            }
        }
        let mut x = if left {
            unit(9)
        } else {
            width - unit(9) - total(&entries)
        };
        let media_width = entries
            .last()
            .filter(|e| e.0 == Media)
            .map_or(0, |e| unit(e.1));
        for (id, n) in entries {
            if left && id == Media && media_width > 0 {
                x = cx - media_width;
            }
            let w = unit(n);
            result.push(Button { id, x, w });
            x += w;
        }
    }
    result.sort_by_key(|b| b.x);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wireless_devices_move_separately_and_leave_no_gap_when_disconnected() {
        let p = Profile {
            order: crate::profile::buttons("dev-0000000000000001,clock,dev-0000000000000002,tray"),
            ..Default::default()
        };
        let row = layout(1920, 28, &p, 2, false, true, &[1, 2]);
        let x = |id| row.iter().find(|b| b.id == id).unwrap().x;
        assert!(x(Action::Device(1)) < x(Action::Clock) && x(Action::Clock) < x(Action::Device(2)));
        let row = layout(1920, 28, &p, 2, false, true, &[2]);
        assert!(!row.iter().any(|b| b.id == Action::Device(1)));
    }
    #[test]
    fn clock_remains_centered_and_controls_never_overlap() {
        for width in [480, 768, 1024, 1366, 1920, 2560, 3840] {
            for height in [22, 28, 44, 60] {
                let buttons = layout(width, height, &Profile::default(), 4, true, true, &[]);
                let clock = buttons.iter().find(|b| b.id == Action::Clock).unwrap();
                assert!((2 * clock.x + clock.w - width).abs() <= 1);
                assert!(buttons.iter().all(|b| b.x >= 0 && b.x + b.w <= width));
                for pair in buttons.windows(2) {
                    assert!(pair[0].x + pair[0].w <= pair[1].x)
                }
            }
        }
    }
}
#[cfg(test)]
mod interaction {
    use super::*;
    #[test]
    fn playback_controls_follow_the_current_session() {
        let profile = Profile::default();
        let active = layout(1920, 28, &profile, 4, true, true, &[]);
        let cut = active.iter().position(|b| b.id == Action::Clock).unwrap();
        assert_eq!(active[cut - 1].id, Action::Media);
        assert!(active[cut - 1].w >= 140);
        assert_eq!(active.iter().filter(|b| b.id == Action::Media).count(), 1);
        let idle = layout(1920, 28, &profile, 4, false, true, &[]);
        assert!(!idle.iter().any(|b| matches!(b.id, Action::Media)));
        assert_eq!(
            active[cut].x,
            idle.iter().find(|b| b.id == Action::Clock).unwrap().x
        );
    }
    #[test]
    fn order_survives_reload() {
        let p = Profile::parse("order=wifi,wifi,garbage,clock,power\nreveal_delay=9999\n");
        let q = Profile::parse(&p.serialize());
        assert_eq!(q.reveal_delay, 2000);
        assert_eq!(q.order.len(), crate::profile::TOOLS.len());
        let row = layout(1920, 28, &q, 1, false, true, &[]);
        assert_eq!(row[0].id, Action::Wifi);
        assert_eq!(row[1].id, Action::Clock);
        assert_eq!(row[2].id, Action::Power);
    }
    #[test]
    fn narrow_layout_never_overlaps() {
        let mut p = Profile::default();
        for _ in 0..p.order.len() {
            p.order.rotate_left(1);
            for w in [320, 480, 768, 1024, 1440, 1920, 3840] {
                for h in [22, 28, 44, 55, 78, 104] {
                    let row = layout(w, h, &p, 64, true, true, &[]);
                    assert!(
                        row.windows(2)
                            .all(|pair| pair[0].x + pair[0].w <= pair[1].x),
                        "{w} {h} {:?}",
                        p.order
                    );
                    assert!(row.iter().all(|b| b.x >= 0 && b.x + b.w <= w))
                }
            }
        }
    }
}
pub fn sound_icon(level: u8, muted: bool) -> char {
    match if muted { 0 } else { level } {
        0 => '\u{e74f}',
        1..=33 => '\u{e993}',
        34..=66 => '\u{e994}',
        _ => '\u{e995}',
    }
}
pub fn wifi_icon(on: Option<bool>, bars: Option<u8>) -> char {
    match (on, bars) {
        (Some(false), _) => '\u{e701}',
        (_, None) => '\u{e774}',
        (_, Some(0 | 1)) => '\u{e872}',
        (_, Some(2)) => '\u{e873}',
        (_, Some(3)) => '\u{e874}',
        _ => '\u{e701}',
    }
}
#[cfg(test)]
mod feedback {
    use super::*;
    #[test]
    fn labels_are_inert() {
        for a in [Action::Ram, Action::Gpu, Action::Cpu, Action::App] {
            assert!(!a.interactive())
        }
        assert!(Action::Sound.interactive());
    }
    #[test]
    fn audio_level_and_mute() {
        assert_eq!(sound_icon(100, true), sound_icon(0, false));
        let mut icons = [0, 1, 34, 67].map(|v| sound_icon(v, false)).to_vec();
        icons.sort();
        icons.dedup();
        assert_eq!(icons.len(), 4)
    }
    #[test]
    fn radio_states() {
        assert_ne!(wifi_icon(Some(false), None), wifi_icon(Some(true), None));
        assert_ne!(
            wifi_icon(Some(true), Some(1)),
            wifi_icon(Some(true), Some(5))
        );
    }
}
#[test]
fn centered_span_preserves_odd_pixels_and_monitor_offsets() {
    for (left, right, pct, expected) in [
        (0, 1920, 75, (240, 1440)),
        (100, 2021, 100, (100, 1921)),
        (-1920, 0, 30, (-1248, 576)),
        (17, 18, 30, (17, 1)),
    ] {
        assert_eq!(bar_span(left, right, pct), expected);
    }
}
