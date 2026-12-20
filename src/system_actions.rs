use crate::shell;
use serde_json::{json, Value};
use std::ptr::{null, null_mut};
use windows_sys::{
    core::GUID,
    Win32::{Foundation::*, System::Power::*, UI::Shell::*},
};
fn id(g: GUID) -> String {
    format!(
        "{:08x}{:04x}{:04x}{:016x}",
        g.data1,
        g.data2,
        g.data3,
        u64::from_be_bytes(g.data4)
    )
}
pub fn plans(select: Option<&str>) -> Value {
    let mut plans = Vec::new();
    let mut error = false;
    unsafe {
        let mut ptr = null_mut();
        let mut current = if PowerGetActiveScheme(null_mut(), &mut ptr) == 0 && !ptr.is_null() {
            let key = id(*ptr);
            LocalFree(ptr.cast());
            key
        } else {
            String::new()
        };
        for i in 0..128 {
            let mut g = GUID::from_u128(0);
            let mut len = 16;
            if PowerEnumerate(
                null_mut(),
                null(),
                null(),
                ACCESS_SCHEME,
                i,
                (&mut g as *mut GUID).cast(),
                &mut len,
            ) != 0
            {
                break;
            }
            let mut name = [0u16; 512];
            len = 1024;
            if PowerReadFriendlyName(
                null_mut(),
                &g,
                null(),
                null(),
                name.as_mut_ptr().cast(),
                &mut len,
            ) != 0
            {
                continue;
            }
            let key = id(g);
            if select == Some(&key) {
                if PowerSetActiveScheme(null_mut(), &g) == 0 {
                    current = key.clone()
                } else {
                    error = true
                }
            }
            plans.push((
                key,
                String::from_utf16_lossy(&name[..name.iter().position(|&n| n == 0).unwrap_or(512)]),
            ))
        }
        json!({"plans":plans.into_iter().map(|(k,n)|{let active=k==current;(k,n,active)}).collect::<Vec<_>>(),"error":error})
    }
}
pub fn capabilities() -> Value {
    unsafe { json!({"sleep":IsPwrSuspendAllowed(),"hibernate":IsPwrHibernateAllowed()}) }
}
pub fn empty(hwnd: HWND) -> bool {
    unsafe { SHEmptyRecycleBinW(hwnd, null(), SHERB_NOCONFIRMATION) >= 0 || !shell::full_bin() }
}
pub fn power(hwnd: HWND, cmd: &str) {
    if matches!(cmd, "shutdown" | "restart") {
        let mode = if cmd == "restart" { "/r" } else { "/s" };
        use std::os::windows::process::CommandExt;
        let mut path = [0u16; 512];
        let n = unsafe {
            windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
                path.as_mut_ptr(),
                512,
            )
        };
        if n == 0 || n >= 512 {
            return;
        }
        let exe = std::path::PathBuf::from(String::from_utf16_lossy(&path[..n as usize]))
            .join("shutdown.exe");
        if !std::process::Command::new(exe)
            .args([mode, "/t", "0"])
            .creation_flags(0x08000000)
            .status()
            .is_ok_and(|s| s.success())
        {
            shell::message(hwnd, "Windows не разрешила выполнить команду питания.")
        }
    } else if matches!(cmd, "sleep" | "hibernate")
        && unsafe { !SetSuspendState(cmd == "hibernate", false, false) }
    {
        shell::message(hwnd, "Этот режим питания сейчас недоступен.")
    }
}
