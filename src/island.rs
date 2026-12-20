use crate::layout::{layout, Action, Button};
use crate::{
    meters::{self, Meters},
    profile::{Entry, Profile},
    send,
    shell::Window,
    skin::{self, blit},
    surface::Surface,
    Event,
};
use image::{
    imageops::{resize, FilterType},
    RgbaImage,
};
use std::{
    collections::{BTreeMap, HashMap},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Globalization::*,
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime},
        UI::{Input::KeyboardAndMouse::GetKeyboardLayout, WindowsAndMessaging::*},
    },
};
fn small_icon<'a>(
    images: &'a mut HashMap<String, RgbaImage>,
    e: &Entry,
    size: i32,
) -> &'a RgbaImage {
    images
        .entry(format!("{}-{size}", e.key))
        .or_insert_with(|| {
            resize(
                &skin::icon(e),
                size as u32,
                size as u32,
                FilterType::Lanczos3,
            )
        })
}
fn clock(p: &Profile) -> String {
    let mut st = SYSTEMTIME::default();
    unsafe {
        GetLocalTime(&mut st);
    }
    let mut text = String::new();
    if p.bar_date {
        let day = ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"][st.wDayOfWeek as usize];
        let month = [
            "янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
        ][st.wMonth as usize - 1];
        text = format!("{day} {} {month}  ", st.wDay);
    }
    text.push_str(&format!("{}:{:02}", st.wHour, st.wMinute));
    if p.seconds {
        text.push_str(&format!(":{:02}", st.wSecond));
    }
    text
}
fn language(hwnd: HWND) -> String {
    unsafe {
        let tid = GetWindowThreadProcessId(hwnd, null_mut());
        let lang = GetKeyboardLayout(tid) as usize as u32 & 0xffff;
        let mut buf = [0u16; 12];
        let n = GetLocaleInfoW(lang, LOCALE_SISO639LANGNAME, buf.as_mut_ptr(), 12);
        String::from_utf16_lossy(&buf[..(n - 1).max(0) as usize]).to_uppercase()
    }
}
fn glyph(id: Action, state: crate::wireless::Status) -> Option<char> {
    use Action::*;
    Some(match id {
        Tray => '\u{e76b}',
        Power => '\u{e7e8}',
        Wifi => crate::layout::wifi_icon(state.wifi, state.bars),
        Sound => crate::layout::sound_icon(state.level, state.mute),
        Bluetooth => '\u{e702}',
        Calculator => '\u{e8ef}',
        Trash => '\u{e74d}',
        Notifications => '\u{ea8f}',
        _ => return None,
    })
}
fn draw_text(
    img: &mut RgbaImage,
    (x, y, w, h): (i32, i32, i32, i32),
    value: &str,
    font: i32,
    symbol: bool,
    ink: [u8; 4],
) {
    if w < 1 || h < 1 {
        return;
    }
    let Ok(mut surface) = Surface::new(w, h) else {
        return;
    };
    let mask = surface.text_mask(
        value,
        font,
        if symbol {
            "Segoe MDL2 Assets"
        } else {
            "Segoe UI Semibold"
        },
    );
    let end = mask
        .chunks(w as usize)
        .filter_map(|row| row.iter().rposition(|&v| v != 0))
        .max()
        .unwrap_or(0) as i32;
    let shift = if y < 0 { 0 } else { (w - end) / 2 };
    for (i, v) in mask.into_iter().enumerate().filter(|(_, v)| *v > 0) {
        let px = x + shift + i as i32 % w;
        let py = y.max(0) + i as i32 / w;
        if let Some(dest) = img.get_pixel_mut_checked(px as u32, py as u32) {
            for (ch, target) in dest.0.iter_mut().zip(ink) {
                *ch = ((*ch as u16 * (255 - v as u16) + target as u16 * v as u16 + 127) / 255) as u8
            }
        }
    }
}
fn text_device(
    img: &mut RgbaImage,
    (x, w, h): (i32, i32, i32),
    number: &str,
    d: &crate::devices::Device,
    ink: [u8; 4],
) {
    let width = h * 21 / 28;
    let left = x + (w - width) / 2;
    let top = h * 3 / 4;
    let level = d.percent.unwrap_or_default() as i32;
    let fill = if d.asleep || d.percent.is_none() {
        [158, 154, 149, 255]
    } else if d.charging {
        [241, 210, 65, 255]
    } else if level <= 15 {
        [85, 78, 248, 255]
    } else if level <= 30 {
        [58, 180, 244, 255]
    } else {
        [121, 212, 59, 255]
    };
    draw_text(img, (x, 0, w, top + 1), number, h * 13 / 28, false, ink);
    for j in 0..(h / 12).max(2) {
        for i in 0..width {
            let color =
                if d.percent.is_none() || i < (width * level / 100).max(i32::from(level > 0)) {
                    fill
                } else {
                    [120, 120, 120, 255]
                };
            if let Some(px) = img.get_pixel_mut_checked((left + i) as u32, (top + j) as u32) {
                px.0 = color;
            }
        }
    }
}
fn highlight(img: &mut RgbaImage, b: &Button, h: i32, dark: bool) {
    let ink = if dark { [255; 4] } else { [34, 30, 26, 255] };
    let cx = (b.x as f32 + b.w as f32 * 0.5, h as f32 * 0.5);
    let radius = h as f32 / 3.;
    let half = (b.w as f32 * 0.5 - radius - 1.).max(0.);
    for y in 0..h {
        for x in b.x..b.x + b.w {
            let d = ((x as f32 + 0.5 - cx.0).abs() - half)
                .max(0.)
                .hypot(y as f32 + 0.5 - cx.1);
            let a = (radius + 0.5 - d).clamp(0., 1.) * 0.16;
            if let Some(p) = img.get_pixel_mut_checked(x as u32, y as u32) {
                for (c, target) in p.0.iter_mut().zip(ink) {
                    *c = (*c as f32 + (target as f32 - *c as f32) * a).round() as u8
                }
            }
        }
    }
}
fn backdrop(w: i32, h: i32, p: &Profile) -> RgbaImage {
    let [red, green, blue] = p.bar_rgb();
    let opacity = p.bar_opacity;
    let r = (h as f32 * p.bar_radius as f32 / 100.)
        .round()
        .min(w.min(h) as f32 / 2.);
    RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        let dx = (r - 0.5 - (x as i32).min(w - 1 - x as i32) as f32).max(0.);
        let dy = (r - 0.5 - (y as i32).min(h - 1 - y as i32) as f32).max(0.);
        let coverage = if r == 0. {
            1.
        } else {
            (r + 0.5 - dx.hypot(dy)).clamp(0., 1.)
        };
        let a = (opacity as f32 * 2.55 * coverage) as u16;
        let c = |v: u8| (v as u16 * a / 255) as u8;
        image::Rgba([c(blue), c(green), c(red), a as u8])
    })
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    static CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    if msg != 0 && msg == *CREATED.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated"))) {
        send(Event::Reposition(true));
        return 0;
    }
    match msg {
        crate::desktop::REPOSITION => {
            if wp == windows_sys::Win32::UI::Shell::ABN_POSCHANGED as usize {
                send(Event::Reposition(false))
            }
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_LBUTTONDOWN => {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
            send(Event::BarDown(lp as i16 as i32));
            0
        }
        WM_LBUTTONUP => {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
            send(Event::BarUp(lp as i16 as i32, (lp >> 16) as i16 as i32));
            0
        }
        WM_RBUTTONUP => {
            send(Event::BarMenu(lp as i16 as i32));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
fn create() -> HWND {
    unsafe {
        let name = w!("QuayDock.Island");
        let h = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            hInstance: h,
            lpszClassName: name,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            name,
            null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            h,
            null(),
        )
    }
}
#[derive(Default)]
pub struct Bar {
    hwnd: HWND,
    reserve: crate::desktop::Reservation,
    next: Option<Instant>,
    buttons: Vec<Button>,
    pins: Vec<(u64, Entry)>,
    held: Option<(i32, Action)>,
    pub tray: crate::tray::Tray,
    meters: Meters,
    images: HashMap<String, RgbaImage>,
    focus: HWND,
    pub player: crate::media::Player,
    status: crate::wireless::Monitor,
    hover: Option<Action>,
    base: Option<RgbaImage>,
    canvas: Option<Surface>,
}
impl Drop for Bar {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                self.reserve.release();
                DestroyWindow(self.hwnd);
            }
        }
    }
}
impl Bar {
    pub fn suspend(&mut self) {
        self.reserve.release();
        self.held = None;
        self.invalidate();
        if !self.hwnd.is_null() {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    pub fn reposition(&mut self, reset: bool) {
        if reset {
            self.reserve.release()
        }
        self.reserve.invalidate();
        self.invalidate();
    }
    pub fn refresh_icons(&mut self) {
        self.images.retain(|key, _| !key.starts_with("tray-"));
        self.invalidate();
    }
    pub fn invalidate(&mut self) {
        self.next = None;
    }
    pub fn context(&self, x: i32) {
        if self
            .buttons
            .iter()
            .any(|b| !b.id.interactive() && x >= b.x && x < b.x + b.w)
        {
            return;
        }
        let r = self.bounds();
        if let Some(Action::TrayIcon(i)) = self.hit(x).map(|b| b.id) {
            if let Some((key, _)) = self.pins.get(i) {
                send(Event::Native(*key))
            }
            return;
        }
        send(Event::Panel("preferences".into(), r.left + x, r.bottom))
    }
    pub fn tick(&mut self, p: &Profile, groups: &BTreeMap<String, Vec<Window>>, now: Instant) {
        let fg = unsafe { GetForegroundWindow() };
        let changed = p.island && p.bar_tools && self.status.poll();
        let refresh = changed || self.next.is_none_or(|due| due <= now) || self.focus != fg;
        let mut pt = POINT::default();
        unsafe {
            GetCursorPos(&mut pt);
        }
        let bounds = self.bounds();
        let hover = if pt.y >= bounds.top && pt.y < bounds.bottom {
            self.hit(pt.x - bounds.left).map(|b| b.id)
        } else {
            None
        };
        if !refresh && self.hover == hover {
            return;
        }
        self.hover = hover;
        self.focus = fg;
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        if !p.island {
            self.suspend();
            return;
        }
        if self.hwnd.is_null() {
            self.hwnd = create();
        }
        if self.hwnd.is_null() {
            return;
        }
        let height = p.bar_height
            * unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(self.hwnd) }.max(96) as i32
            / 96;
        let area = self.reserve.apply(self.hwnd, w, height, p.bar_reserve);
        let (left, w) = crate::layout::bar_span(area.left, area.right, p.bar_length);
        if refresh
            || self
                .base
                .as_ref()
                .is_none_or(|a| a.dimensions() != (w as u32, height as u32))
        {
            self.next = Some(now + Duration::from_millis(750));
            self.pins = p
                .tray
                .iter()
                .filter_map(|&id| Some((id, self.tray.get(id)?.clone())))
                .collect();
            let active = groups.values().flatten().find(|win| win.hwnd == fg);
            self.base = Some(self.paint(p, w, height, active));
        }
        let mut img = self.base.as_ref().unwrap().clone();
        if let Some(b) = self.buttons.iter().find(|b| Some(b.id) == hover) {
            highlight(&mut img, b, height, p.bar_dark);
        }
        if self
            .canvas
            .as_ref()
            .is_none_or(|s| s.w != w || s.h != height)
        {
            self.canvas = Surface::new(w, height).ok()
        }
        if let Some(canvas) = &mut self.canvas {
            if canvas
                .show(self.hwnd, left, area.top, &img, height, 255)
                .is_ok()
            {
                unsafe {
                    ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                }
            }
        }
    }
    fn paint(&mut self, p: &Profile, w: i32, h: i32, active: Option<&Window>) -> RgbaImage {
        use Action::*;
        let mut img = backdrop(w, h, p);
        let ink = if p.bar_dark {
            [255; 4]
        } else {
            [43, 35, 32, 255]
        };
        let text = |img: &mut RgbaImage, bounds, value: &str, font, symbol| {
            draw_text(img, bounds, value, font, symbol, ink)
        };
        self.buttons = layout(
            w,
            h,
            p,
            self.pins.len(),
            self.player.track.visible(),
            meters::battery().is_some(),
            &self.tray.devices.visible(p),
        );
        if self.images.len() > 40 {
            self.images.clear();
        }
        let font = h * 13 / 28;
        for b in &self.buttons {
            let (x, w) = (b.x, b.w);
            let label =
                |img: &mut RgbaImage, value: &str| text(img, (x, 0, w, h), value, font, false);
            if let Some(g) = glyph(b.id, self.status.status) {
                text(&mut img, (x, 0, w, h), &g.to_string(), h * 15 / 28, true);
                let state = self.status.status;
                if (b.id == Bluetooth && state.bluetooth == Some(false))
                    || (b.id == Wifi && state.wifi == Some(false))
                {
                    let radius = h * 3 / 10;
                    for i in -radius..=radius {
                        for j in -1..=1 {
                            if let Some(px) = img.get_pixel_mut_checked(
                                (x + w / 2 + i) as u32,
                                (h / 2 + i + j) as u32,
                            ) {
                                px.0 = if j == 0 {
                                    ink
                                } else {
                                    let [r, g, b] = p.bar_rgb();
                                    [b, g, r, 255]
                                }
                            }
                        }
                    }
                }
                continue;
            }
            match b.id {
                Media => {
                    let size = h * 16 / 28;
                    let cover = self.player.track.cover(size);
                    blit(&mut img, &cover, x + 5, (h - size) / 2, 255);
                    text(
                        &mut img,
                        (x + size + 11, -1, w - size - 17, h),
                        &self.player.track.label(),
                        font,
                        false,
                    );
                }
                Device(id) => {
                    if let Some(d) = self.tray.devices.items.iter().find(|d| d.id == id) {
                        let number = d.percent.map_or_else(|| "–".to_string(), |n| n.to_string());
                        let alpha = if d.asleep { 150 } else { 255 };
                        let mut color = ink;
                        color[3] = alpha;
                        text_device(&mut img, (x, w, h), &number, d, color);
                    }
                }
                Clock => label(&mut img, &clock(p)),
                Cpu | Ram | Gpu => {
                    let (name, value) = match b.id {
                        Cpu => ("CPU", self.meters.cpu()),
                        Ram => ("RAM", meters::ram()),
                        _ => ("VRAM", self.meters.gpu()),
                    };
                    text(&mut img, (x, 0, w, h * 4 / 9), name, h * 9 / 28, false);
                    text(
                        &mut img,
                        (x, h * 4 / 9, w, h - h * 4 / 9),
                        &value,
                        h * 12 / 28,
                        false,
                    );
                }
                Language => label(&mut img, &language(self.focus)),
                Battery => {
                    if let Some((level, charging)) = meters::battery() {
                        crate::battery::battery(&mut img, x, h, level, charging, p.bar_dark);
                        if p.battery_pct {
                            text(
                                &mut img,
                                (x + h, 0, w - h, h),
                                &format!("{level}%"),
                                font,
                                false,
                            )
                        }
                    }
                }
                TrayIcon(i) => {
                    if let Some((id, e)) = self.pins.get(i) {
                        let size = h * 17 / 28;
                        let pic = if let Some(src) = self.tray.snapshot(*id) {
                            self.images
                                .entry(format!("tray-{id}-{size}"))
                                .or_insert_with(|| {
                                    resize(src, size as u32, size as u32, FilterType::Lanczos3)
                                })
                        } else {
                            small_icon(&mut self.images, e, size)
                        };
                        blit(&mut img, pic, x + (w - size) / 2, (h - size) / 2, 255);
                    }
                }
                App => {
                    if let Some(win) = active {
                        let size = h * 16 / 28;
                        let e = Entry::custom(&win.path);
                        let pic = small_icon(&mut self.images, &e, size);
                        blit(&mut img, pic, x + 3, (h - size) / 2, 255);
                        {
                            let label = win
                                .title
                                .rsplit(" - ")
                                .next()
                                .filter(|v| v.len() < 26)
                                .unwrap_or(&e.label);
                            text(
                                &mut img,
                                (x + size + 9, -1, w - size - 9, h),
                                label,
                                font,
                                false,
                            )
                        }
                    } else {
                        text(&mut img, (x + 4, -1, w - 4, h), "Рабочий стол", font, false)
                    }
                }
                _ => {}
            }
        }
        img
    }
    fn hit(&self, x: i32) -> Option<&Button> {
        self.buttons
            .iter()
            .find(|b| b.id.interactive() && x >= b.x && x < b.x + b.w)
    }
    pub fn down(&mut self, x: i32) {
        self.held = self.hit(x).map(|b| (x, b.id))
    }
    fn bounds(&self) -> RECT {
        let mut r = RECT::default();
        unsafe {
            GetWindowRect(self.hwnd, &mut r);
        }
        r
    }
    pub fn under_mouse(&self) -> bool {
        let mut pt = POINT::default();
        unsafe {
            GetCursorPos(&mut pt);
            windows_sys::Win32::Graphics::Gdi::PtInRect(&self.bounds(), pt) != 0
        }
    }
    fn device_drop(&self, start: i32, x: i32) -> Option<(String, bool)> {
        let dest = self
            .buttons
            .iter()
            .min_by_key(|b| (x - b.x - b.w / 2).abs())?;
        Some((dest.id.key(), x > start))
    }
    pub fn up(&mut self, x: i32, y: i32) {
        let Some((start, id)) = self.held.take() else {
            return;
        };
        let r = self.bounds();
        if let Action::Device(key) = id {
            if (x - start).abs() > 5 {
                if y >= 0 && y < r.bottom - r.top {
                    if let Some((target, after)) = self.device_drop(start, x) {
                        send(Event::MoveDevice(key, target, after));
                    }
                }
                return;
            }
        }
        if let Action::TrayIcon(i) = id {
            let Some((key, _)) = self.pins.get(i) else {
                return;
            };
            if y > r.bottom - r.top + 6 {
                send(Event::Tray(format!("{key},off")));
                return;
            }
            if (x - start).abs() > 5 {
                if let Some(Action::TrayIcon(j)) = self.hit(x).map(|b| b.id) {
                    if let Some((target, _)) = self.pins.get(j) {
                        send(Event::Tray(format!("{key},{target}")))
                    }
                }
                return;
            }
        }
        if self.hit(x).is_some_and(|b| b.id == id) && y >= 0 && y < r.bottom - r.top {
            send(Event::BarClick(x))
        }
    }
    pub fn click(&self, x: i32) {
        let Some(b) = self.hit(x) else { return };
        let kind = match b.id {
            Action::TrayIcon(i) => {
                send(Event::Native(self.pins[i].0));
                return;
            }
            Action::Device(id) => crate::devices::token(id),
            other => format!("{other:?}").to_lowercase(),
        };
        let r = self.bounds();
        send(Event::Panel(kind, r.left + b.x + b.w / 2, r.bottom));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::meters::load;
    #[test]
    fn bar_has_visible_content_and_clear_corners() {
        let mut bar = Bar::default();
        let mut frame = bar.paint(&Profile::default(), 1920, 28, None);
        assert_eq!(frame.get_pixel(0, 27)[3], 0);
        assert!(frame.pixels().filter(|p| p[0] > 150).count() > 120);
        if let Ok(dir) = std::env::var("QUAYDOCK_RENDER_DIR") {
            for p in frame.pixels_mut() {
                p.0.swap(0, 2);
                let a = p[3] as u32;
                for c in &mut p.0[..3] {
                    *c = (*c as u32 * 255).checked_div(a).unwrap_or(0).min(255) as u8
                }
            }
            frame
                .save(std::path::Path::new(&dir).join("bar.png"))
                .unwrap();
        }
    }
    #[test]
    fn two_wireless_widgets_have_different_targets_and_drag_destinations() {
        let mut bar = Bar::default();
        bar.tray.devices.items=crate::devices::parse(r#"[{"key":"viper","name":"Mouse","percent":100},{"key":"buds","name":"Buds","percent":12}]"#).unwrap();
        let mut p = Profile::default();
        bar.tray.devices.arrange(&mut p);
        let mut img = bar.paint(&p, 1920, 28, None);
        let ids = bar.tray.devices.visible(&p);
        let centers: Vec<i32> = ids
            .iter()
            .map(|id| {
                let b = bar
                    .buttons
                    .iter()
                    .find(|b| b.id == Action::Device(*id))
                    .unwrap();
                b.x + b.w / 2
            })
            .collect();
        assert_ne!(centers[0], centers[1]);
        for (i, &x) in centers.iter().enumerate() {
            assert_eq!(bar.hit(x).unwrap().id, Action::Device(ids[i]));
        }
        for (src, dst) in [(1, 0), (0, 1)] {
            let (target, after) = bar.device_drop(centers[src], centers[dst]).unwrap();
            let mut profile = p.clone();
            assert!(crate::devices::move_widget(
                &mut profile,
                ids[src],
                &target,
                after
            ));
            let position = |i: usize| {
                profile
                    .order
                    .iter()
                    .position(|v| v == &crate::devices::token(ids[i]))
                    .unwrap()
            };
            assert!(position(1) < position(0));
        }
        let x = centers[0] as u32;
        assert_eq!(img.get_pixel(x, 21).0, [121, 212, 59, 255]);
        if let Ok(dir) = std::env::var("QUAYDOCK_RENDER_DIR") {
            for pixel in img.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            image::imageops::crop_imm(&img, x - 30, 0, 110, 28)
                .to_image()
                .save(std::path::Path::new(&dir).join("widgets.png"))
                .unwrap();
        }
    }
    #[test]
    fn cpu_uses_deltas_and_handles_initial_sample() {
        assert_eq!(load((0, 0), (0, 0)), None);
        assert_eq!(load((5, 10), (15, 50)), Some(75));
        assert_eq!(load((3, 8), (2, 4)), None);
    }
}

#[test]
fn adjustable_corners_follow_the_height_and_reach_square() {
    let mut p = Profile::default();
    p.change("bar_radius", 0);
    let square = backdrop(901, 28, &p);
    assert_eq!(square.get_pixel(0, 27), square.get_pixel(450, 27));
    p.change("bar_radius", 50);
    for h in [22, 28, 52, 104] {
        let rounded = backdrop(901, h, &p);
        for x in [0, 900] {
            for y in [0, h as u32 - 1] {
                assert_eq!(rounded.get_pixel(x, y)[3], 0);
            }
        }
        assert!(rounded.get_pixel(0, h as u32 / 2)[3] > 0);
    }
}
