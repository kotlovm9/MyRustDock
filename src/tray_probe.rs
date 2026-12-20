// Interactive Windows smoke test. Use a hidden icon owned by our own test
// window so that no third-party application's menu is opened.
use crate::{tray_bridge::Bridge, Event, QUEUE};
use std::{
    io,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

const UID: u32 = 37;
const CALLBACK: u32 = WM_APP + 51;

fn icon(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: UID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_STATE,
        uCallbackMessage: CALLBACK,
        hIcon: unsafe { LoadIconW(null_mut(), IDI_APPLICATION) },
        dwState: NIS_HIDDEN,
        dwStateMask: NIS_HIDDEN,
        Anonymous: NOTIFYICONDATAW_0 {
            uVersion: NOTIFYICON_VERSION_4,
        },
        ..Default::default()
    }
}
unsafe fn register(window: usize) -> bool {
    let data = icon(window as HWND);
    Shell_NotifyIconW(NIM_ADD, &data) != 0 && Shell_NotifyIconW(NIM_SETVERSION, &data) != 0
}
unsafe fn pump(hwnd: HWND, bridge: &mut Bridge) -> bool {
    let mut msg = MSG::default();
    let mut context = false;
    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
        if msg.hwnd == hwnd && msg.message == CALLBACK {
            context |=
                msg.lParam as u32 == (UID << 16 | WM_CONTEXTMENU) && msg.wParam == 0x00200010;
        } else {
            DispatchMessageW(&msg);
        }
    }
    QUEUE.with(|q| {
        for event in q.borrow_mut().drain(..) {
            if let Event::TrayRegistration(m) = event {
                if m.owner == hwnd as u32 && m.uid == UID {
                    bridge.record(m)
                }
            }
        }
    });
    context
}
pub unsafe fn run(hwnd: HWND) -> io::Result<()> {
    let mut bridge = Bridge::default();
    let start = Instant::now();
    if !bridge.maintain(start) {
        return Err(io::Error::other("T1. Не удалось подключить quay_tray.dll к панели Проводника. Проверьте комплектность папки и запуск от обычного пользователя."));
    }
    let path = crate::tray::process_path(std::process::id())
        .ok_or_else(|| io::Error::other("T2. Не удалось определить путь к MyRustDock."))?;
    let window = hwnd as usize;
    let worker = std::thread::spawn(move || register(window));
    while !worker.is_finished() {
        if start.elapsed() > Duration::from_secs(8) {
            return Err(io::Error::other(
                "T6. Проводник не завершил регистрацию за 8 секунд.",
            ));
        }
        pump(hwnd, &mut bridge);
        MsgWaitForMultipleObjectsEx(0, std::ptr::null(), 15, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
    let registered = worker.join().unwrap_or(false);
    pump(hwnd, &mut bridge);
    let id = (window, UID, 0);
    let sent = registered
        && bridge.deliver(
            id,
            &path,
            POINT { x: 16, y: 32 },
            crate::tray_protocol::MenuStyle::Original,
        );
    let received = sent && pump(hwnd, &mut bridge);
    drop(bridge);
    Shell_NotifyIconW(NIM_DELETE, &icon(hwnd));
    let reason = if !registered {
        "T3. Проводник не зарегистрировал тестовый значок."
    } else if !sent {
        "T4. Значок зарегистрирован, но MyRustDock не смог передать ему событие."
    } else if !received {
        "T5. Нет ожидаемого ответа с номером значка и координатами."
    } else {
        return Ok(());
    };
    Err(io::Error::other(reason))
}
