use std::ptr::null;
use windows::{
    core::{Interface, Result},
    Win32::{Media::Audio::*, System::Com::*},
};
use windows_sys::Win32::{
    Foundation::CloseHandle, Storage::Packaging::Appx::GetApplicationUserModelId,
    System::Threading::*,
};
type Channel = (u32, String, u8);

fn identity(pid: u32) -> Option<(String, String)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut path = [0u16; 2048];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut len);
        let mut app = [0u16; 256];
        let mut n = app.len() as u32;
        let id = if GetApplicationUserModelId(h, &mut n, app.as_mut_ptr()) == 0 {
            String::from_utf16_lossy(&app[..n.saturating_sub(1) as usize])
        } else {
            String::new()
        };
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&path[..len as usize]);
        Some((
            std::path::Path::new(&full)
                .file_stem()?
                .to_string_lossy()
                .into_owned(),
            id,
        ))
    }
}
pub fn owner(source: &str) -> Option<(u32, String)> {
    let key = source.to_lowercase();
    let mut matches = vec![];
    for w in crate::shell::windows() {
        let mut pid = 0;
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(w.hwnd, &mut pid);
        }
        let Some((name, id)) = identity(pid) else {
            continue;
        };
        if !id.is_empty() && id.eq_ignore_ascii_case(source) {
            return Some((pid, name));
        }
        let stem = name.to_lowercase();
        if stem.len() >= 3
            && (key.contains(&stem) || stem == "msedge" && key.contains("microsoftedge"))
        {
            matches.push((pid, name))
        }
    }
    matches.sort();
    matches.dedup();
    (matches.len() == 1).then(|| matches.remove(0))
}
pub fn alive(pid: u32) -> bool {
    pid != 0 && identity(pid).is_some()
}
pub fn sessions(change: Option<(u32, u8)>) -> Result<Vec<Channel>> {
    unsafe {
        let device: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let mgr: IAudioSessionManager2 = device
            .GetDefaultAudioEndpoint(eRender, eMultimedia)?
            .Activate(CLSCTX_ALL, None)?;
        let list = mgr.GetSessionEnumerator()?;
        let mut rows: Vec<Channel> = vec![];
        for i in 0..list.GetCount()? {
            let Ok(s) = list.GetSession(i) else { continue };
            if s.GetState().ok() == Some(AudioSessionStateExpired) {
                continue;
            }
            let Ok(pid) = s
                .cast::<IAudioSessionControl2>()
                .and_then(|c| c.GetProcessId())
            else {
                continue;
            };
            let Ok(volume) = s.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            if let Some((_, v)) = change.filter(|(target, _)| *target == pid && pid != 0) {
                volume.SetMasterVolume(f32::from(v.min(100)) / 100., null())?;
            }
            if change.is_some() || rows.iter().any(|r| r.0 == pid) {
                continue;
            }
            if let (Some((name, _)), Ok(level)) = (identity(pid), volume.GetMasterVolume()) {
                rows.push((pid, name, (level * 100.).round() as u8))
            }
        }
        Ok(rows)
    }
}
