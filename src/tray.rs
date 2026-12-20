use crate::{
    profile::{Entry, Profile},
    shell::wide,
    skin::Skin,
    tray_protocol::MenuStyle,
};
use std::{
    collections::HashMap,
    ptr::{null, null_mut},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::{
    core::{w, GUID},
    Win32::{
        Foundation::*,
        System::{Registry::*, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
#[derive(PartialEq)]
struct Icon {
    id: u64,
    entry: Entry,
    identity: (usize, u32, u128),
    tooltip: String,
    snapshot: Option<(image::RgbaImage, String)>,
}
impl Icon {
    fn menu_style(&self, mode: u8) -> MenuStyle {
        MenuStyle::choose(&self.entry.label, &self.tooltip, mode)
    }
}
fn snapshot(data: Vec<u8>) -> Option<(image::RgbaImage, String)> {
    use base64::Engine;
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(&data), image::ImageFormat::Png);
    let (w, h) = reader.into_dimensions().ok()?;
    if w != h || !(12..=256).contains(&w) {
        return None;
    }
    let mut img = image::load_from_memory_with_format(&data, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    for pixel in img.pixels_mut() {
        pixel.0.swap(0, 2)
    }
    crate::skin::premultiply(&mut img);
    Some((
        img,
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(data)
        ),
    ))
}
#[derive(Default)]
pub struct Tray {
    pub devices: crate::devices::Monitor,
    items: Vec<Icon>,
    bridge: crate::tray_bridge::Bridge,
    recover: bool,
    waiting: Option<Waiting>,
    rx: Option<mpsc::Receiver<Vec<Icon>>>,
    next: Option<Instant>,
}
impl Tray {
    pub fn ids(&self) -> Vec<u64> {
        self.items.iter().map(|i| i.id).collect()
    }
    fn hidden(&self, p: &Profile) -> Vec<u64> {
        p.hidden_ids(self.items.iter().map(|i| i.id))
    }
    pub fn grid(&self, p: &Profile) -> (i32, i32) {
        p.tray_grid(self.hidden(p).len())
    }
    pub fn poll(&mut self, now: Instant) -> bool {
        if self.bridge.maintain(now) {
            self.rescan()
        }
        self.pending_menu(now);
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(v) => {
                    self.rx = None;
                    self.warmup(&v);
                    if self.items != v {
                        self.items = v;
                        return true;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
                _ => {}
            }
        } else if self.next.is_none_or(|n| now >= n) {
            self.next = Some(now + Duration::from_secs(6));
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(scan());
            });
        }
        false
    }
    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.items.iter().find(|i| i.id == id).map(|i| &i.entry)
    }
    pub fn snapshot(&self, id: u64) -> Option<&image::RgbaImage> {
        self.items
            .iter()
            .find(|i| i.id == id)?
            .snapshot
            .as_ref()
            .map(|s| &s.0)
    }
    pub fn model(&self, p: &Profile, skin: &mut Skin) -> serde_json::Value {
        let icons: Vec<_> = self
            .items
            .iter()
            .map(|i| {
                (
                    i.id.to_string(),
                    &i.entry.label,
                    i.snapshot
                        .as_ref()
                        .map(|s| s.1.clone())
                        .unwrap_or_else(|| skin.preview_icon(&i.entry)),
                )
            })
            .collect();
        let incy = self
            .items
            .iter()
            .find(|i| i.menu_style(0) == MenuStyle::Incy)
            .map(|i| i.id.to_string());
        let registered: Vec<_> = self
            .items
            .iter()
            .filter(|i| self.bridge.registered(i.identity))
            .map(|i| i.id.to_string())
            .collect();
        serde_json::json!({"icons":icons,"incy":incy,"modes":p.menu_modes,"registered":registered,"pinned":p.tray.iter().map(u64::to_string).collect::<Vec<_>>(),
        "hidden":self.hidden(p).iter().map(u64::to_string).collect::<Vec<_>>(),
        "size":p.tray_size,"columns":p.tray_columns,"gap":p.tray_gap})
    }
}
pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0; 2048];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(handle);
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
    }
}
fn owners() -> HashMap<String, Vec<HWND>> {
    unsafe extern "system" fn collect(h: HWND, ptr: LPARAM) -> i32 {
        (*(ptr as *mut Vec<HWND>)).push(h);
        1
    }
    let mut windows: Vec<HWND> = vec![];
    let mut paths = HashMap::new();
    let mut result = HashMap::<String, Vec<HWND>>::new();
    unsafe {
        EnumWindows(Some(collect), (&mut windows as *mut Vec<HWND>) as isize);
        let mut h = null_mut();
        loop {
            h = FindWindowExW(HWND_MESSAGE, h, null(), null());
            if h.is_null() {
                break;
            }
            windows.push(h)
        }
        for hwnd in windows {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let path = paths.entry(pid).or_insert_with(|| process_path(pid));
            if let Some(path) = path {
                result.entry(path.clone()).or_default().push(hwnd)
            }
        }
    }
    result
}
fn read(key: HKEY, sub: &[u16], name: &str, kind: u32) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 8192];
    let mut n = buf.len() as u32;
    let ok = unsafe {
        RegGetValueW(
            key,
            sub.as_ptr(),
            wide(name).as_ptr(),
            kind,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut n,
        )
    };
    if ok != ERROR_SUCCESS {
        return None;
    }
    buf.truncate(n as usize);
    Some(buf)
}
fn string(buf: &[u8]) -> String {
    String::from_utf16_lossy(
        &buf.as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .take_while(|&v| v != 0)
            .collect::<Vec<_>>(),
    )
}
fn identity(id: NOTIFYICONIDENTIFIER) -> (usize, u32, u128) {
    let g = id.guidItem;
    (
        id.hWnd as usize,
        id.uID,
        (u128::from(g.data1) << 96)
            | (u128::from(g.data2) << 80)
            | (u128::from(g.data3) << 64)
            | u128::from(u64::from_be_bytes(g.data4)),
    )
}
fn registered(id: NOTIFYICONIDENTIFIER) -> bool {
    unsafe { Shell_NotifyIconGetRect(&id, &mut RECT::default()) >= 0 }
}
fn find(
    key: HKEY,
    sub: &[u16],
    owners: &HashMap<String, Vec<HWND>>,
) -> Option<(Entry, (usize, u32, u128))> {
    let path = string(&read(key, sub, "ExecutablePath", RRF_RT_REG_SZ)?);
    let name = path.rsplit('\\').next()?;
    let (exe, handles) = owners.iter().find(|(k, _)| {
        k.eq_ignore_ascii_case(&path)
            || (path.starts_with('{')
                && k.rsplit('\\')
                    .next()
                    .is_some_and(|s| s.eq_ignore_ascii_case(name)))
    })?;
    let mut id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        ..Default::default()
    };
    if let Some(g) = read(key, sub, "IconGuid", RRF_RT_REG_BINARY).filter(|g| g.len() == 16) {
        id.guidItem = unsafe { g.as_ptr().cast::<GUID>().read_unaligned() };
        if registered(id) {
            return Some((Entry::custom(exe), identity(id)));
        }
    }
    if let Some(g) = read(key, sub, "IconGuid", RRF_RT_REG_SZ) {
        let s = string(&g);
        let hex = s.replace(['{', '}', '-'], "");
        if let Ok(n) = u128::from_str_radix(&hex, 16) {
            id.guidItem = GUID::from_u128(n);
            if registered(id) {
                return Some((Entry::custom(exe), identity(id)));
            }
        }
    }
    id.guidItem = GUID::from_u128(0);
    id.uID = u32::from_le_bytes(read(key, sub, "UID", RRF_RT_REG_DWORD)?.try_into().ok()?);
    handles
        .iter()
        .any(|&hwnd| {
            id.hWnd = hwnd;
            registered(id)
        })
        .then(|| (Entry::custom(exe), identity(id)))
}
fn scan() -> Vec<Icon> {
    let mut items = vec![];
    let mut key = null_mut();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\NotifyIconSettings"),
            0,
            KEY_READ,
            &mut key,
        ) != 0
        {
            return items;
        }
        let owners = owners();
        for i in 0..4096 {
            let mut buf = [0u16; 256];
            let mut n = 255;
            if RegEnumKeyExW(
                key,
                i,
                buf.as_mut_ptr(),
                &mut n,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            ) != 0
            {
                break;
            }
            if let Ok(id) = String::from_utf16_lossy(&buf[..n as usize]).parse::<u64>() {
                if let Some((e, identity)) = find(key, &buf, &owners) {
                    items.push(Icon {
                        id,
                        entry: e,
                        tooltip: read(key, &buf, "InitialTooltip", RRF_RT_REG_SZ)
                            .map(|v| string(&v))
                            .unwrap_or_default(),
                        identity,
                        snapshot: read(key, &buf, "IconSnapshot", RRF_RT_REG_BINARY)
                            .and_then(snapshot),
                    })
                }
            }
        }
        RegCloseKey(key);
    }
    items.sort_by_key(|i| i.entry.label.to_lowercase());
    items
}
fn request_registration(targets: &[String]) {
    let windows = owners();
    unsafe {
        let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        if msg == 0 {
            return;
        }
        let shell = crate::tray_bridge::pid(GetShellWindow());
        for (path, handles) in windows {
            if targets
                .iter()
                .any(|target| path.eq_ignore_ascii_case(target))
            {
                for h in handles {
                    let pid = crate::tray_bridge::pid(h);
                    if pid != 0 && pid != shell && pid != std::process::id() {
                        PostMessageW(h, msg, 0, 0);
                    }
                }
            }
        }
    }
}
struct Waiting {
    key: u64,
    style: MenuStyle,
    point: POINT,
    started: Instant,
}
impl Tray {
    pub fn record(&mut self, m: crate::tray_packet::Registration) {
        self.bridge.record(m)
    }
    pub fn rescan(&mut self) {
        self.next = None;
        self.recover = true;
    }
    fn warmup(&mut self, items: &[Icon]) {
        if !self.recover || !self.bridge.ready() {
            return;
        }
        self.recover = false;
        let targets: Vec<_> = items.iter().map(|i| i.entry.target.clone()).collect();
        if !targets.is_empty() {
            std::thread::spawn(move || request_registration(&targets));
        }
    }
    fn pending_menu(&mut self, now: Instant) {
        let Some(wait) = self.waiting.take() else {
            return;
        };
        let Some(icon) = self.items.iter().find(|i| i.id == wait.key) else {
            return;
        };
        let elapsed = now.saturating_duration_since(wait.started);
        if elapsed < Duration::from_millis(100) {
            self.waiting = Some(wait);
            return;
        }
        if self
            .bridge
            .deliver(icon.identity, &icon.entry.target, wait.point, wait.style)
        {
            return;
        }
        if elapsed < Duration::from_millis(750) {
            self.waiting = Some(wait)
        } else {
            visible_menu(icon)
        }
    }
    pub fn menu(&mut self, key: u64, p: &Profile) {
        self.waiting = None;
        let Some(icon) = self.items.iter().find(|i| i.id == key) else {
            return;
        };
        let style = icon.menu_style(p.menu_modes.get(&key).copied().unwrap_or_default());
        let mut point = POINT::default();
        unsafe {
            GetCursorPos(&mut point);
        }
        if self
            .bridge
            .deliver(icon.identity, &icon.entry.target, point, style)
        {
            return;
        }
        if self.bridge.ready() {
            let path = icon.entry.target.clone();
            std::thread::spawn(move || request_registration(&[path]));
            self.next = None;
            self.waiting = Some(Waiting {
                key,
                style,
                point,
                started: Instant::now(),
            });
        } else {
            visible_menu(icon)
        }
    }
    pub fn cancel_menu(&mut self) {
        self.waiting = None
    }
}
fn visible_menu(icon: &Icon) {
    // The fallback never reveals a hidden taskbar or expands the Windows tray.
    let identity = icon.identity;
    let tooltip = icon.tooltip.clone();
    let label = icon.entry.label.clone();
    std::thread::spawn(move || unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = native_menu(identity).or_else(|_| accessible_menu(&tooltip, &label));
        if init.is_ok() {
            CoUninitialize()
        }
    });
}
fn native_menu((hwnd, uid, guid): (usize, u32, u128)) -> windows::core::Result<()> {
    use windows::Win32::{
        Foundation::{E_FAIL, POINT as Point},
        System::Com::*,
        UI::Accessibility::*,
    };
    let id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd as HWND,
        uID: uid,
        guidItem: GUID::from_u128(guid),
    };
    unsafe {
        let mut r = RECT::default();
        if Shell_NotifyIconGetRect(&id, &mut r) < 0 || r.right <= r.left || r.bottom <= r.top {
            return Err(E_FAIL.into());
        }
        let x = (r.left + r.right) / 2;
        let y = (r.top + r.bottom) / 2;
        let host = WindowFromPoint(POINT { x, y });
        let root = GetAncestor(host, GA_ROOT);
        let mut name = [0u16; 128];
        let n = GetClassNameW(root, name.as_mut_ptr(), 128);
        if !matches!(
            String::from_utf16_lossy(&name[..n as usize]).as_str(),
            "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "NotifyIconOverflowWindow"
                | "TopLevelWindowForOverflowXamlIsland"
        ) {
            return Err(E_FAIL.into());
        }
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let element = automation.ElementFromPoint(Point { x, y })?;
        let mut pid = 0;
        GetWindowThreadProcessId(root, &mut pid);
        if element.CurrentProcessId()? as u32 != pid {
            return Err(E_FAIL.into());
        }
        let bounds = element.CurrentBoundingRectangle()?;
        if bounds.right - bounds.left > 3 * (r.right - r.left)
            || bounds.bottom - bounds.top > 3 * (r.bottom - r.top)
        {
            return Err(E_FAIL.into());
        }
        let class = element.CurrentClassName().unwrap_or_default().to_string();
        if !class.contains("NormalIconView") && !class.contains("NotifyIcon") {
            return Err(E_FAIL.into());
        }
        invoke_menu(&element)
    }
}

