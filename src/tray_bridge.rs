use crate::{
    tray_packet::{Registration, TAG},
    tray_protocol::{Identity, MenuStyle, Routes},
};
use std::{
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    core::{s, w},
    Win32::{
        Foundation::*,
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::*},
        UI::WindowsAndMessaging::*,
    },
};

pub fn pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    if !hwnd.is_null() {
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
    }
    pid
}
pub unsafe fn receive(sender: WPARAM, lp: LPARAM) -> Option<Registration> {
    if lp == 0 || sender == 0 || sender as HWND != FindWindowW(w!("Shell_TrayWnd"), null()) {
        return None;
    }
    let packet = &*(lp as *const COPYDATASTRUCT);
    if packet.dwData != TAG
        || packet.cbData as usize != size_of::<Registration>()
        || packet.lpData.is_null()
    {
        return None;
    }
    Some(packet.lpData.cast::<Registration>().read_unaligned())
}
struct Observer {
    hook: HHOOK,
    library: HMODULE,
    taskbar: HWND,
    thread: u32,
}
impl Drop for Observer {
    fn drop(&mut self) {
        unsafe {
            UnhookWindowsHookEx(self.hook);
            FreeLibrary(self.library);
        }
    }
}
impl Observer {
    unsafe fn attach(taskbar: HWND, thread: u32) -> Option<Self> {
        use std::os::windows::ffi::OsStrExt;
        if thread == 0 || taskbar.is_null() || pid(taskbar) != pid(GetShellWindow()) {
            return None;
        }
        let path = std::env::current_exe()
            .ok()?
            .with_file_name("quay_tray.dll");
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let library = LoadLibraryExW(
            wide.as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        );
        if library.is_null() {
            return None;
        }
        let func = GetProcAddress(library, s!("quay_tray_notify"));
        if func.is_some() {
            let proc = std::mem::transmute::<FARPROC, HOOKPROC>(func);
            let hook = SetWindowsHookExW(WH_CALLWNDPROC, proc, library, thread);
            if !hook.is_null() {
                return Some(Self {
                    hook,
                    library,
                    taskbar,
                    thread,
                });
            }
        }
        FreeLibrary(library);
        None
    }
}
#[derive(Default)]
pub struct Bridge {
    observer: Option<Observer>,
    routes: Routes,
    next: Option<Instant>,
}
impl Bridge {
    pub fn maintain(&mut self, now: Instant) -> bool {
        if self.next.is_some_and(|t| t > now) {
            return false;
        }
        self.next = Some(now + Duration::from_secs(3));
        self.routes.prune(|r| pid(r.owner as HWND) == r.pid);
        unsafe {
            let taskbar = FindWindowW(w!("Shell_TrayWnd"), null());
            let thread = GetWindowThreadProcessId(taskbar, null_mut());
            if self
                .observer
                .as_ref()
                .is_some_and(|o| o.taskbar == taskbar && o.thread == thread)
            {
                return false;
            }
            self.observer = None;
            self.routes = Routes::default();
            self.observer = Observer::attach(taskbar, thread);
            self.observer.is_some()
        }
    }
    pub fn record(&mut self, m: Registration) {
        if self.observer.is_none() {
            return;
        }
        let owner = m.owner as i32 as isize as HWND;
        let process = pid(owner);
        if !owner.is_null() && process == 0 && m.operation != 2 {
            return;
        }
        self.routes.record(m, process)
    }
    pub fn registered(&self, id: Identity) -> bool {
        self.routes
            .candidate(id)
            .is_some_and(|r| pid(r.owner as HWND) == r.pid)
    }
    pub fn deliver(&self, id: Identity, path: &str, point: POINT, style: MenuStyle) -> bool {
        let Some(candidate) = self.routes.candidate(id) else {
            return false;
        };
        let hwnd = candidate.owner as HWND;
        let Some(route) = self.routes.lookup(id, pid(hwnd)) else {
            return false;
        };
        if !crate::tray::process_path(route.pid).is_some_and(|p| p.eq_ignore_ascii_case(path)) {
            return false;
        }
        unsafe {
            AllowSetForegroundWindow(route.pid);
            let mut posted = false;
            let mut class = [0u16; 64];
            let n = windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW(
                hwnd,
                class.as_mut_ptr(),
                class.len() as i32,
            );
            let awt = style == MenuStyle::Incy
                && class[..n.max(0) as usize]
                    .iter()
                    .copied()
                    .eq("SunAwtTrayIcon".encode_utf16());
            let version = if awt { Some(3) } else { route.version };
            for (wp, lp) in style.events(route.uid, version, point.x, point.y) {
                posted |= PostMessageW(hwnd, route.callback, wp, lp) != 0;
            }
            posted
        }
    }
    pub fn ready(&self) -> bool {
        self.observer.is_some()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incy_java_owner_receives_the_two_mouse_events_before_the_context_request() {
        unsafe {
            let module = GetModuleHandleW(null());
            let class = w!("SunAwtTrayIcon");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: module,
                lpszClassName: class,
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&wc), 0);
            let owner = CreateWindowExW(
                0,
                class,
                w!("QuayDock local test"),
                0,
                0,
                0,
                1,
                1,
                HWND_MESSAGE,
                null_mut(),
                module,
                null(),
            );
            assert!(!owner.is_null());
            let mut bridge = Bridge::default();
            let callback = WM_APP + 47;
            let process = std::process::id();
            bridge.routes.record(
                Registration {
                    operation: 0,
                    owner: owner as u32,
                    uid: 1,
                    callback,
                    ..Default::default()
                },
                process,
            );
            let path = crate::tray::process_path(process).unwrap();
            let sent = bridge.deliver(
                (owner as usize, 1, 0),
                &path,
                POINT { x: 12, y: 14 },
                MenuStyle::Incy,
            );
            let mut msg = MSG::default();
            let mut events = vec![];
            while PeekMessageW(&mut msg, owner, callback, callback, PM_REMOVE) != 0 {
                events.push((msg.wParam, msg.lParam));
            }
            DestroyWindow(owner);
            UnregisterClassW(class, module);
            assert!(sent);
            assert_eq!(
                events,
                [
                    (1, WM_RBUTTONDOWN as isize),
                    (1, WM_RBUTTONUP as isize),
                    (1, WM_CONTEXTMENU as isize)
                ]
            );
        }
    }
}
