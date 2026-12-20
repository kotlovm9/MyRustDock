// Observe only Shell_TrayWnd registrations on one thread. Never hook input.
mod tray_decode;
mod tray_packet;
use std::ptr::{null, null_mut};
use tray_packet::{Registration, TAG};
use windows_sys::{
    core::w,
    Win32::{Foundation::*, System::DataExchange::COPYDATASTRUCT, UI::WindowsAndMessaging::*},
};

unsafe fn observe(call: &CWPSTRUCT) {
    if call.message != WM_COPYDATA || call.lParam == 0 {
        return;
    }
    let data = &*(call.lParam as *const COPYDATASTRUCT);
    if data.dwData != 1 || data.lpData.is_null() || !(32..=4096).contains(&data.cbData) {
        return;
    }
    if call.hwnd != FindWindowW(w!("Shell_TrayWnd"), null()) {
        return;
    }
    let bytes = std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize);
    let Some(mut item) = tray_decode::decode(bytes) else {
        return;
    };
    if item.operation == 1 && item.callback == 0 {
        return;
    }
    let dock = FindWindowW(w!("QuayDock.Bottom.3"), null());
    if dock.is_null() {
        return;
    }
    let packet = COPYDATASTRUCT {
        dwData: TAG,
        cbData: size_of::<Registration>() as u32,
        lpData: (&mut item as *mut Registration).cast(),
    };
    SendMessageTimeoutW(
        dock,
        WM_COPYDATA,
        call.hwnd as usize,
        (&packet as *const COPYDATASTRUCT) as isize,
        SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
        12,
        null_mut(),
    );
}

/// # Safety
/// Installed only as a WH_CALLWNDPROC hook. Windows supplies a CWPSTRUCT
/// valid for the duration of this call. No data is retained or changed.
#[no_mangle]
pub unsafe extern "system" fn quay_tray_notify(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp != 0 {
        observe(&*(lp as *const CWPSTRUCT))
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}
