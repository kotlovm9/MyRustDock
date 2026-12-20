use crate::shell;
use serde_json::{json, Value};
use std::{
    ptr::{null, null_mut},
    sync::mpsc,
};
use windows::{
    core::Result,
    UI::Notifications::{Management::*, NotificationKinds},
};
use windows_sys::Win32::{
    Foundation::*,
    Globalization::*,
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
pub fn audio(cmd: &str) -> Result<Value> {
    use windows::Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        System::Com::*,
    };
    unsafe {
        let device: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let v: IAudioEndpointVolume = device
            .GetDefaultAudioEndpoint(eRender, eMultimedia)?
            .Activate(CLSCTX_ALL, None)?;
        if cmd == "mute" {
            v.SetMute(!v.GetMute()?.as_bool(), null())?
        }
        if let Some(n) = cmd
            .strip_prefix("volume:")
            .and_then(|s| s.parse::<u8>().ok())
        {
            v.SetMasterVolumeLevelScalar(f32::from(n.min(100)) / 100., null())?
        }
        Ok(
            json!({"level":(v.GetMasterVolumeLevelScalar()?*100.).round() as i32,"mute":v.GetMute()?.as_bool()}),
        )
    }
}
pub fn keyboards() -> Vec<(String, String)> {
    let mut list = [null_mut(); 64];
    unsafe {
        let count = GetKeyboardLayoutList(64, list.as_mut_ptr());
        list[..count.max(0) as usize]
            .iter()
            .map(|&k| {
                let mut buf = [0u16; 128];
                let lang = k as usize as u32 & 0xffff;
                let n = GetLocaleInfoW(lang, LOCALE_SLOCALIZEDDISPLAYNAME, buf.as_mut_ptr(), 128);
                (
                    String::from_utf16_lossy(&buf[..(n - 1).max(0) as usize]),
                    (k as usize).to_string(),
                )
            })
            .collect()
    }
}
fn notifications() -> Result<Value> {
    let listener = UserNotificationListener::Current()?;
    match listener.GetAccessStatus()? {
        UserNotificationListenerAccessStatus::Unspecified => return Ok(json!({"request":true})),
        UserNotificationListenerAccessStatus::Allowed => {}
        _ => return Ok(json!({"denied":true})),
    }
    let records = listener
        .GetNotificationsAsync(NotificationKinds::Toast)?
        .join()?;
    let mut rows = vec![];
    for i in (0..records.Size()?).rev().take(40) {
        let Ok(binding) = records
            .GetAt(i)
            .and_then(|r| r.Notification())
            .and_then(|n| n.Visual())
            .and_then(|v| v.GetBinding(&"ToastGeneric".into()))
        else {
            continue;
        };
        let parts = binding.GetTextElements()?;
        let mut fields = (0..parts.Size()?)
            .filter_map(|i| parts.GetAt(i).ok()?.Text().ok().map(|t| t.to_string()));
        if let Some(title) = fields.next() {
            rows.push((title, fields.collect::<Vec<_>>().join(" ")))
        }
    }
    Ok(json!({"list":rows}))
}
pub fn background(kind: String, cmd: &str) -> mpsc::Receiver<Value> {
    let (tx, rx) = mpsc::channel();
    if kind != "notifications" {
        if cmd.starts_with("radio:") {
            crate::wireless::request(kind, cmd.into(), tx)
        } else {
            crate::wireless::spawn(kind, cmd.into(), tx)
        }
    } else if cmd == "allow" {
        let res = UserNotificationListener::Current()
            .and_then(|l| l.RequestAccessAsync())
            .and_then(|a| {
                a.when({
                    let tx = tx.clone();
                    move |result| {
                        let _ = tx.send(json!({"retry":result.is_ok()}));
                    }
                })
            });
        if res.is_err() {
            let _ = tx.send(json!({"unavailable":true}));
        }
    } else {
        let clear = cmd == "clear";
        std::thread::spawn(move || unsafe {
            use windows::Win32::System::Com::*;
            let init = CoInitializeEx(None, COINIT_MULTITHREADED);
            let data = if clear {
                UserNotificationListener::Current()
                    .and_then(|n| n.ClearNotifications())
                    .and_then(|_| notifications())
            } else {
                notifications()
            };
            let _ = tx.send(data.unwrap_or_else(|_| json!({"unavailable":true})));
            if init.is_ok() {
                CoUninitialize()
            }
        });
    }
    rx
}
pub fn snapshot(kind: &str) -> Value {
    match kind {
        "power" => crate::system_actions::capabilities(),
        "battery" => crate::system_actions::plans(None),
        "sound" => audio("").unwrap_or_default(),
        "language" => json!(keyboards()),

        "trash" => unsafe {
            let mut bin = SHQUERYRBINFO {
                cbSize: size_of::<SHQUERYRBINFO>() as u32,
                ..Default::default()
            };
            if SHQueryRecycleBinW(null(), &mut bin) < 0 {
                return Value::Null;
            }
            let (count, mb) = (bin.i64NumItems, bin.i64Size / 1048576);
            json!({"count":count,"mb":mb})
        },
        _ => Value::Null,
    }
}
pub fn invoke(cmd: &str, fg: HWND) {
    unsafe {
        match cmd {
            "recycle" | "mixer" | "windows-settings" => {
                let target = match cmd {
                    "mixer" => "ms-settings:apps-volume",
                    "windows-settings" => "ms-settings:",
                    _ => "shell:RecycleBinFolder",
                };
                ShellExecuteW(
                    null_mut(),
                    null(),
                    shell::wide(target).as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                );
            }

            "lock" => {
                windows_sys::Win32::System::Shutdown::LockWorkStation();
            }
            "quick" | "native-notices" => {
                let key = match cmd {
                    "quick" => b'A',

                    _ => b'N',
                };
                for (vk, flags) in [
                    (VK_LWIN as u8, 0),
                    (key, 0),
                    (key, KEYEVENTF_KEYUP),
                    (VK_LWIN as u8, KEYEVENTF_KEYUP),
                ] {
                    keybd_event(vk, 0, flags, 0)
                }
            }
            _ => {
                if let Some(id) = cmd.strip_prefix("lang:") {
                    if keyboards().iter().any(|(_, s)| s == id) {
                        SetForegroundWindow(fg);
                        PostMessageW(
                            fg,
                            WM_INPUTLANGCHANGEREQUEST,
                            0,
                            id.parse::<usize>().unwrap_or_default() as isize,
                        );
                    }
                }
            }
        }
    }
}
