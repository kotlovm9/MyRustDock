#[derive(Default)]
pub struct EdgeDelay(Option<u64>);
impl EdgeDelay {
    pub fn ready(&mut self, at_edge: bool, now_ms: u64, delay: u32) -> bool {
        if !at_edge {
            self.0 = None;
            return false;
        }
        now_ms.saturating_sub(*self.0.get_or_insert(now_ms)) >= u64::from(delay)
    }
}
pub fn flight([l, t, r, b]: [i32; 4], [x, y]: [i32; 2], phase: f32, genie: bool) -> [i32; 4] {
    let k = ease(phase);
    let bell = k * (1. - k);
    let w = (r - l) as f32;
    let h = (b - t) as f32;
    let scale = 52. / w.max(h).max(1.);
    let mut sx = 1. - (1. - scale) * k;
    let mut sy = sx;
    let mut travel = k;
    if genie {
        sx *= 1. - 1.4 * bell;
        sy *= 1. + 0.62 * bell;
        travel += 0.55 * bell;
    }
    let cx = (l + r) as f32 / 2.;
    let cy = (t + b) as f32 / 2.;
    let cx = cx + (x as f32 - cx) * travel;
    let cy = cy + (y as f32 - cy) * k;
    let dx = (w * sx / 2.).max(1.);
    let dy = (h * sy / 2.).max(1.);
    [
        (cx - dx).round() as i32,
        (cy - dy).round() as i32,
        (cx + dx).round() as i32,
        (cy + dy).round() as i32,
    ]
}
pub fn flyout_clip(
    height: i32,
    dpi: i32,
    progress: f32,
    bottom: bool,
    media: bool,
) -> (i32, i32, i32) {
    let visible = ((height as f32 * progress).round() as i32).clamp(1, height);
    let top = if bottom { height - visible } else { 0 };
    let diameter = if media { 46 } else { 24 } * dpi / 96;
    (top, top + visible, diameter.min(visible))
}
pub fn popup_height(kind: &str, n: usize) -> i32 {
    match kind {
        "language" => 68 + 41 * n.clamp(1, 8) as i32,
        "clock" => 379,
        "notifications" => 426,
        "calculator" => 409,
        "wifi" | "bluetooth" => 392,
        "cpu" | "ram" | "gpu" => 268,
        "power" => 238,
        "battery" => 312,
        "preferences" => 64,
        "media" => 340,
        _ => 222,
    }
}
pub fn pin(pins: &mut Vec<u64>, id: u64, target: Option<u64>) {
    if target == Some(id) {
        return;
    }
    let slot = pins.iter().position(|&x| Some(x) == target);
    pins.retain(|&x| x != id);
    let i = slot.unwrap_or(pins.len()).min(pins.len());
    pins.insert(i, id);
}
pub fn position(sw: i32, sh: i32, w: i32, h: i32, bar: i32, gap: i32, corner: i32) -> (i32, i32) {
    let x = (sw - w).max(0);
    let y = (sh - h).max(0);
    (
        (if corner & 1 == 1 { x - gap } else { gap }).clamp(0, x),
        (if corner >= 2 { y - gap } else { bar + gap }).clamp(0, y),
    )
}
pub fn ease(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * t * (10. + t * (6. * t - 15.))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flyout_clip_stays_inside_the_window_from_first_frame_to_last() {
        for height in [1, 58, 199, 426] {
            for step in 0..=100 {
                let t = ease(step as f32 / 100.);
                let (top, end, size) = flyout_clip(height, 120, t, false, false);
                assert_eq!(top, 0);
                assert!(
                    (1..=height).contains(&end),
                    "height {height}, step {step}, end {end}"
                );
                assert!((1..=end).contains(&size));
                assert_eq!(
                    flyout_clip(height, 120, t, true, false),
                    (height - end, height, size)
                );
            }
        }
        for (dpi, diameter) in [(96, 24), (120, 30), (144, 36), (192, 48)] {
            assert_eq!(flyout_clip(199, dpi, 1., false, false), (0, 199, diameter));
        }
        assert_eq!(flyout_clip(396, 144, 1., true, true), (0, 396, 69));
    }
    #[test]
    fn tray_move_is_stable() {
        let mut pins = vec![10, 20, 30];
        pin(&mut pins, 30, Some(10));
        assert_eq!(pins, [30, 10, 20]);
        pin(&mut pins, 30, Some(30));
        assert_eq!(pins, [30, 10, 20]);
        pin(&mut pins, 10, None);
        assert_eq!(pins, [30, 20, 10]);
        pin(&mut pins, 11, Some(77));
        assert_eq!(pins, [30, 20, 10, 11]);
    }
    #[test]
    fn corners_stay_on_screen() {
        for (i, pos) in [(0, (8, 36)), (1, (692, 36)), (2, (8, 392)), (3, (692, 392))] {
            assert_eq!(position(1000, 800, 300, 400, 28, 8, i), pos)
        }
        assert_eq!(position(240, 180, 240, 180, 28, 8, 3), (0, 0));
    }
    #[test]
    fn fade_reverses_without_jumps() {
        let mut last = 0.;
        for i in 0..=100 {
            let t = i as f32 / 100.;
            let s = ease(t);
            assert!((s + ease(1. - t) - 1.).abs() < 0.00001);
            assert!(s >= last && s - last < 0.02);
            last = s;
        }
        assert_eq!((ease(-1.), ease(2.)), (0., 1.));
    }
}
#[cfg(test)]
mod v8 {
    use super::*;
    #[test]
    fn collapse_targets_the_dock() {
        let bounds = [-300, 50, 900, 850];
        for genie in [true, false] {
            assert_eq!(flight(bounds, [1500, 980], 0., genie), bounds);
            let mut prev = 1201;
            for i in 0..=100 {
                let [l, t, r, b] = flight(bounds, [1500, 980], i as f32 / 100., genie);
                assert!(r > l && b > t && r - l <= prev + 1);
                prev = r - l;
            }
            let [l, t, r, b] = flight(bounds, [1500, 980], 1., genie);
            assert_eq!([l + r, t + b], [3000, 1960]);
        }
    }
    #[test]
    fn delay_restarts_when_edge_is_left() {
        let mut d = EdgeDelay::default();
        assert!(!d.ready(true, 100, 200));
        assert!(!d.ready(true, 299, 200));
        assert!(!d.ready(false, 300, 200));
        assert!(!d.ready(true, 410, 200));
        assert!(d.ready(true, 610, 200));
        assert!(d.ready(true, 810, 0));
    }
    #[test]
    fn compact_language_height() {
        assert!(popup_height("language", 2) < 170);
        assert!(popup_height("language", 6) > popup_height("language", 2));
        assert!(popup_height("language", 999) < 420);
    }
}
#[cfg(test)]
mod regressions {
    use super::*;
    #[test]
    fn move_to_next_slot_and_back() {
        let mut v = vec![7, 9, 13];
        pin(&mut v, 7, Some(9));
        assert_eq!(v, [9, 7, 13]);
        pin(&mut v, 7, Some(9));
        assert_eq!(v, [7, 9, 13]);
    }
}
pub fn covers_screen([x, y, w, h]: [i32; 4], [sw, sh]: [i32; 2]) -> bool {
    x <= 0 && y <= 0 && x.saturating_add(w) >= sw && y.saturating_add(h) >= sh
}
pub fn tray_title(name: &str, tooltip: &str, label: &str) -> bool {
    let name = name.trim().to_lowercase();
    [tooltip, label]
        .iter()
        .map(|s| s.trim().to_lowercase())
        .any(|s| {
            !s.is_empty()
                && (name == s
                    || s.len() >= 3
                        && name.strip_prefix(&s).is_some_and(|suffix| {
                            suffix.starts_with(['\n', '\r', ' ', '—', ':', '-', '('])
                        }))
        })
}
#[cfg(test)]
mod shell_tests {
    use super::*;
    #[test]
    fn tray_titles_are_specific() {
        assert!(tray_title("Steam — 2 уведомления", "Steam", "steam"));
        assert!(tray_title(
            "Telegram\nНовое сообщение",
            "Telegram",
            "Telegram"
        ));
        assert!(!tray_title("SteamVR", "", "Steam"));
        assert!(!tray_title("Показать скрытые значки", "", ""));
    }
    #[test]
    fn tiled_windows_leave_dock_enabled() {
        assert!(!covers_screen([0, 24, 2560, 1600], [2560, 1600]));
        assert!(!covers_screen([0, 0, 1800, 1600], [2560, 1600]));
        assert!(covers_screen([0, 0, 2560, 1600], [2560, 1600]));
    }
}
pub fn choose_session<T>(previous: Option<T>, active: Option<T>, command: bool) -> Option<T> {
    if command {
        previous
    } else {
        active.or(previous)
    }
}
#[cfg(test)]
mod playback_tests {
    use super::*;
    #[test]
    fn pause_and_close() {
        assert_eq!(choose_session(Some("VLC"), None, false), Some("VLC"));
        assert_eq!(choose_session(None::<&str>, None, false), None);
        assert_eq!(
            choose_session(Some("VLC"), Some("Spotify"), false),
            Some("Spotify")
        );
        assert_eq!(
            choose_session(Some("VLC"), Some("Spotify"), true),
            Some("VLC")
        );
        assert_eq!(choose_session(None, Some("Spotify"), true), None);
    }
}

#[derive(Default)]
pub struct PowerPrompt(Option<&'static str>);
impl PowerPrompt {
    pub fn input(&mut self, message: &str) -> Option<&'static str> {
        let previous = self.0.take();
        match message {
            "ask:shutdown" => self.0 = Some("shutdown"),
            "ask:restart" => self.0 = Some("restart"),
            _ => {
                return previous
                    .filter(|&action| message.strip_suffix("-confirmed") == Some(action))
            }
        }
        None
    }
}
#[cfg(test)]
mod power_tests {
    use super::PowerPrompt;
    #[test]
    fn confirmation_must_be_current_match_and_be_used_once() {
        let mut prompt = PowerPrompt::default();
        for action in ["shutdown", "restart"] {
            let ask = format!("ask:{action}");
            let yes = format!("{action}-confirmed");
            for msg in [action, &yes, &ask, "cancel-power", &yes, &ask] {
                assert_eq!(prompt.input(msg), None);
            }
            assert_eq!(prompt.input(&yes), Some(action));
            assert_eq!(prompt.input(&yes), None);
        }
        prompt.input("ask:shutdown");
        prompt.input("ask:restart");
        assert_eq!(prompt.input("shutdown-confirmed"), None);
    }
}