use windows::{
    core::{Interface, Result as WinResult},
    Win32::{
        Foundation::{E_FAIL, HWND as Handle},
        System::Com::*,
        UI::Accessibility::*,
    },
};
fn invoke_menu(el: &IUIAutomationElement) -> WinResult<()> {
    unsafe {
        if el.CurrentIsOffscreen()?.as_bool() {
            return Err(E_FAIL.into());
        }
        // Prefer the provider. Some XAML icons expose only the actual input site.
        if el
            .cast::<IUIAutomationElement3>()
            .and_then(|v| v.ShowContextMenu())
            .is_ok()
        {
            return Ok(());
        }
        let bounds = el.CurrentBoundingRectangle()?;
        let (w, h) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        if !(4..=192).contains(&w) || !(4..=192).contains(&h) {
            return Err(E_FAIL.into());
        }
        let mut pt = POINT {
            x: bounds.left + w / 2,
            y: bounds.top + h / 2,
        };
        let host = WindowFromPoint(pt);
        let mut pid = 0;
        GetWindowThreadProcessId(host, &mut pid);
        if pid == 0
            || pid != el.CurrentProcessId()? as u32
            || windows_sys::Win32::Graphics::Gdi::ScreenToClient(host, &mut pt) == 0
        {
            return Err(E_FAIL.into());
        }
        let pos = ((pt.y as u16 as usize) << 16 | pt.x as u16 as usize) as isize;
        if PostMessageW(host, WM_RBUTTONDOWN, 2, pos) == 0
            || PostMessageW(host, WM_RBUTTONUP, 0, pos) == 0
        {
            return Err(E_FAIL.into());
        }
        Ok(())
    }
}
fn accessible_menu(tooltip: &str, label: &str) -> WinResult<()> {
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let any = automation.CreateTrueCondition()?;
        let mut candidate = None;
        for class in [
            w!("TopLevelWindowForOverflowXamlIsland"),
            w!("NotifyIconOverflowWindow"),
            w!("Shell_TrayWnd"),
        ] {
            let h = FindWindowW(class, null());
            if h.is_null() || IsWindowVisible(h) == 0 {
                continue;
            }
            let Ok(root) = automation.ElementFromHandle(Handle(h)) else {
                continue;
            };
            let Ok(items) = root.FindAll(TreeScope_Descendants, &any) else {
                continue;
            };
            for i in 0..items.Length()?.min(768) {
                let Ok(el) = items.GetElement(i) else {
                    continue;
                };
                let class = el.CurrentClassName().unwrap_or_default().to_string();
                if !class.contains("NormalIconView") && !class.contains("NotifyIcon") {
                    continue;
                }
                let name = el.CurrentName().unwrap_or_default().to_string();
                if !crate::behavior::tray_title(&name, tooltip, label)
                    || el.CurrentIsOffscreen()?.as_bool()
                {
                    continue;
                }
                if candidate.is_some() {
                    return Err(E_FAIL.into());
                }
                candidate = Some(el)
            }
        }
        if let Some(el) = candidate {
            return invoke_menu(&el);
        }
        Err(E_FAIL.into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_validates_registry_bytes_and_converts_alpha() {
        assert!(snapshot(vec![1, 2, 3]).is_none());
        let img = image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 0, 0, 128]));
        let mut data = std::io::Cursor::new(Vec::new());
        img.write_to(&mut data, image::ImageFormat::Png).unwrap();
        let (icon, url) = snapshot(data.into_inner()).unwrap();
        assert_eq!(icon.get_pixel(0, 0).0, [0, 0, 128, 128]);
        assert!(url.starts_with("data:image/png;base64,"));
    }
}
