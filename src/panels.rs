use crate::{
    behavior, controls, meters, profile::Profile, settings::Settings, skin::Skin, tray::Tray,
};
use serde_json::{json, Value};
use std::{
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForSystem, WindowsAndMessaging::*},
};
const OPEN_SECONDS: f32 = 0.19;

#[derive(Default)]
pub struct Panels {
    host: Option<Settings>,
    kind: String,
    power_prompt: behavior::PowerPrompt,
    fg: HWND,
    started: Option<Instant>,
    ready: bool,
    down: bool,
    data: Value,
    pub media: Value,
    rx: Option<Receiver<Value>>,
    max_height: i32,
    last: Option<Instant>,
    bottom: bool,
    revealed: bool,
    agenda: crate::tasks_win::Agenda,
}
impl Panels {
    pub fn device_id(&self) -> Option<u64> {
        crate::devices::identify(&self.kind)
    }
    pub fn resize(&self) {
        if let Some(h) = &self.host {
            h.resize();
            if let Some(start) = self.started {
                let t = behavior::ease(start.elapsed().as_secs_f32() / OPEN_SECONDS);
                reveal(h.hwnd(), t, self.bottom, self.kind == "media");
            }
        }
    }
    pub fn hide(&mut self) {
        if let Some(h) = &self.host {
            unsafe {
                ShowWindow(h.hwnd(), SW_HIDE);
            }
        }
        self.power_prompt = Default::default();
        self.kind.clear();
        self.started = None;
        self.rx = None;
        self.data = Value::Null;
    }
    pub fn open(
        &mut self,
        kind: String,
        x: i32,
        edge: i32,
        p: &Profile,
        tray: &Tray,
        skin: &mut Skin,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.kind == kind {
            self.hide();
            return Ok(());
        }
        if self.kind.is_empty() {
            self.fg = unsafe { GetForegroundWindow() }
        }
        self.power_prompt = Default::default();
        self.kind = kind;
        if self.host.is_none() {
            self.host = Some(Settings::new(true)?)
        }
        let host = self.host.as_ref().unwrap();
        let hwnd = host.hwnd();
        unsafe {
            let dpi = GetDpiForSystem() as i32;
            let scale = |n: i32| n * dpi / 96;
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let gap = scale(9);
            let grid = if self.kind == "tray" {
                tray.grid(p)
            } else {
                (0, 0)
            };
            let w = scale(match self.kind.as_str() {
                "language" | "preferences" => 224,
                "power" => 248,
                _ if self.device_id().is_some() => 300,
                "tray" => grid.0,
                "media" => 400,
                "sound" | "trash" | "battery" => 292,
                "calculator" => 312,
                "clock" => 656,
                _ => 360,
            })
            .min(sw);
            let mut work = RECT::default();
            let bottom = if !p.hide_taskbar
                && SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0)
                    != 0
            {
                work.bottom
            } else {
                sh
            };
            let height = match self.kind.as_str() {
                "tray" => grid.1,
                "language" => behavior::popup_height("language", controls::keyboards().len()),
                k => behavior::popup_height(k, 0),
            };
            self.max_height = (bottom - edge - 2 * gap).max(1);
            let h = scale(height).min(self.max_height);
            let (left, top) = if self.kind == "notifications" {
                behavior::position(sw, bottom, w, h, edge, gap, p.notify_position)
            } else {
                ((x - w / 2).clamp(0, sw - w), edge + gap)
            };
            self.bottom = self.kind == "notifications" && p.notify_position >= 2;
            SetWindowPos(hwnd, HWND_TOPMOST, left, top, w, h, SWP_NOACTIVATE);
            host.resize();
            self.started = Some(Instant::now());
            self.revealed = false;
            self.down = false;
            reveal(hwnd, 0., self.bottom, self.kind == "media");
            host.show();
        }
        self.refresh("");
        self.sync(p, tray, skin);
        Ok(())
    }
    pub fn update_media(
        &mut self,
        t: &crate::media::Track,
        p: &Profile,
        tray: &Tray,
        skin: &mut Skin,
    ) {
        if self.kind == "media" {
            if !t.visible() {
                self.hide();
                return;
            }
            self.media = t.model();
            self.data = self.media.clone();
            self.sync(p, tray, skin)
        }
    }
    fn refresh(&mut self, cmd: &str) {
        self.last = Some(Instant::now());
        self.rx = None;
        self.data = match self.kind.as_str() {
            _ if self.device_id().is_some() => Value::Null,
            "clock" => {
                self.agenda.start(json!({"op":"load"}), None);
                Value::Null
            }
            "media" => self.media.clone(),
            "wifi" | "bluetooth" | "notifications" => {
                self.rx = Some(controls::background(self.kind.clone(), cmd));
                Value::Null
            }
            _ => controls::snapshot(&self.kind),
        };
    }
    pub fn refresh_tray(&self, p: &Profile, tray: &Tray, skin: &mut Skin) {
        if self.kind.starts_with("tray") {
            self.sync(p, tray, skin)
        }
    }
    pub fn sync(&self, p: &Profile, tray: &Tray, skin: &mut Skin) {
        if !self.ready || self.kind.is_empty() {
            return;
        }
        if let Some(h) = &self.host {
            let battery = meters::battery();
            let model = if self.kind.starts_with("tray") {
                tray.model(p, skin)
            } else {
                Value::Null
            };
            let data = if self.kind == "clock" {
                self.agenda.data.clone()
            } else if self.device_id().is_some() {
                tray.devices
                    .lookup(&self.kind)
                    .map_or(Value::Null, |d| d.model())
            } else {
                self.data.clone()
            };
            h.apply_theme(p.bar_dark);
            h.update(json!({"taskBusy":self.agenda.busy(),"kind":self.kind,"dark":p.bar_dark,"rgb":p.bar_rgb(),"tray":model,"data":data,"loading":self.rx.is_some(),"battery":battery.map(|v|v.0),"charging":battery.is_some_and(|v|v.1),"position":p.notify_position}))
        }
    }
    fn fit(&self, height: i32) {
        let Some(host) = &self.host else { return };
        let hwnd = host.hwnd();
        unsafe {
            let mut r = RECT::default();
            let h = height.clamp(1, self.max_height.max(1));
            if GetWindowRect(hwnd, &mut r) == 0 || r.bottom - r.top == h {
                return;
            }
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                r.right - r.left,
                h,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
            );
            self.resize();
        }
    }
    pub fn command(&mut self, cmd: &str, p: &Profile, tray: &Tray, skin: &mut Skin) {
        if cmd == "ready" {
            self.ready = true;
            self.sync(p, tray, skin);
            return;
        }
        if self.kind.is_empty() {
            return;
        }
        if let Some(msg) = cmd.strip_prefix("tasks:") {
            if self.kind != "clock" || self.agenda.busy() || msg.len() > 16384 {
                return;
            }
            let Ok(mut request) = serde_json::from_str::<Value>(msg) else {
                return;
            };
            let file = if request["op"] == "connect" {
                let Some(path) = crate::shell::pick_file(
                    self.host.as_ref().unwrap().hwnd(),
                    false,
                    "Google OAuth Desktop\0*.json\0",
                ) else {
                    return;
                };
                request = json!({"op":"load"});
                Some(path.into())
            } else {
                None
            };
            self.agenda.start(request, file);
            self.sync(p, tray, skin);
            return;
        }
        if let Some(size) = cmd.strip_prefix("fit:") {
            if let Some((kind, h)) = size.split_once(':') {
                if kind == self.kind && kind != "notifications" {
                    if let Ok(h) = h.parse::<i32>() {
                        self.fit(h);
                    }
                }
            }
            return;
        }
        match cmd {
            "close" => self.hide(),
            "windows-settings" if self.kind != "tray" => return,
            "quick" if self.kind != "wifi" && self.kind != "bluetooth" => return,
            "refresh" | "allow" => self.refresh(cmd),
            "preferences" if self.kind == "preferences" => {
                self.hide();
                crate::send(crate::Event::Settings)
            }
            "empty-confirmed"
                if self.kind == "trash" && self.data["count"].as_i64().is_some_and(|n| n > 0) =>
            {
                let ok = crate::system_actions::empty(self.host.as_ref().unwrap().hwnd());
                self.refresh("");
                if !ok {
                    self.data["error"] = json!(true);
                }
            }
            "clear-confirmed"
                if self.kind == "notifications"
                    && self.data["list"].as_array().is_some_and(|l| !l.is_empty()) =>
            {
                self.refresh("clear")
            }
            "ask:restart" | "ask:shutdown" | "cancel-power" | "restart-confirmed"
            | "shutdown-confirmed"
                if self.kind == "power" =>
            {
                if let Some(action) = self.power_prompt.input(cmd) {
                    self.hide();
                    crate::system_actions::power(std::ptr::null_mut(), action);
                }
                return;
            }
            "sleep" | "hibernate" if self.kind == "power" => {
                self.hide();
                crate::system_actions::power(std::ptr::null_mut(), cmd)
            }
            _ if self.kind == "battery" && cmd.starts_with("plan:") => {
                self.data = crate::system_actions::plans(Some(&cmd[5..]))
            }
            _ if matches!(self.kind.as_str(), "wifi" | "bluetooth")
                && (matches!(cmd, "radio:on" | "radio:off")
                    || cmd.starts_with("pair:")
                    || cmd.starts_with("join:")) =>
            {
                self.refresh(cmd)
            }
            _ if self.kind == "media" && cmd.starts_with("mix:") => {
                if let Some((pid, level)) = cmd[4..]
                    .split_once(':')
                    .and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u8>().ok()?)))
                {
                    if level <= 100
                        && self.media["mixer"]
                            .as_array()
                            .is_some_and(|rows| rows.iter().any(|r| r[0] == pid))
                    {
                        let _ = crate::mixer::sessions(Some((pid, level)));
                    }
                }
                return;
            }
            "mute" => self.data = controls::audio(cmd).unwrap_or_default(),
            _ if cmd.starts_with("volume:") => {
                let audio = controls::audio(cmd).unwrap_or_default();
                if self.kind == "media" {
                    self.media["level"] = audio["level"].clone();
                    self.data = self.media.clone()
                } else {
                    self.data = audio
                }
                return;
            }
            _ => {
                self.hide();
                controls::invoke(cmd, self.fg)
            }
        }
        self.sync(p, tray, skin);
    }
    pub fn tick(&mut self, p: &Profile, tray: &Tray, skin: &mut Skin, over_bar: bool) -> bool {
        if self.agenda.poll() && self.kind == "clock" {
            self.sync(p, tray, skin)
        }
        let Some(start) = self.started else {
            return false;
        };
        let hwnd = self.host.as_ref().unwrap().hwnd();
        unsafe {
            let pressed = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) < 0;
            let mut point = POINT::default();
            let mut r = RECT::default();
            GetCursorPos(&mut point);
            GetWindowRect(hwnd, &mut r);
            let outside = pressed && !self.down && PtInRect(&r, point) == 0 && !over_bar;
            self.down = pressed;
            if !p.island
                || outside
                || IsWindowVisible(hwnd) == 0
                || escape_pressed()
                || (!over_bar
                    && GetForegroundWindow() != hwnd
                    && self.rx.is_none()
                    && start.elapsed() > Duration::from_millis(350))
            {
                self.hide();
                return false;
            }
        }
        let t = start.elapsed().as_secs_f32() / OPEN_SECONDS;
        if !self.revealed {
            self.revealed = t >= 1.;
            reveal(hwnd, behavior::ease(t), self.bottom, self.kind == "media")
        }
        if let Some(rx) = &self.rx {
            let result = rx.try_recv().ok().or_else(|| {
                self.last
                    .filter(|t| t.elapsed() > Duration::from_secs(35))
                    .map(|_| json!({"unavailable":true}))
            });
            if let Some(data) = result {
                if data["pending"] != true {
                    self.rx = None;
                }
                if data["retry"] == true {
                    self.refresh("")
                } else {
                    self.data = data
                }
                self.sync(p, tray, skin)
            }
        } else if self.kind == "battery"
            && self
                .last
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.refresh("");
            self.sync(p, tray, skin)
        }
        t < 1.
    }
}
fn escape_pressed() -> bool {
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(27) < 0 }
}
fn reveal(hwnd: HWND, progress: f32, bottom: bool, media: bool) {
    unsafe {
        let mut r = RECT::default();
        if GetClientRect(hwnd, &mut r) == 0 || r.right < 1 || r.bottom < 1 {
            return;
        }
        let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd) as i32;
        let (top, end, size) = behavior::flyout_clip(r.bottom, dpi, progress, bottom, media);
        let diameter = size.min(r.right);
        // GDI excludes the lower/right stroke from the rounded region.
        let region = CreateRoundRectRgn(0, top, r.right + 1, end + 1, diameter, diameter);
        if !region.is_null() && SetWindowRgn(hwnd, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::core::w;

    #[test]
    fn native_flyout_region_excludes_corners_after_resize_and_switch() {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                302,
                199,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let region = CreateRectRgn(0, 0, 1, 1);
            assert!(!region.is_null());
            for (w, h, bottom, media) in [
                (302, 199, false, false),
                (400, 396, false, true),
                (248, 259, true, false),
                (302, 199, false, false),
            ] {
                SetWindowPos(hwnd, null_mut(), 0, 0, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                reveal(hwnd, 0.5, bottom, media);
                assert!(GetWindowRgn(hwnd, region) > 0);
                assert_eq!(PtInRegion(region, w / 2, h / 4) != 0, !bottom);
                assert_eq!(PtInRegion(region, w / 2, 3 * h / 4) != 0, bottom);
                reveal(hwnd, 1., bottom, media);
                assert!(GetWindowRgn(hwnd, region) > 0);
                for x in [0, w - 1] {
                    for y in [0, h - 1] {
                        assert_eq!(PtInRegion(region, x, y), 0);
                    }
                }
                assert_ne!(PtInRegion(region, w / 2, h / 2), 0);
            }
            DeleteObject(region);
            DestroyWindow(hwnd);
        }
    }
}
