#![windows_subsystem = "windows"]
mod app;
mod backup;
mod battery;
mod behavior;
mod controls;
mod desktop;
mod devices;
mod effects;
mod hide;
mod icons;
mod island;
mod layout;
mod media;
mod menu;
mod meters;
mod mixer;
mod motion;
mod panels;
mod popup;
mod preview;
mod profile;
#[cfg(test)]
mod render_tests;
mod settings;
mod shell;
mod skin;
mod startup;
mod surface;
mod system_actions;
mod tasks;
mod tasks_win;
mod tray;
mod tray_bridge;
mod tray_packet;
mod tray_probe;
mod tray_protocol;
mod wireless;

use std::{
    cell::RefCell,
    collections::VecDeque,
    io,
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};
enum Event {
    BarClick(i32),
    MoveDevice(u64, String, bool),
    BarMenu(i32),
    Native(u64),
    TrayRegistration(tray_packet::Registration),

    BarDown(i32),
    BarUp(i32, i32),
    Panel(String, i32, i32),
    Tray(String),
    Reposition(bool),
    Rescan,
    Settings,
    Resize,
    Setting(String),
    Fly(String),
    Exit,
    Screen,
    Menu(POINT),
    Drop(Vec<String>),
    Down,
    Up,
    Middle,
    Cancel,
    SelectPreview(i32, i32),
}
thread_local! {static QUEUE:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};}

fn send(event: Event) {
    QUEUE.with(|q| q.borrow_mut().push_back(event));
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            if let Some(item) = tray_bridge::receive(wp, lp) {
                send(Event::TrayRegistration(item));
                return 1;
            }
        }
        WM_APP => send(Event::Settings),
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            send(Event::Down);
        }
        WM_LBUTTONUP => {
            send(Event::Up);
            ReleaseCapture();
        }
        WM_CAPTURECHANGED => send(Event::Cancel),
        WM_MBUTTONUP => send(Event::Middle),
        WM_RBUTTONUP => {
            let mut pt = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
            send(Event::Menu(pt));
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => send(Event::Screen),
        WM_DROPFILES => {
            let handle = wp as HDROP;
            let mut paths = Vec::new();
            for i in 0..DragQueryFileW(handle, u32::MAX, null_mut(), 0).min(64) {
                let n = DragQueryFileW(handle, i, null_mut(), 0);
                let mut buf = vec![0; n as usize + 1];
                if DragQueryFileW(handle, i, buf.as_mut_ptr(), n + 1) > 0 {
                    paths.push(String::from_utf16_lossy(&buf[..n as usize]));
                }
            }
            DragFinish(handle);
            send(Event::Drop(paths));
        }
        WM_CLOSE => send(Event::Exit),
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
fn run() -> io::Result<()> {
    let probe = std::env::args().nth(1).as_deref() == Some("--tray-test");
    let ui_test = std::env::args().any(|a| a == "--settings-test");
    let smoke = ui_test || std::env::args().any(|a| a == "--smoke");
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        if std::env::args().any(|a| a == "--autostart") {
            for _ in 0..60 {
                if !FindWindowW(w!("Shell_TrayWnd"), null()).is_null() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
        let class = if smoke {
            w!("QuayDock.Test.3")
        } else {
            w!("QuayDock.Bottom.3")
        };
        if !smoke {
            let mutex = windows_sys::Win32::System::Threading::CreateMutexW(
                null(),
                0,
                w!("Local\\QuayDock.SingleInstance.5"),
            );
            let busy = !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS;
            if probe && (busy || !FindWindowW(class, null()).is_null()) {
                return Err(io::Error::other(
                    "Завершите MyRustDock через меню нижнего дока и повторите проверку.",
                ));
            }
            for i in 0..=20 {
                let other = FindWindowW(class, null());
                if !other.is_null() {
                    if std::env::args().any(|a| a == "--settings") {
                        PostMessageW(other, WM_APP, 0, 0);
                    }
                    return Ok(());
                }
                if !busy {
                    break;
                }
                if i == 20 {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class,
            w!("MyRustDock"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        if probe {
            let result = tray_probe::run(hwnd);
            DestroyWindow(hwnd);
            CoUninitialize();
            if result.is_ok() {
                shell::message(null_mut(), "Проверка пройдена. Тестовый значок получил команду меню с правильным номером и координатами. Сторонние программы не проверялись.");
            }
            return result;
        }
        let mut dock = app::Dock::new(
            hwnd,
            if smoke {
                profile::Profile {
                    island: false,
                    ..Default::default()
                }
            } else {
                profile::Profile::load()
            },
        )?;
        let _hooks = (!smoke).then(effects::Hooks::install);
        DragAcceptFiles(hwnd, 1);
        dock.tick()?;
        if !smoke && !dock.suspended {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        if ui_test || std::env::args().any(|a| a == "--settings") {
            send(Event::Settings);
        }
        let start = Instant::now();
        let mut timer = hide::FrameTimer::default();
        'pump: loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    break 'pump;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let menu_pending =
                QUEUE.with(|q| q.borrow().iter().any(|e| matches!(e, Event::Menu(_))));
            let delay = if menu_pending { 0 } else { dock.tick()? };
            while let Some(ev) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
                if !dock.handle(ev)? {
                    break 'pump;
                }
            }
            if ui_test && dock.ui_ready {
                break;
            }
            if ui_test && start.elapsed().as_secs() >= 15 {
                return Err(io::Error::other("Settings timeout"));
            }
            if smoke && !ui_test && start.elapsed().as_millis() > 850 {
                break;
            }
            if dock.transitioning() && windows_sys::Win32::Graphics::Dwm::DwmFlush() >= 0 {
                continue;
            }
            timer.active(delay <= 8);
            MsgWaitForMultipleObjectsEx(0, null(), delay, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
        drop(dock);
        DestroyWindow(hwnd);
        CoUninitialize();
        Ok(())
    }
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--taskbar-guard") {
        desktop::guard();
        return;
    }
    if let Err(e) = run() {
        if !std::env::args().any(|a| a == "--smoke" || a == "--settings-test") {
            shell::message(null_mut(), &format!("Ошибка MyRustDock. {e}"));
        } else {
            let _ = std::fs::write("test-error.txt", e.to_string());
        }
        std::process::exit(1)
    }
}
