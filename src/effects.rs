use crate::{
    popup::Thumbnail,
    profile::{Entry, Profile},
    shell::Window,
    surface::Surface,
};
use std::{
    collections::BTreeMap,
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Dwm::*,
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Open,
    Minimize,
    Restore,
    Close,
}
fn transition(old: Option<bool>, new: Option<bool>) -> Option<Kind> {
    match (old, new) {
        (None, Some(false)) => Some(Kind::Open),
        (Some(false), Some(true)) => Some(Kind::Minimize),
        (Some(true), Some(false)) => Some(Kind::Restore),
        (Some(false), None) => Some(Kind::Close),
        _ => None,
    }
}
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn dock_frame(kind: Kind, r: RECT, at: POINT, t: f32, genie: bool) -> (RECT, u8) {
    let phase = if kind == Kind::Restore { 1. - t } else { t };
    let [left, top, right, bottom] = crate::behavior::flight(
        [r.left, r.top, r.right, r.bottom],
        [at.x, at.y],
        phase,
        genie,
    );
    (
        RECT {
            left,
            top,
            right,
            bottom,
        },
        (255. * (1. - smooth((phase - 0.77) / 0.23))) as u8,
    )
}
fn frame(kind: Kind, full: RECT, t: f32) -> (RECT, u8) {
    let k = crate::behavior::ease(t);
    let exiting = matches!(kind, Kind::Close | Kind::Minimize);
    let amount = if exiting { k } else { 1. - k };
    let x = ((full.right - full.left) as f32 * 0.04 * amount).round() as i32;
    let y = ((full.bottom - full.top) as f32 * 0.04 * amount).round() as i32;
    let alpha = if exiting {
        235. * (1. - k)
    } else {
        180. * smooth(t * 5.) * (1. - k)
    };
    (
        RECT {
            left: full.left + x,
            top: full.top + y,
            right: full.right - x,
            bottom: full.bottom - y,
        },
        alpha as u8,
    )
}
struct State {
    bounds: RECT,
    minimized: bool,
    anchor: POINT,
    item: Entry,
}
#[derive(Default)]
pub struct Effects {
    previous: BTreeMap<usize, State>,
    initialized: bool,
    current: Option<Animation>,
    restore: Option<(HWND, u32)>,
    quiet: Vec<NativeTransition>,
    closing: BTreeMap<usize, (u32, Instant)>,
    recently_closed: BTreeMap<usize, Instant>,
}
impl Effects {
    pub fn dock_click(&mut self, hwnd: HWND, anchor: POINT, p: &Profile) -> bool {
        if !p.minimizing {
            return false;
        }
        let restore = unsafe { IsIconic(hwnd) != 0 };
        if !restore && unsafe { GetForegroundWindow() != hwnd } {
            return false;
        }
        let Some(state) = self.previous.get_mut(&(hwnd as usize)) else {
            return false;
        };
        if !restore {
            unsafe {
                GetWindowRect(hwnd, &mut state.bounds);
            }
        }
        if state.bounds.right - state.bounds.left < 100
            || state.bounds.bottom - state.bounds.top < 70
        {
            return false;
        }
        state.anchor = anchor;
        let kind = if restore {
            Kind::Restore
        } else {
            Kind::Minimize
        };
        let Some(mut a) = Animation::new(hwnd, state, kind, p) else {
            return false;
        };
        if a.thumbnail.is_none() || !a.draw() {
            return false;
        }
        self.restore = None;
        if restore {
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut pid);
            }
            self.restore = Some((hwnd, pid));
        } else {
            if let Some(token) = NativeTransition::quiet(hwnd) {
                self.quiet.push(token)
            }
            unsafe {
                ShowWindowAsync(hwnd, SW_MINIMIZE);
            }
            state.minimized = true;
        }
        self.current = Some(a);
        true
    }
    fn finish_restore(&mut self) {
        if let Some((hwnd, pid)) = self.restore.take() {
            let mut actual = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut actual);
            }
            if actual == 0 || actual != pid {
                return;
            }
            if let Some(token) = NativeTransition::quiet(hwnd) {
                self.quiet.push(token)
            }
            crate::shell::activate(hwnd, false);
            if let Some(state) = self.previous.get_mut(&(hwnd as usize)) {
                state.minimized = false
            }
        }
    }
    pub fn request_close(&mut self, hwnd: HWND, p: &Profile) {
        let id = hwnd as usize;
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if pid == 0 || self.closing.contains_key(&id) {
            return;
        }
        let now = Instant::now();
        if let Some(state) = self.previous.get(&id).filter(|s| p.closing && !s.minimized) {
            if let Some(a) = Animation::new(hwnd, state, Kind::Close, p) {
                self.restore = None;
                self.current = Some(a);
                self.closing
                    .insert(id, (pid, now + std::time::Duration::from_millis(155)));
                return;
            }
        }
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
    fn finish_closes(&mut self) {
        let now = Instant::now();
        self.recently_closed.retain(|_, until| *until > now);
        self.closing.retain(|&id, &mut (pid, until)| {
            if now < until {
                return true;
            }
            let hwnd = id as HWND;
            let mut current = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut current);
                if pid == current && PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0 {
                    self.recently_closed
                        .insert(id, now + std::time::Duration::from_secs(1));
                }
            }
            false
        });
    }
    pub fn scan(
        &mut self,
        groups: &BTreeMap<String, Vec<Window>>,
        icons: &BTreeMap<&str, (&Entry, POINT)>,
        p: &Profile,
    ) {
        let mut next = BTreeMap::new();
        for (key, list) in groups {
            let Some(&(item, anchor)) = icons.get(key.as_str()) else {
                continue;
            };
            for win in list {
                let id = win.hwnd as usize;
                let minimized = unsafe { IsIconic(win.hwnd) != 0 };
                let mut bounds = RECT::default();
                if minimized {
                    if let Some(old) = self.previous.get(&id) {
                        bounds = old.bounds;
                    }
                } else if unsafe { GetWindowRect(win.hwnd, &mut bounds) } == 0 {
                    continue;
                }
                next.insert(
                    id,
                    State {
                        bounds,
                        minimized,
                        anchor,
                        item: item.clone(),
                    },
                );
            }
        }
        if self.initialized {
            let animate = |id: &usize, state: &State| {
                let old = self.previous.get(id);
                let new = next.get(id);
                let kind = transition(old.map(|s| s.minimized), new.map(|s| s.minimized))?;
                let enabled = match kind {
                    Kind::Open => p.opening,
                    Kind::Close => {
                        p.closing
                            && !self.recently_closed.contains_key(id)
                            && !self.closing.contains_key(id)
                    }
                    _ => p.minimizing,
                };

                let b = state.bounds;
                if !enabled || b.right - b.left < 100 || b.bottom - b.top < 70 {
                    return None;
                }
                Animation::new(
                    if kind == Kind::Close {
                        null_mut()
                    } else {
                        *id as HWND
                    },
                    state,
                    kind,
                    p,
                )
            };
            if let Some(a) = next
                .iter()
                .chain(self.previous.iter().filter(|(k, _)| !next.contains_key(*k)))
                .find_map(|(id, state)| animate(id, state))
            {
                self.current = Some(a);
            }
        }
        self.previous = next;
        self.initialized = true;
    }
    pub fn reset(&mut self) {
        self.restore = None;
        self.initialized = false;
        self.current = None
    }
    pub fn active(&self) -> bool {
        self.current.is_some()
    }
    pub fn tick(&mut self) -> bool {
        self.quiet.retain(NativeTransition::pending);
        self.finish_closes();
        if self.current.as_mut().is_some_and(Animation::draw) {
            return true;
        }
        self.finish_restore();
        self.current = None;
        !self.closing.is_empty()
    }
}
struct Animation {
    hwnd: HWND,
    thumbnail: Option<Thumbnail>,
    genie: bool,
    duration: f32,
    icon: Option<image::RgbaImage>,
    kind: Kind,
    full: RECT,
    anchor: POINT,
    start: Instant,
}
impl Drop for Animation {
    fn drop(&mut self) {
        self.thumbnail.take();
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
impl Animation {
    fn new(src: HWND, state: &State, kind: Kind, p: &Profile) -> Option<Self> {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                120,
                80,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let mut id = 0;
            let thumbnail = if !src.is_null() && DwmRegisterThumbnail(hwnd, src, &mut id) >= 0 {
                Some(Thumbnail(id))
            } else {
                None
            };
            let icon = thumbnail.is_none().then(|| crate::skin::icon(&state.item));
            Some(Self {
                hwnd,
                thumbnail,
                genie: p.genie,
                icon,
                duration: if kind == Kind::Close {
                    0.18
                } else if kind == Kind::Open {
                    (p.genie_ms as f32 / 1000.).min(0.36)
                } else {
                    p.genie_ms as f32 / 1000.
                },
                kind,
                full: state.bounds,
                anchor: state.anchor,
                start: Instant::now(),
            })
        }
    }
    fn draw(&mut self) -> bool {
        let t = self.start.elapsed().as_secs_f32() / self.duration;
        if t >= 1. {
            return false;
        }
        let (r, alpha) = if matches!(self.kind, Kind::Minimize | Kind::Restore) {
            dock_frame(self.kind, self.full, self.anchor, t, self.genie)
        } else {
            frame(self.kind, self.full, t)
        };
        if let Some(icon) = &self.icon {
            let side = if self.kind == Kind::Close {
                (88. - smooth(t) * 15.) as i32
            } else {
                ((r.right - r.left).min(r.bottom - r.top) as f32 * 0.42).clamp(28., 100.) as i32
            };
            let Ok(mut canvas) = Surface::new(side, side) else {
                return false;
            };
            let img = image::imageops::resize(
                icon,
                side as u32,
                side as u32,
                image::imageops::FilterType::CatmullRom,
            );
            if canvas
                .show(
                    self.hwnd,
                    (r.left + r.right - side) / 2,
                    (r.top + r.bottom - side) / 2,
                    &img,
                    side,
                    alpha,
                )
                .is_err()
            {
                return false;
            }
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            return true;
        }
        let Some(src) = &self.thumbnail else {
            return false;
        };
        let (x, y, width, height) = (r.left, r.top, r.right - r.left, r.bottom - r.top);
        unsafe {
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                },
                opacity: 255,
                fVisible: 1,
                ..Default::default()
            };
            if DwmUpdateThumbnailProperties(src.0, &props) < 0 {
                return false;
            }
            SetLayeredWindowAttributes(self.hwnd, 0, alpha, LWA_ALPHA);
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                width,
                height,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            ) != 0
        }
    }
}
pub struct Hooks(Vec<HWINEVENTHOOK>);
impl Hooks {
    pub fn install() -> Self {
        unsafe extern "system" fn notify(
            _: HWINEVENTHOOK,
            event: u32,
            hwnd: HWND,
            obj: i32,
            child: i32,
            _: u32,
            _: u32,
        ) {
            if !hwnd.is_null()
                && obj == 0
                && child == 0
                && (event == EVENT_OBJECT_DESTROY || GetAncestor(hwnd, GA_ROOT) == hwnd)
            {
                crate::send(crate::Event::Rescan);
            }
        }
        Self(
            [
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            ]
            .into_iter()
            .map(|(a, b)| unsafe {
                SetWinEventHook(
                    a,
                    b,
                    null_mut(),
                    Some(notify),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            })
            .filter(|h| !h.is_null())
            .collect(),
        )
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        for &h in &self.0 {
            unsafe {
                UnhookWinEvent(h);
            }
        }
    }
}

pub struct NativeTransition {
    window: HWND,
    pid: u32,
    until: Instant,
}
impl NativeTransition {
    pub fn quiet(window: HWND) -> Option<Self> {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            let attr = DWMWA_TRANSITIONS_FORCEDISABLED as u32;
            let mut previous = 0i32;
            if pid == 0
                || DwmGetWindowAttribute(window, attr, (&mut previous as *mut i32).cast(), 4) < 0
                || previous != 0
            {
                return None;
            }
            if DwmSetWindowAttribute(window, attr, (&1i32 as *const i32).cast(), 4) < 0 {
                return None;
            }
            Some(Self {
                window,
                pid,
                until: Instant::now() + std::time::Duration::from_millis(450),
            })
        }
    }
    pub fn pending(&self) -> bool {
        Instant::now() < self.until
    }
}
impl Drop for NativeTransition {
    fn drop(&mut self) {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(self.window, &mut pid);
            if self.pid == pid {
                DwmSetWindowAttribute(
                    self.window,
                    DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                    (&0i32 as *const i32).cast(),
                    4,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_close_uses_live_window_before_destruction() {
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("QuayDock test"),
                WS_POPUP,
                0,
                0,
                500,
                300,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!window.is_null());
            let state = State {
                bounds: RECT {
                    left: 0,
                    top: 0,
                    right: 500,
                    bottom: 300,
                },
                anchor: POINT { x: 250, y: 900 },
                minimized: false,
                item: Entry::custom("test.exe"),
            };
            let closing = Animation::new(window, &state, Kind::Close, &Profile::default()).unwrap();
            let count = usize::from(closing.thumbnail.is_some());
            let genie = Animation::new(
                window,
                &state,
                Kind::Minimize,
                &Profile {
                    genie: true,
                    ..Default::default()
                },
            )
            .unwrap();
            let n = usize::from(genie.thumbnail.is_some());
            drop(closing);
            drop(genie);
            DestroyWindow(window);
            assert_eq!(count, 1);
            assert_eq!(n, 1);
        }
    }
    #[test]
    fn animated_only_on_real_state_changes() {
        use Kind::*;
        assert_eq!(transition(None, Some(false)), Some(Open));
        assert_eq!(transition(Some(false), Some(true)), Some(Minimize));
        assert_eq!(transition(Some(true), Some(false)), Some(Restore));
        assert_eq!(transition(Some(false), None), Some(Close));
        assert_eq!(transition(Some(false), Some(false)), None);
        assert_eq!(transition(Some(true), None), None);
    }
    #[test]
    fn minimize_and_restore_share_endpoints() {
        let full = RECT {
            left: 100,
            top: 50,
            right: 900,
            bottom: 750,
        };
        let (a, _) = dock_frame(Kind::Minimize, full, POINT { x: 971, y: 1016 }, 1., false);
        let (b, _) = dock_frame(Kind::Restore, full, POINT { x: 971, y: 1016 }, 0., false);
        assert_eq!(
            (a.left, a.top, a.right, a.bottom),
            (b.left, b.top, b.right, b.bottom)
        );
        assert_eq!(a.left + a.right, 1942);
        assert_eq!(a.top + a.bottom, 2032);
        assert_eq!(frame(Kind::Open, full, 1.).0.right, 900);
    }
}
