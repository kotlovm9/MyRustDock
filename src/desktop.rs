use std::{
    io::{self, Read},
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    time::Duration,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
pub const REPOSITION: u32 = WM_APP + 13;
#[derive(Default)]
pub struct Reservation {
    data: Option<APPBARDATA>,
    request: (i32, i32),
}
impl Reservation {
    pub fn release(&mut self) {
        if let Some(mut data) = self.data.take() {
            unsafe {
                SHAppBarMessage(ABM_REMOVE, &mut data);
            }
        }
    }
    pub fn invalidate(&mut self) {
        self.request = (0, 0)
    }
    pub fn apply(&mut self, hwnd: HWND, w: i32, h: i32, enabled: bool) -> RECT {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        if !enabled {
            self.release();
            return rect;
        }
        unsafe {
            if self.data.is_none() {
                let mut d = APPBARDATA {
                    cbSize: size_of::<APPBARDATA>() as u32,
                    hWnd: hwnd,
                    uCallbackMessage: REPOSITION,
                    uEdge: ABE_TOP,
                    ..Default::default()
                };
                if SHAppBarMessage(ABM_NEW, &mut d) == 0 {
                    return rect;
                }
                self.data = Some(d);
                self.invalidate();
            }
            let d = self.data.as_mut().unwrap();
            if self.request != (w, h) {
                d.rc = rect;
                SHAppBarMessage(ABM_QUERYPOS, d);
                rect = d.rc;
                rect.bottom = rect.top + h;
                d.rc = rect;
                SHAppBarMessage(ABM_SETPOS, d);
                self.request = (w, h);
            }
            d.rc
        }
    }
}
impl Drop for Reservation {
    fn drop(&mut self) {
        self.release()
    }
}
#[derive(Default)]
pub struct Taskbar(Option<Child>);
impl Taskbar {
    pub fn update(&mut self, hide: bool) -> io::Result<()> {
        if !hide {
            self.stop()
        } else if self.0.is_none() {
            self.0 = Some(
                Command::new(std::env::current_exe()?)
                    .arg("--taskbar-guard")
                    .stdin(Stdio::piped())
                    .spawn()?,
            );
        }
        Ok(())
    }
    fn stop(&mut self) {
        if let Some(mut child) = self.0.take() {
            drop(child.stdin.take());
            let _ = child.wait();
        }
    }
}
impl Drop for Taskbar {
    fn drop(&mut self) {
        self.stop()
    }
}
fn bars() -> Vec<HWND> {
    let mut out = Vec::new();
    unsafe {
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut prev = null_mut();
            loop {
                prev = FindWindowExW(null_mut(), prev, class, null());
                if prev.is_null() {
                    break;
                }
                out.push(prev);
            }
        }
    }
    out
}
// Only the parent owns the write end. EOF also signals an abnormal exit.
pub fn guard() {
    let done = std::thread::spawn(|| {
        let _ = io::stdin().read(&mut [0]);
    });
    let mut hidden = Vec::new();
    unsafe {
        while !done.is_finished() {
            for hwnd in bars() {
                if IsWindowVisible(hwnd) != 0 {
                    if !hidden.contains(&hwnd) {
                        hidden.push(hwnd)
                    }
                    ShowWindowAsync(hwnd, SW_HIDE);
                }
            }
            std::thread::sleep(Duration::from_millis(75));
        }
        for hwnd in bars() {
            if hidden.contains(&hwnd) {
                ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }
}
// A tiler can reorder or demote a layered window without changing its geometry.
pub fn keep_above(hwnd: HWND) {
    unsafe {
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
            return;
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r) == 0 {
            return;
        }
        let mut raise = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0;
        let mut other = hwnd;
        for _ in 0..64 {
            if raise {
                break;
            }
            other = GetWindow(other, GW_HWNDPREV);
            if other.is_null() {
                break;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(other, &mut pid);
            if pid == windows_sys::Win32::System::Threading::GetCurrentProcessId()
                || IsWindowVisible(other) == 0
                || IsIconic(other) != 0
            {
                continue;
            }
            let mut box_ = RECT::default();
            if GetWindowRect(other, &mut box_) == 0
                || box_.left >= r.right
                || box_.right <= r.left
                || box_.bottom <= r.top
                || box_.top >= r.bottom
            {
                continue;
            }
            let mut name = [0u16; 96];
            let n = GetClassNameW(other, name.as_mut_ptr(), 96);
            if matches!(
                String::from_utf16_lossy(&name[..n as usize]).as_str(),
                "#32768"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "TopLevelWindowForOverflowXamlIsland"
                    | "NotifyIconOverflowWindow"
                    | "tooltips_class32"
            ) {
                continue;
            }
            let ex = GetWindowLongW(other, GWL_EXSTYLE) as u32;
            raise = ex & WS_EX_TRANSPARENT == 0
                && (ex & WS_EX_TOOLWINDOW == 0 || other == GetForegroundWindow());
        }
        if raise {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
            );
        }
    }
}
pub fn fullscreen() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == GetDesktopWindow() || fg == GetShellWindow() || IsIconic(fg) != 0 {
            return false;
        }
        let mut class = [0; 128];
        let n = GetClassNameW(fg, class.as_mut_ptr(), 128);
        if matches!(
            String::from_utf16_lossy(&class[..n as usize]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
        let mut r = RECT::default();
        if GetClientRect(fg, &mut r) == 0 {
            return false;
        }
        let mut origin = POINT::default();
        windows_sys::Win32::Graphics::Gdi::ClientToScreen(fg, &mut origin);
        crate::behavior::covers_screen(
            [origin.x, origin.y, r.right, r.bottom],
            [GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)],
        )
    }
}
