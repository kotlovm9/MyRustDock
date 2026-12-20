#[cfg(windows)]
use crate::shell::wide;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub icon_path: Option<String>,
    pub key: String,
    pub label: String,
    pub program: String,
    pub target: String,
    pub args: String,
}
#[cfg(not(windows))]
fn shortcut_target(_: &str) -> Option<String> {
    None
}
#[cfg(windows)]
fn shortcut_target(path: &str) -> Option<String> {
    use windows::{
        core::{Interface, PCWSTR},
        Win32::{
            System::Com::*,
            UI::Shell::{IShellLinkW, ShellLink},
        },
    };
    if !path.to_ascii_lowercase().ends_with(".lnk") {
        return None;
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist.Load(PCWSTR(wide(path).as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; 32768];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let s = String::from_utf16_lossy(&buf[..buf.iter().position(|&v| v == 0)?]);
        (!s.is_empty()).then_some(s)
    }
}
impl Entry {
    pub fn custom(path: &str) -> Self {
        let file = Path::new(path);
        let label = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let executable = shortcut_target(path).unwrap_or_else(|| path.to_string());
        let program = Path::new(&executable)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        Self {
            icon_path: None,
            key: format!("file:{}", executable.to_lowercase()),
            label,
            program,
            target: path.into(),
            args: String::new(),
        }
    }
    pub fn can_reveal(&self) -> bool {
        !self.divider() && self.key != "trash"
    }
    pub fn location(&self, live: Option<&str>) -> Option<String> {
        if !self.can_reveal() {
            return None;
        }
        let local = |s: &&str| Path::new(s).is_absolute() && Path::new(s).exists();
        let resolved = shortcut_target(&self.target);
        let target = resolved
            .as_deref()
            .filter(local)
            .or_else(|| Some(self.target.as_str()).filter(local))
            .or_else(|| live.filter(local));
        if let Some(path) = target {
            return Some(path.into());
        }
        match self.key.as_str() {
            "finder" => env::var_os("SystemRoot").map(|root| {
                PathBuf::from(root)
                    .join("explorer.exe")
                    .to_string_lossy()
                    .into_owned()
            }),
            "chatgpt" if self.args.starts_with("shell:AppsFolder\\") => Some(self.args.clone()),
            _ => None,
        }
    }
    pub fn divider(&self) -> bool {
        self.key == "divider" || self.key.starts_with("divider:")
    }
    pub fn pwa(&self) -> bool {
        self.program == "chrome_proxy.exe"
    }
}
pub fn original() -> Vec<Entry> {
    let keys = [
        "gmail",
        "youtube",
        "tasks",
        "notebook",
        "chatgpt",
        "qwen",
        "gemini",
        "antigravity",
        "bionic",
        "code",
        "alacritty",
        "notes",
        "explr",
        "divider",
        "finder",
        "vivaldi",
        "cent",
        "trash",
    ];
    let mut items = Vec::new();
    for (key, part) in keys
        .into_iter()
        .zip(include_str!("../profile.ini").split("[ico").skip(1))
    {
        let fields: std::collections::HashMap<_, _> =
            part.lines().filter_map(|l| l.split_once('=')).collect();
        let get = |name: &str| fields.get(name).copied().unwrap_or("").trim();
        let mut target = get("realpath").replace(
            "%USERPROFILE%",
            &env::var("USERPROFILE").unwrap_or_default(),
        );
        let mut args = get("runline").to_owned();
        let program = get("appname").to_lowercase();
        match key {
            "finder" => target = "explorer.exe".into(),
            "trash" => {
                target = "explorer.exe".into();
                args = "shell:RecycleBinFolder".into()
            }
            "chatgpt" => {
                target = "explorer.exe".into();
                args = format!("shell:AppsFolder\\{}", get("filepath"))
            }
            "vivaldi" if !Path::new(&target).exists() => {
                target = r"C:\Program Files\Vivaldi\Application\vivaldi.exe".into()
            }
            _ if program == "chrome_proxy.exe" => {
                target = r"C:\Program Files\CentBrowser\Application\chrome_proxy.exe".into()
            }
            _ => {}
        }
        items.push(Entry {
            icon_path: None,
            key: key.into(),
            label: get("tag").into(),
            target,
            args,
            program,
        });
    }
    items
}

#[derive(Clone)]
pub struct Profile {
    pub island: bool,
    pub tray: Vec<u64>,
    pub menu_modes: std::collections::BTreeMap<u64, u8>,
    pub hidden_order: Vec<u64>,
    pub device_monitor: bool,
    pub hidden_devices: std::collections::BTreeSet<u64>,
    pub tray_size: i32,
    pub tray_columns: i32,
    pub tray_gap: i32,
    pub bar_dark: bool,
    pub notify_position: i32,
    pub bar_reserve: bool,
    pub hide_taskbar: bool,
    pub genie: bool,
    pub battery_pct: bool,
    pub show_wifi: bool,
    pub show_sound: bool,
    pub show_bluetooth: bool,
    pub show_calc: bool,
    pub show_lang: bool,
    pub show_battery: bool,
    pub show_trash: bool,
    pub show_notifications: bool,
    pub show_power: bool,
    pub bar_height: i32,
    pub bar_length: i32,
    pub bar_radius: i32,
    pub bar_opacity: i32,
    pub cpu: bool,
    pub ram: bool,
    pub vram: bool,
    pub active_app: bool,
    pub seconds: bool,
    pub bar_tray: bool,
    pub bar_tools: bool,
    pub bar_fullscreen: bool,
    pub bar_date: bool,
    pub genie_ms: i32,
    pub items: Vec<Entry>,
    pub size: i32,
    pub max: i32,
    pub gap: i32,
    pub edge: i32,
    pub previews: bool,
    pub opacity: i32,
    pub dark: bool,
    pub hide: bool,
    pub delay: u32,
    pub reveal_delay: u32,
    pub show_media: bool,
    pub order: Vec<String>,
    pub speed: u32,
    pub opening: bool,
    pub minimizing: bool,
    pub closing: bool,
    pub running: bool,
    pub names: bool,
    pub bounce: bool,
    pub screen_edge: bool,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            items: original(),
            island: true,
            tray: vec![],
            menu_modes: Default::default(),
            hidden_order: vec![],
            device_monitor: true,
            hidden_devices: Default::default(),
            tray_size: 24,
            tray_columns: 6,
            tray_gap: 6,
            bar_dark: true,
            notify_position: 1,
            bar_reserve: true,
            hide_taskbar: false,
            genie: false,
            battery_pct: true,
            show_wifi: true,
            show_sound: true,
            show_bluetooth: true,
            show_calc: true,
            show_lang: true,
            show_battery: true,
            show_trash: true,
            show_notifications: true,
            show_power: true,
            bar_height: 28,
            bar_length: 100,
            bar_radius: 32,
            bar_opacity: 88,
            cpu: true,
            ram: true,
            vram: true,
            active_app: true,
            seconds: true,
            bar_tray: true,
            bar_tools: true,
            bar_fullscreen: true,
            bar_date: true,
            genie_ms: 280,
            size: 70,
            max: 100,
            gap: 1,
            edge: 4,
            opacity: 45,
            dark: true,
            hide: true,
            delay: 500,
            reveal_delay: 180,
            show_media: true,
            order: buttons(""),
            speed: 270,
            opening: true,
            minimizing: true,
            closing: true,
            running: true,
            names: true,
            bounce: true,
            screen_edge: false,
            previews: true,
        }
    }
}
pub const TOOLS: [&str; 16] = [
    "power",
    "cpu",
    "ram",
    "vram",
    "active_app",
    "media",
    "clock",
    "tray",
    "lang",
    "wifi",
    "sound",
    "bluetooth",
    "calc",
    "battery",
    "trash",
    "notifications",
];
pub fn buttons(raw: &str) -> Vec<String> {
    let mut order = vec![];
    let mut n = 0;
    for k in raw.split(',').chain(TOOLS) {
        let device = crate::devices::identify(k).is_some();
        if (TOOLS.contains(&k) || (device && n < 128)) && !order.iter().any(|id| id == k) {
            n += usize::from(device);
            order.push(k.to_owned())
        }
    }
    order
}
pub fn file() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into()))
        .join("QuayDock")
        .join("dock-v3.ini")
}
impl Profile {
    pub fn load() -> Self {
        fs::read_to_string(file())
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }
    fn separator(items: &[Entry], requested: &str) -> Entry {
        let mut key = requested.to_owned();
        if items.iter().any(|e| e.key == key) {
            let mut i = 1;
            while items.iter().any(|e| e.key == format!("divider:{i}")) {
                i += 1
            }
            key = format!("divider:{i}");
        }
        Entry {
            icon_path: None,
            key,
            label: "Разделитель".into(),
            target: String::new(),
            args: String::new(),
            program: String::new(),
        }
    }
    pub fn add_divider(&mut self, at: usize) {
        let item = Self::separator(&self.items, "divider");
        self.items.insert(at.min(self.items.len()), item);
    }
    pub fn parse(text: &str) -> Self {
        let mut p = Self::default();
        let mut entries = vec![];
        for (key, v) in text.lines().filter_map(|s| s.split_once('=')) {
            match key {
                "order" => p.order = buttons(v),
                "hide_device" => {
                    if let Some(id) = crate::devices::identify(v) {
                        if p.hidden_devices.len() < 128 {
                            p.hidden_devices.insert(id);
                        }
                    }
                }
                "tray_menu" => {
                    p.menu_mode(v);
                }
                "hidden_icon" => {
                    if let Ok(id) = v.parse() {
                        if p.hidden_order.len() < 512 && !p.hidden_order.contains(&id) {
                            p.hidden_order.push(id)
                        }
                    }
                }
                "tray" => {
                    if let Ok(id) = v.parse() {
                        if p.tray.len() < 64 && !p.tray.contains(&id) {
                            p.tray.push(id)
                        }
                    }
                }
                "item"
                    if v == "divider"
                        || v.strip_prefix("divider:")
                            .is_some_and(|i| i.parse::<u32>().is_ok()) =>
                {
                    let mut d = Self::separator(&entries, v);
                    if d.key == "divider" {
                        d = p.items.iter().find(|e| e.divider()).unwrap().clone();
                    }
                    entries.push(d);
                }
                "item" => {
                    if let Some(e) = p.items.iter().find(|e| e.key == v) {
                        entries.push(e.clone())
                    }
                }
                "icon" if Path::new(v).is_absolute() => {
                    if let Some(e) = entries.last_mut().filter(|e| !e.divider()) {
                        e.icon_path = Some(v.to_owned());
                    }
                }
                "path" if Path::new(v).is_absolute() => entries.push(Entry::custom(v)),
                _ => {
                    if let Ok(n) = v.parse() {
                        p.change(key, n);
                    }
                }
            }
        }
        if entries.iter().any(|e| !e.divider()) {
            p.items = entries;
        }
        if !text.lines().any(|line| line.starts_with("bar_reserve=")) {
            p.island = true;
            if p.genie_ms == 430 {
                p.genie_ms = 280;
            }
        }
        p.max = p.max.max(p.size);
        p
    }
    pub fn menu_mode(&mut self, s: &str) -> bool {
        let Some((id, m)) = s.split_once(',') else {
            return false;
        };
        let (Ok(id), Ok(m)) = (id.parse::<u64>(), m.parse::<u8>()) else {
            return false;
        };
        match m {
            0 => self.menu_modes.remove(&id).is_some(),
            1..=5 if self.menu_modes.len() < 512 || self.menu_modes.contains_key(&id) => {
                self.menu_modes.insert(id, m) != Some(m)
            }
            _ => false,
        }
    }
    pub fn bar_rgb(&self) -> [u8; 3] {
        if self.bar_dark {
            [36, 41, 46]
        } else {
            [241, 243, 247]
        }
    }
    pub fn tray_grid(&self, n: usize) -> (i32, i32) {
        let cols = (n.min(self.tray_columns as usize) as i32).max(1);
        let rows = n.max(1).div_ceil(cols as usize).min(9) as i32;
        let pitch = self.tray_size + 16 + self.tray_gap;
        (
            (32 + cols * pitch - self.tray_gap).max(174),
            65 + rows * pitch - self.tray_gap,
        )
    }
    pub fn hidden_ids(&self, ids: impl IntoIterator<Item = u64>) -> Vec<u64> {
        let mut visible: Vec<_> = ids.into_iter().filter(|k| !self.tray.contains(k)).collect();
        let rank: std::collections::HashMap<_, _> = self
            .hidden_order
            .iter()
            .enumerate()
            .map(|(i, k)| (*k, i))
            .collect();
        visible.sort_by_key(|k| rank.get(k).copied().unwrap_or(usize::MAX));
        visible
    }
    pub fn move_hidden(&mut self, ids: &[u64], id: u64, to: Option<u64>) {
        if !ids.contains(&id)
            || to == Some(id)
            || to.is_some_and(|k| !ids.contains(&k) || self.tray.contains(&k))
        {
            return;
        }
        let mut order = self.hidden_ids(ids.iter().copied());
        self.tray.retain(|k| *k != id);
        crate::behavior::pin(&mut order, id, to);
        for &k in &self.hidden_order {
            if order.len() >= 512 {
                break;
            }
            if !order.contains(&k) {
                order.push(k)
            }
        }
        order.truncate(512);
        self.hidden_order = order;
    }
    pub fn change(&mut self, key: &str, value: i32) -> bool {
        match key {
            "notify_position" => self.notify_position = value.clamp(0, 3),
            "bar_reserve" => self.bar_reserve = value != 0,
            "hide_taskbar" => self.hide_taskbar = value != 0,
            "genie" => self.genie = value != 0,
            "battery_pct" => self.battery_pct = value != 0,
            "show_wifi" => self.show_wifi = value != 0,
            "show_sound" => self.show_sound = value != 0,
            "show_bluetooth" => self.show_bluetooth = value != 0,
            "show_calc" => self.show_calc = value != 0,
            "show_lang" => self.show_lang = value != 0,
            "show_battery" => self.show_battery = value != 0,
            "show_trash" => self.show_trash = value != 0,
            "show_notifications" => self.show_notifications = value != 0,
            "show_power" => self.show_power = value != 0,
            "island" => self.island = value != 0,
            "bar_dark" => self.bar_dark = value != 0,
            "device_monitor" => self.device_monitor = value != 0,
            "tray_size" => self.tray_size = value.clamp(16, 40),
            "tray_columns" => self.tray_columns = value.clamp(3, 12),
            "tray_gap" => self.tray_gap = value.clamp(2, 12),
            "bar_length" => self.bar_length = value.clamp(30, 100),
            "bar_radius" => self.bar_radius = value.clamp(0, 50),
            "bar_height" => self.bar_height = value.clamp(22, 52),
            "bar_opacity" => self.bar_opacity = value.clamp(15, 100),
            "cpu" => self.cpu = value != 0,
            "ram" => self.ram = value != 0,
            "vram" => self.vram = value != 0,
            "active_app" => self.active_app = value != 0,
            "seconds" => self.seconds = value != 0,
            "bar_tray" => self.bar_tray = value != 0,
            "bar_tools" => self.bar_tools = value != 0,
            "bar_fullscreen" => self.bar_fullscreen = value != 0,
            "bar_date" => self.bar_date = value != 0,
            "genie_ms" => self.genie_ms = value.clamp(180, 800),
            "size" => self.size = value.clamp(32, 120),
            "max" => self.max = value.clamp(32, 180),
            "gap" => self.gap = value.clamp(0, 20),
            "edge" => self.edge = value.clamp(0, 100),
            "opacity" => self.opacity = value.clamp(10, 100),
            "dark" => self.dark = value != 0,
            "hide" => self.hide = value != 0,
            "show_media" => self.show_media = value != 0,
            "reveal_delay" => self.reveal_delay = value.clamp(0, 2000) as u32,
            "delay" => self.delay = value.clamp(0, 3000) as u32,
            "speed" => self.speed = value.clamp(100, 700) as u32,
            "opening" => self.opening = value != 0,
            "minimizing" => self.minimizing = value != 0,
            "closing" => self.closing = value != 0,
            "running" => self.running = value != 0,
            "names" => self.names = value != 0,
            "bounce" => self.bounce = value != 0,
            "screen_edge" => self.screen_edge = value != 0,
            "previews" => self.previews = value != 0,
            _ => return false,
        }
        self.max = self.max.max(self.size);
        true
    }
    pub fn serialize(&self) -> String {
        let mut s=format!("size={}\nmax={}\ngap={}\nedge={}\nopacity={}\ndark={}\nhide={}\nrunning={}\nnames={}\nbounce={}\nscreen_edge={}\n",
            self.size,self.max,self.gap,self.edge,self.opacity,self.dark as u8,self.hide as u8,self.running as u8,self.names as u8,self.bounce as u8,self.screen_edge as u8);
        s.push_str(&format!("previews={}\n", self.previews as u8));
        s.push_str(&format!(
            "delay={}\nspeed={}\nopening={}\nminimizing={}\nclosing={}\n",
            self.delay, self.speed, self.opening as u8, self.minimizing as u8, self.closing as u8
        ));
        for (k, v) in [
            ("notify_position", self.notify_position),
            ("bar_reserve", self.bar_reserve as i32),
            ("hide_taskbar", self.hide_taskbar as i32),
            ("genie", self.genie as i32),
            ("battery_pct", self.battery_pct as i32),
            ("show_wifi", self.show_wifi as i32),
            ("show_sound", self.show_sound as i32),
            ("show_bluetooth", self.show_bluetooth as i32),
            ("show_calc", self.show_calc as i32),
            ("show_lang", self.show_lang as i32),
            ("show_battery", self.show_battery as i32),
            ("show_trash", self.show_trash as i32),
            ("show_notifications", self.show_notifications as i32),
            ("show_power", self.show_power as i32),
            ("island", self.island as i32),
            ("bar_height", self.bar_height),
            ("bar_length", self.bar_length),
            ("bar_radius", self.bar_radius),
            ("bar_dark", self.bar_dark as i32),
            ("device_monitor", self.device_monitor as i32),
            ("tray_size", self.tray_size),
            ("tray_columns", self.tray_columns),
            ("tray_gap", self.tray_gap),
            ("bar_opacity", self.bar_opacity),
            ("cpu", self.cpu as i32),
            ("ram", self.ram as i32),
            ("vram", self.vram as i32),
            ("active_app", self.active_app as i32),
            ("seconds", self.seconds as i32),
            ("bar_tray", self.bar_tray as i32),
            ("bar_tools", self.bar_tools as i32),
            ("bar_fullscreen", self.bar_fullscreen as i32),
            ("bar_date", self.bar_date as i32),
            ("genie_ms", self.genie_ms),
        ] {
            s.push_str(&format!("{k}={v}\n"));
        }
        s.push_str(&format!(
            "reveal_delay={}\nshow_media={}\norder={}\n",
            self.reveal_delay,
            self.show_media as u8,
            self.order.join(",")
        ));
        for (k, v) in &self.menu_modes {
            s.push_str(&format!("tray_menu={k},{v}\n"))
        }
        for id in &self.hidden_devices {
            s.push_str(&format!("hide_device={}\n", crate::devices::token(*id)));
        }
        for id in &self.hidden_order {
            s.push_str(&format!("hidden_icon={id}\n"))
        }
        for id in &self.tray {
            s.push_str(&format!("tray={id}\n"))
        }
        for e in &self.items {
            if e.key.starts_with("file:") {
                s.push_str(&format!("path={}\n", e.target))
            } else {
                s.push_str(&format!("item={}\n", e.key))
            }
            if let Some(icon) = &e.icon_path {
                s.push_str(&format!("icon={icon}\n"))
            }
        }
        s
    }
    pub fn save(&self) -> io::Result<()> {
        let path = file();
        fs::create_dir_all(path.parent().unwrap())?;
        atomic_write(&path, self.serialize().as_bytes())
    }
}
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = PathBuf::from(name);
    {
        use std::io::Write;
        let mut out = fs::File::create_new(&temp)?;
        out.write_all(bytes)?;
        out.sync_all()?;
    }
    #[cfg(not(windows))]
    {
        fs::rename(temp, path)
    }
    #[cfg(windows)]
    {
        let ok = unsafe {
            MoveFileExW(
                wide(&temp.to_string_lossy()).as_ptr(),
                wide(&path.to_string_lossy()).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn resolves_windows_shortcuts_for_window_matching() {
        use windows::{
            core::{Interface, PCWSTR},
            Win32::{
                System::Com::*,
                UI::Shell::{IShellLinkW, ShellLink},
            },
        };
        let file = std::env::temp_dir().join(format!("Quay-test-{}.lnk", std::process::id()));
        let target = std::env::current_exe().unwrap();
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(PCWSTR(wide(&target.to_string_lossy()).as_ptr()))
                .unwrap();
            let persist: IPersistFile = link.cast().unwrap();
            persist
                .Save(PCWSTR(wide(&file.to_string_lossy()).as_ptr()), true)
                .unwrap();
            drop(persist);
            drop(link);
            let item = Entry::custom(&file.to_string_lossy());
            fs::remove_file(&file).unwrap();
            CoUninitialize();
            assert_eq!(item.key, Entry::custom(&target.to_string_lossy()).key);
            assert!(item.target.ends_with(".lnk"));
        }
    }
    #[test]
    fn imported_profile() {
        let items = original();
        assert_eq!(items.len(), 18);
        assert!(items[13].divider());
        assert_eq!(items[17].label, "Корзина");
        assert_eq!(items.iter().filter(|e| e.pwa()).count(), 4);
        assert!(items[4].args.contains("!app"));
    }
    #[test]
    fn tray_and_upper_theme_restore_and_clamp() {
        let p=Profile::parse("bar_dark=0\ntray_size=80\ntray_columns=0\ntray_gap=9\nhidden_icon=9007199254740995\nhidden_icon=9\nhidden_icon=9");
        let saved = Profile::parse(&p.serialize()).serialize();
        for entry in [
            "bar_dark=0",
            "tray_size=40",
            "tray_columns=3",
            "tray_gap=9",
            "hidden_icon=9007199254740995",
            "hidden_icon=9",
        ] {
            assert_eq!(saved.lines().filter(|s| *s == entry).count(), 1, "{entry}");
        }
        let old = Profile::parse("dark=0\nbar_opacity=88").serialize();
        assert!(old.contains("bar_dark=1\n") && old.contains("tray_columns=6\n"));
    }
    #[test]
    fn drag_from_pinned_inserts_before_hidden_target_and_roundtrips() {
        let ids = [1, 2, 3, 4];
        let mut p = Profile::parse("tray=1\nhidden_icon=66");
        p.move_hidden(&ids, 1, Some(3));
        assert_eq!(p.hidden_ids(ids), [2, 1, 3, 4]);
        p.move_hidden(&ids, 1, Some(3));
        assert_eq!(p.hidden_ids(ids), [2, 3, 1, 4]);
        p.move_hidden(&ids, 3, None);
        p.move_hidden(&ids, 2, Some(99));
        let p = Profile::parse(&p.serialize());
        assert_eq!(p.hidden_ids(ids), [2, 1, 4, 3]);
        assert!(p.hidden_order.contains(&66));
        assert!(p.tray.is_empty());
    }
    #[test]
    fn grid_has_compact_minimum_and_wraps_after_last_column() {
        let p = Profile::default();
        assert_eq!(p.tray_grid(0).0, 174);
        assert_eq!(p.tray_grid(6), (302, 105));
        assert_eq!(p.tray_grid(7), (302, 151));
        assert!(p.tray_grid(usize::MAX).1 < 500);
    }
    #[test]
    fn containing_folder_tracks_local_files_and_ignores_shell_placeholders() {
        let path = std::env::current_exe().unwrap();
        let name = path.to_str().unwrap();
        let entry = Entry::custom(name);
        assert_eq!(entry.location(None).as_deref(), Some(name));
        let other = Entry::custom("missing-application.exe");
        assert_eq!(other.location(Some(name)).as_deref(), Some(name));
        assert_eq!(other.location(None), None);
        for e in original()
            .iter()
            .filter(|e| e.divider() || e.key == "trash")
        {
            assert_eq!(e.location(Some(name)), None)
        }
    }
    #[test]
    fn malformed_modes_and_a_full_list_do_not_change_unrelated_apps() {
        let mut p = Profile::default();
        for k in 0..512 {
            assert!(p.menu_mode(&format!("{k},1")));
        }
        for bad in ["12", "NaN,2", "7,3,4", "-1,2", "7,256", "7,1", "513,1"] {
            assert!(!p.menu_mode(bad));
        }
        assert!(p.menu_mode("7,4"));
        assert!(p.menu_mode("13,0"));
        assert!(p.menu_mode("513,1"));
        assert_eq!(p.menu_modes.len(), 512);
        assert_eq!(p.menu_modes.get(&7), Some(&4));
        assert_eq!(p.menu_modes.get(&8), Some(&1));
    }
    #[test]
    fn remember_only_valid_menu_overrides() {
        let saved = Profile::parse(
            "tray_menu=9007199254740995,2\ntray_menu=9,77\ntray_menu=5,1\ntray_menu=5,0",
        )
        .serialize();
        assert_eq!(
            saved
                .lines()
                .filter(|s| s.starts_with("tray_menu="))
                .collect::<Vec<_>>(),
            ["tray_menu=9007199254740995,2"]
        );
    }
    #[test]
    fn live_values_are_clamped_and_saved() {
        let mut p = Profile::default();
        assert!(p.change("size", 169));
        assert!(p.change("speed", 33));
        assert!(p.change("hide", 0));
        assert!(!p.change("path", 1));
        let p = Profile::parse(&p.serialize());
        assert_eq!((p.size, p.max, p.speed, p.hide), (120, 120, 100, false));
    }
    #[test]
    fn legacy_profile_enables_both_bars() {
        let mut p = Profile::parse("size=58\nitem=code\n");
        assert!(p.island);
        assert!(!p.hide_taskbar);
        for (k, v) in [
            ("island", 1),
            ("bar_height", 999),
            ("bar_opacity", 0),
            ("vram", 0),
        ] {
            assert!(p.change(k, v))
        }
        let p = Profile::parse(&p.serialize());
        assert!(p.island && !p.vram);
        assert_eq!((p.bar_height, p.bar_opacity), (52, 15));
    }
    #[test]
    fn split_groups_persist() {
        let mut p = Profile::default();
        let d = p.items[13].clone();
        p.items.insert(2, d.clone());
        p.items.insert(5, d);
        let mut saved = Profile::parse(&p.serialize());
        let ids: std::collections::HashSet<_> = saved
            .items
            .iter()
            .filter(|e| e.divider())
            .map(|e| e.key.clone())
            .collect();
        assert_eq!(ids.len(), 3);
        saved.items.remove(5);
        assert_eq!(Profile::parse(&saved.serialize()).items, saved.items);
    }
    #[test]
    #[cfg(windows)]
    fn icon_stays_with_its_app() {
        let p = Profile::parse(
            "item=code\nicon=C:\\Icons\\Editor=blue.png\nitem=divider\nitem=chatgpt\n",
        );
        let out = p.serialize();
        assert!(out.contains("item=code\nicon=C:\\Icons\\Editor=blue.png\nitem=divider"));
        assert_eq!(Profile::parse(&out).items, p.items);
    }
    #[test]
    fn tray_and_preferences_round_trip() {
        let p=Profile::parse("island=0\nbar_reserve=1\ntray=7\ntray=7\ntray=88\ntray=oops\nbattery_pct=0\nnotify_position=99\nhide_taskbar=1");
        let saved = Profile::parse(&p.serialize());
        assert_eq!(saved.tray, [7, 88]);
        assert!(!saved.island && !saved.battery_pct && saved.hide_taskbar);
        assert_eq!(saved.notify_position, 3);
    }
    #[test]
    #[cfg(windows)]
    fn preserves_order() {
        let mut p = Profile::default();
        p.items.swap(1, 16);
        p.items.insert(1, Entry::custom(r"C:\Apps\Тест=1.exe"));
        assert_eq!(Profile::parse(&p.serialize()).items, p.items);
    }
}

#[test]
fn bar_dimensions_round_trip_and_clamp() {
    let mut p = Profile::default();
    for (key, n) in [("bar_length", 75), ("bar_radius", 23)] {
        assert!(p.change(key, n));
    }
    let raw = p.serialize();
    assert!(raw.contains("bar_length=75\n") && raw.contains("bar_radius=23\n"));
    assert_eq!(Profile::parse(&raw).serialize(), raw);
    p.change("bar_length", i32::MIN);
    p.change("bar_radius", i32::MAX);
    assert!(p.serialize().contains("bar_length=30\n"));
    assert!(p.serialize().contains("bar_radius=50\n"));
}
