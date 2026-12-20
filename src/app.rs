use crate::{
    menu,
    motion::*,
    profile::{Entry, Profile},
    shell::{self, Window},
    skin::{Frame, Skin},
    surface::Surface,
    Event,
};
use image::RgbaImage;
use std::{
    collections::BTreeMap,
    io,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

pub struct Dock {
    hwnd: HWND,
    p: Profile,
    skin: Skin,
    items: Vec<Entry>,
    groups: BTreeMap<String, Vec<Window>>,
    canvas: Surface,
    pixels: RgbaImage,
    origin: POINT,
    screen: RECT,
    scale: f32,
    widths: Vec<f32>,
    row: Vec<Tile>,
    hover: Option<usize>,
    press: Option<(usize, i32)>,
    dragging: bool,
    jump: Option<(usize, Instant)>,
    hidden: f32,
    phase: f32,
    monitor_bottom: i32,
    last_inside: Instant,
    edge_delay: crate::behavior::EdgeDelay,
    pub suspended: bool,
    last_frame: Instant,
    next_scan: Instant,
    next_raise: Instant,
    dirty: bool,
    mouse: i32,
    bin_check: Instant,
    popup: crate::popup::Popup,
    bar: crate::island::Bar,
    taskbar: crate::desktop::Taskbar,
    effects: crate::effects::Effects,

    panels: crate::panels::Panels,
    settings: Option<crate::settings::Settings>,
    pub ui_ready: bool,
    ui_test: bool,
}
impl Dock {
    pub fn new(hwnd: HWND, p: Profile) -> io::Result<Self> {
        let now = Instant::now();
        let mut dock = Self {
            hwnd,
            p,
            skin: Skin::new(),
            items: vec![],
            groups: BTreeMap::new(),
            canvas: Surface::new(1, 1)?,
            pixels: RgbaImage::new(1, 1),
            origin: POINT::default(),
            screen: RECT::default(),
            scale: 1.,
            widths: vec![],
            row: vec![],
            hover: None,
            press: None,
            dragging: false,
            jump: None,
            hidden: 0.,
            phase: 0.,
            monitor_bottom: 0,
            last_inside: now,
            edge_delay: Default::default(),
            suspended: false,
            last_frame: now,
            next_scan: now,
            next_raise: now,
            dirty: true,
            mouse: 0,
            bin_check: now,
            popup: crate::popup::Popup::default(),
            bar: Default::default(),
            taskbar: Default::default(),
            effects: Default::default(),

            settings: None,
            panels: Default::default(),
            ui_ready: false,
            ui_test: std::env::args().any(|a| a == "--settings-test"),
        };
        dock.rebuild()?;
        Ok(dock)
    }
    fn rebuild(&mut self) -> io::Result<()> {
        self.taskbar.update(self.p.hide_taskbar)?;
        self.bar.invalidate();
        self.popup.close();
        self.items = self.p.items.clone();
        if self.p.running {
            let extra: Vec<_> = self
                .groups
                .iter()
                .filter(|(k, _)| !self.items.iter().any(|e| e.key == **k))
                .filter_map(|(_, v)| v.first().map(|w| Entry::custom(&w.path)))
                .collect();
            let pos = self
                .items
                .iter()
                .position(|e| e.key == "trash")
                .unwrap_or(self.items.len());
            self.items.splice(pos..pos, extra);
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            GetMonitorInfoW(
                MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
                &mut info,
            );
        }
        self.monitor_bottom = info.rcMonitor.bottom;
        self.screen = if self.p.screen_edge || self.p.hide_taskbar {
            info.rcMonitor
        } else {
            info.rcWork
        };
        let available = (self.screen.right - self.screen.left).max(300);
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32 / 96.;
        self.scale = scale_for(&self.p, self.items.len(), available, dpi);
        let divs: Vec<_> = self.items.iter().map(Entry::divider).collect();
        self.widths = targets(&self.p, &divs, self.scale, None);
        self.row = position(&self.widths, self.p.gap as f32 * self.scale);
        let slack = self.p.gap * self.items.len() as i32 + 3 * (self.p.max - self.p.size) + 70;
        let width = ((self.widths.iter().sum::<f32>() + slack as f32 * self.scale + 250.).ceil()
            as i32)
            .min(available);
        let height = ((self.p.max as f32 + 120.) * self.scale + 46.).ceil() as i32;
        self.canvas = Surface::new(width, height)?;
        self.pixels = RgbaImage::new(width as u32, height as u32);
        self.origin.x = self.screen.left + (available - width) / 2;
        self.origin.y =
            self.screen.bottom - height - (self.p.edge as f32 * self.scale).round() as i32;
        self.hover = None;
        self.press = None;
        self.dragging = false;
        self.jump = None;
        self.dirty = true;
        Ok(())
    }
    fn save(&mut self) -> io::Result<()> {
        self.bar.tray.devices.arrange(&mut self.p);
        if let Err(err) = self.p.save() {
            shell::message(self.hwnd, &format!("Настройки не сохранены. {err}"));
        }
        self.effects.reset();
        self.bar.invalidate();
        self.groups = shell::grouped(&self.p.items, shell::windows());
        self.rebuild()?;
        self.sync_settings();
        Ok(())
    }
    fn sync_settings(&mut self) {
        let Some(panel) = &self.settings else { return };
        let mut data = serde_json::Map::new();
        for (k, v) in self.p.serialize().lines().filter_map(|l| l.split_once('=')) {
            if let Ok(n) = v.parse::<i32>() {
                data.insert(k.into(), n.into());
            }
        }
        let pins: Vec<_> = self
            .p
            .items
            .iter()
            .map(|e| {
                (
                    &e.key,
                    &e.label,
                    self.skin.preview_icon(e),
                    e.divider(),
                    e.icon_path.is_some(),
                )
            })
            .collect();
        let other: Vec<_> = self
            .groups
            .iter()
            .filter(|(k, _)| !self.p.items.iter().any(|e| &e.key == *k))
            .filter_map(|(k, w)| Some([k.clone(), Entry::custom(&w.first()?.path).label]))
            .collect();
        let test = self
            .ui_test
            .then_some(if self.p.delay == 1350 { "end" } else { "start" });
        let devices = &self.bar.tray.devices;
        let list: Vec<_> = devices
            .items
            .iter()
            .map(|d| {
                let mut item = d.model();
                item["visible"] = serde_json::json!(!self.p.hidden_devices.contains(&d.id));
                item
            })
            .collect();
        let model = serde_json::json!({"maximized":panel.maximized(),"devices":list,"device_note":devices.message,"order":self.p.order,"tray":self.bar.tray.model(&self.p,&mut self.skin),"options":data,"pins":pins,"other":other,"startup":crate::startup::enabled(),"test":test});
        if self.ui_test {
            if let Ok(dir) = std::env::var("QUAYDOCK_RENDER_DIR") {
                let _ = std::fs::write(
                    std::path::Path::new(&dir).join("sample.json"),
                    model.to_string(),
                );
            }
        }
        panel.update(model);
    }
    fn tray_change(&mut self, value: &str) -> io::Result<()> {
        let Some((key, target)) = value.split_once(',') else {
            return Ok(());
        };
        let Ok(id) = key.parse::<u64>() else {
            return Ok(());
        };
        if target == "off" {
            self.p.tray.retain(|&k| k != id)
        } else if (self.bar.tray.get(id).is_some() || self.p.tray.contains(&id))
            && (self.p.tray.len() < 64 || self.p.tray.contains(&id))
        {
            crate::behavior::pin(&mut self.p.tray, id, target.parse().ok())
        }
        self.save()?;
        self.panels.sync(&self.p, &self.bar.tray, &mut self.skin);
        Ok(())
    }
    fn setting(&mut self, msg: &str) -> io::Result<()> {
        let Some(panel) = &self.settings else {
            return Ok(());
        };
        let parent = panel.hwnd();
        let (key, value) = msg.split_once(':').unwrap_or((msg, ""));
        if key == "rendered" {
            self.ui_ready = true;
            return Ok(());
        }
        if self.ui_test && key != "ready" {
            if key == "delay" && value == "1350" {
                self.p.change("delay", 1350);
                self.sync_settings();
            }
            return Ok(());
        }
        match key {
            "refresh_devices" => {
                self.bar.tray.devices.request();
            }
            "show_device" => {
                if let Some((key, value)) = value.split_once(',') {
                    if let Some(device) = self.bar.tray.devices.lookup(key) {
                        if value == "1" {
                            self.p.hidden_devices.remove(&device.id);
                        } else if value == "0" {
                            self.p.hidden_devices.insert(device.id);
                        }
                        self.save()?;
                    }
                }
            }
            "order" => {
                self.p.order = crate::profile::buttons(value);
                self.save()?
            }
            "menu_mode" => {
                if self.p.menu_mode(value) {
                    self.save()?
                }
            }
            "hidden" => {
                if let Some((id, dest)) = value.split_once(',') {
                    if let Ok(id) = id.parse() {
                        let target = match dest {
                            "end" => None,
                            t => Some(match t.parse() {
                                Ok(n) => n,
                                Err(_) => return Ok(()),
                            }),
                        };
                        self.p.move_hidden(&self.bar.tray.ids(), id, target);
                        self.save()?;
                    }
                }
            }
            "tray" => self.tray_change(value)?,
            "pinoutside" if self.bar.under_mouse() => self.tray_change(&format!("{value},end"))?,
            "ready" => self.sync_settings(),
            "window" => panel.window_command(value),
            "startup" => {
                if let Err(err) = crate::startup::set(value == "1") {
                    shell::message(parent, &err.to_string());
                }
                self.sync_settings();
            }
            "backup" | "restore" => {
                let save = key == "backup";
                if let Some(path) = shell::pick_file(parent, save, "Копия MyRustDock\0*.quay\0")
                {
                    let path = std::path::Path::new(&path);
                    if save {
                        match crate::backup::export(&self.p, path) {
                            Ok(()) => shell::message(parent, "Резервная копия сохранена."),
                            Err(e) => {
                                shell::message(parent, &format!("Не удалось создать копию. {e}"))
                            }
                        }
                    } else if unsafe {
                        MessageBoxW(parent,shell::wide("Заменить настройки и закрепления обеих панелей? Восстанавливайте только собственные копии.").as_ptr(),shell::wide("MyRustDock").as_ptr(),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)
                    } == IDYES
                    {
                        match crate::backup::restore(&self.p, path) {
                            Ok(p) => {
                                self.p = p;
                                self.skin = Skin::new();
                                self.save()?;
                            }
                            Err(e) => {
                                shell::message(parent, &format!("Копия не восстановлена. {e}"))
                            }
                        }
                    }
                }
            }
            "reset" => {
                self.context_reset(parent)?;
            }
            "add" => {
                if let Some(path) = shell::choose(parent) {
                    self.insert(Entry::custom(&path));
                    self.save()?;
                }
            }
            "icons" | "default_icon" => {
                let mut pt = POINT::default();
                unsafe {
                    GetCursorPos(&mut pt);
                }
                self.change_icon(parent, pt, value, key == "default_icon")?;
            }
            "divider" => {
                self.p.add_divider(self.p.items.len());
                self.save()?;
            }
            "move" => {
                if let Some((from, to)) = value
                    .split_once(',')
                    .and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?)))
                {
                    let n = self.p.items.len();
                    if from < n && to < n && from != to {
                        let e = self.p.items.remove(from);
                        self.p.items.insert(to, e);
                        self.save()?;
                    }
                }
            }
            "unpin" => {
                self.skin.invalidate_icon(value);
                let can_remove = self.p.items.iter().filter(|e| !e.divider()).count() > 1;
                self.p
                    .items
                    .retain(|e| e.key != value || (!can_remove && !e.divider()));
                self.save()?;
            }
            "pin" => {
                if let Some(w) = self.groups.get(value).and_then(|g| g.first()) {
                    self.insert(Entry::custom(&w.path));
                    self.save()?;
                }
            }
            _ => {
                if let Ok(n) = value.parse() {
                    if self.p.change(key, n) {
                        self.save()?;
                    }
                }
            }
        }
        Ok(())
    }
    fn context_reset(&mut self, parent: HWND) -> io::Result<()> {
        if unsafe {
            MessageBoxW(
                parent,
                shell::wide("Вернуть начальный порядок значков и оформление MyRustDock?").as_ptr(),
                shell::wide("MyRustDock").as_ptr(),
                MB_YESNO | MB_ICONQUESTION,
            )
        } == IDYES
        {
            self.skin = Skin::new();
            self.p = Profile::default();
            self.save()?;
        }
        Ok(())
    }
    fn pinned(&self, index: usize) -> Option<usize> {
        self.items
            .get(index)
            .and_then(|e| self.p.items.iter().position(|a| a.key == e.key))
    }
    fn insert(&mut self, entry: Entry) {
        if self.p.items.iter().any(|e| {
            e.key == entry.key
                || (e.args.is_empty()
                    && entry
                        .key
                        .strip_prefix("file:")
                        .is_some_and(|k| e.target.to_lowercase() == k))
                || (!entry.target.is_empty()
                    && e.target.eq_ignore_ascii_case(&entry.target)
                    && e.args == entry.args)
        }) {
            return;
        }
        let i = self
            .p
            .items
            .iter()
            .position(|e| e.divider())
            .unwrap_or(self.p.items.len());
        self.p.items.insert(i, entry);
    }
    fn tile_center(&self, t: &Tile) -> POINT {
        POINT {
            x: self.origin.x + self.canvas.w / 2 + t.center.round() as i32,
            y: self.origin.y + self.canvas.h
                - 2
                - (15. * self.scale + t.width * 0.5).round() as i32,
        }
    }
    fn click(&mut self, i: usize, new: bool) {
        let Some(e) = self.items.get(i).filter(|e| !e.divider()) else {
            return;
        };
        if let Some(group) = self.groups.get(&e.key).filter(|_| !new) {
            if let Some(w) = group.first() {
                if let Some(tile) = self.row.get(i) {
                    let at = self.tile_center(tile);
                    if self.effects.dock_click(w.hwnd, at, &self.p) {
                        self.next_scan =
                            Instant::now() + Duration::from_millis(self.p.genie_ms as u64 + 45);
                        return;
                    }
                }
                shell::activate(w.hwnd, true);
                return;
            }
        }
        if self.p.bounce {
            self.jump = Some((i, Instant::now()));
        }
        shell::launch(self.hwnd, e);
        self.next_scan = Instant::now();
    }
    fn change_icon(
        &mut self,
        owner: HWND,
        anchor: POINT,
        key: &str,
        reset: bool,
    ) -> io::Result<()> {
        use menu::IconChoice;
        let Some(i) = self
            .p
            .items
            .iter()
            .position(|e| e.key == key && !e.divider())
        else {
            return Ok(());
        };
        let choice = if reset {
            IconChoice::Original
        } else {
            match menu::icons(
                owner,
                &mut self.skin,
                &self.p,
                self.screen,
                anchor,
                &self.p.items[i],
            ) {
                Ok(v) => v,
                Err(err) => {
                    shell::message(owner, &format!("Не удалось сохранить иконку. {err}"));
                    return Ok(());
                }
            }
        };
        self.p.items[i].icon_path = match choice {
            IconChoice::Cancel => return Ok(()),
            IconChoice::Original => None,
            IconChoice::File(path) => Some(path),
        };
        self.skin.invalidate_icon(key);
        self.save()
    }
    fn context(&mut self, point: POINT) -> io::Result<bool> {
        let local_x = point.x - self.origin.x - self.canvas.w / 2;
        let i = hit(&self.row, local_x as f32, self.p.gap as f32 * self.scale);
        let center = i.map_or(point.x, |n| {
            self.origin.x + self.canvas.w / 2 + self.row[n].center.round() as i32
        });
        let anchor = POINT {
            x: center,
            y: self.origin.y + self.canvas.h
                - (self.row.iter().map(|t| t.width).fold(0., f32::max) + 20. * self.scale) as i32,
        };
        self.skin.draw(
            &mut self.pixels,
            Frame {
                p: &self.p,
                items: &self.items,
                row: &self.row,
                groups: &self.groups,
                scale: self.scale,
                hover: None,
                pressed: None,
                jump: None,
                drag: None,
            },
        );
        self.canvas.show(
            self.hwnd,
            self.origin.x,
            self.origin.y,
            &self.pixels,
            self.canvas.h,
            255,
        )?;
        let pinned = i.and_then(|idx| self.pinned(idx));
        let entry = i.and_then(|idx| self.items.get(idx)).cloned();
        let wins = entry
            .as_ref()
            .and_then(|e| self.groups.get(&e.key))
            .cloned()
            .unwrap_or_default();
        let cmd = match menu::show(
            self.hwnd,
            &mut self.skin,
            &self.p,
            menu::Context {
                item: entry.as_ref(),
                pinned: pinned.is_some(),
                wins: &wins,
                anchor,
                screen: self.screen,
            },
        ) {
            Ok(id) => id,
            Err(err) => {
                shell::message(self.hwnd, &err.to_string());
                0
            }
        };
        self.last_inside = Instant::now();
        self.dirty = true;
        match cmd {
            1 => {
                if let Some(i) = i {
                    self.click(i, true)
                }
                return Ok(true);
            }
            2 => {
                let Some(path) = shell::choose(self.hwnd) else {
                    return Ok(true);
                };
                let item = Entry::custom(&path);
                if let Some(at) = pinned.filter(|_| !self.p.items.iter().any(|e| e.key == item.key))
                {
                    self.skin.invalidate_icon(&self.p.items[at].key);
                    self.p.items[at] = item;
                }
            }
            6 => {
                if let Some(at) = pinned.filter(|&idx| self.p.items[idx].divider()) {
                    self.p.items.remove(at);
                }
            }
            7 => self
                .p
                .add_divider(pinned.map_or(self.p.items.len(), |idx| idx + 1)),
            3 => {
                if let Some(at) = pinned {
                    self.skin.invalidate_icon(&self.p.items[at].key);
                    self.p.items.remove(at);
                }
            }
            4 => {
                if let Some(entry) = entry {
                    self.insert(entry)
                }
            }
            13 => self.p.hide = !self.p.hide,
            22 => {
                crate::send(Event::Settings);
                return Ok(true);
            }
            26 => {
                if let Some(e) = entry.as_ref() {
                    self.change_icon(self.hwnd, anchor, &e.key, false)?;
                }
                return Ok(true);
            }
            25 => {
                if let Some(item) = entry.as_ref() {
                    shell::reveal(self.hwnd, item, &wins)
                }
                return Ok(true);
            }
            24 => {
                if !crate::system_actions::empty(self.hwnd) {
                    shell::message(self.hwnd, "Не удалось очистить корзину.")
                }
                self.bin_check = Instant::now();
                return Ok(true);
            }
            21 => return Ok(false),
            1000.. => {
                if let Some(w) = wins.get((cmd - 1000) as usize) {
                    shell::activate(w.hwnd, false);
                }
                return Ok(true);
            }
            _ => return Ok(true),
        }
        self.save()?;
        Ok(true)
    }
    pub fn handle(&mut self, ev: Event) -> io::Result<bool> {
        if self.suspended
            && matches!(
                ev,
                Event::Native(_)
                    | Event::BarMenu(_)
                    | Event::BarClick(_)
                    | Event::BarDown(_)
                    | Event::MoveDevice(..)
                    | Event::BarUp(_, _)
                    | Event::Panel(..)
                    | Event::Menu(_)
                    | Event::Down
                    | Event::Up
                    | Event::Middle
                    | Event::SelectPreview(..)
            )
        {
            return Ok(true);
        }
        if matches!(
            ev,
            Event::Panel(..)
                | Event::Settings
                | Event::Down
                | Event::BarDown(_)
                | Event::BarMenu(_)
        ) {
            self.bar.tray.cancel_menu();
        }
        self.dirty |= !matches!(ev, Event::TrayRegistration(_));
        match ev {
            Event::Rescan => {
                self.next_scan = self
                    .next_scan
                    .min(Instant::now() + Duration::from_millis(30));
            }
            Event::Reposition(reset) => self.bar.reposition(reset),
            Event::BarMenu(x) => self.bar.context(x),

            Event::TrayRegistration(m) => self.bar.tray.record(m),
            Event::Native(id) => {
                self.panels.hide();
                self.bar.tray.menu(id, &self.p);
            }
            Event::MoveDevice(id, target, after) => {
                if self.bar.tray.devices.items.iter().any(|d| d.id == id)
                    && crate::devices::move_widget(&mut self.p, id, &target, after)
                {
                    self.panels.hide();
                    self.save()?;
                }
            }
            Event::BarDown(x) => self.bar.down(x),
            Event::BarUp(x, y) => self.bar.up(x, y),
            Event::Tray(value) => self.tray_change(&value)?,
            Event::Panel(kind, x, y) => {
                if kind == "media" {
                    self.panels.media = self.bar.player.track.model();
                }

                if let Err(e) =
                    self.panels
                        .open(kind, x, y, &self.p, &self.bar.tray, &mut self.skin)
                {
                    shell::message(self.hwnd, &e.to_string())
                }
            }
            Event::Fly(text) => {
                if text == "device-refresh" {
                    self.bar.tray.devices.request();
                    return Ok(true);
                }
                if text == "device-hide" {
                    if let Some(id) = self.panels.device_id() {
                        self.p.hidden_devices.insert(id);
                        self.panels.hide();
                        self.save()?;
                    }
                    return Ok(true);
                }
                if text == "rescan" {
                    self.bar.tray.rescan();
                    return Ok(true);
                }
                if let Some(action) = text.strip_prefix("transport:") {
                    if matches!(action, "prev" | "next" | "toggle")
                        || action
                            .strip_prefix("seek:")
                            .is_some_and(|s| s.parse::<u32>().is_ok())
                    {
                        self.bar.player.command(action)
                    }
                    return Ok(true);
                }
                if let Some(id) = text.strip_prefix("native:").and_then(|v| v.parse().ok()) {
                    crate::send(Event::Native(id));
                    return Ok(true);
                }

                if let Some(value) = text.strip_prefix("tray:") {
                    self.tray_change(value)?
                } else if let Some(key) = text.strip_prefix("pinoutside:") {
                    if self.bar.under_mouse() {
                        self.tray_change(&format!("{key},end"))?
                    }
                } else {
                    self.panels
                        .command(&text, &self.p, &self.bar.tray, &mut self.skin)
                }
            }
            Event::BarClick(x) => self.bar.click(x),
            Event::Exit => return Ok(false),
            Event::Settings => {
                self.panels.hide();
                let test = self.ui_test;
                if self.settings.is_none() {
                    match crate::settings::Settings::new(false) {
                        Ok(panel) => self.settings = Some(panel),
                        Err(e) if test => return Err(io::Error::other(e.to_string())),
                        Err(e) => shell::message(
                            self.hwnd,
                            &format!("Не удалось открыть настройки. Проверьте WebView2. {e}"),
                        ),
                    }
                }
                if let Some(panel) = &self.settings {
                    if test {
                        use windows_sys::Win32::UI::WindowsAndMessaging::*;
                        if unsafe { GetWindowLongW(panel.hwnd(), GWL_STYLE) as u32 & WS_CAPTION }
                            != 0
                        {
                            return Err(io::Error::other("System caption still visible"));
                        }
                        for size in [ICON_SMALL, ICON_BIG] {
                            if unsafe { SendMessageW(panel.hwnd(), WM_GETICON, size as usize, 0) }
                                == 0
                            {
                                return Err(io::Error::other("Missing settings window icon"));
                            }
                        }
                    } else {
                        panel.show();
                    }
                    self.sync_settings();
                }
            }
            Event::Resize => {
                self.panels.resize();
                if let Some(panel) = &self.settings {
                    panel.resize();
                    panel.update(serde_json::json!({"frameMaximized":panel.maximized()}));
                }
            }
            Event::Setting(text) => self.setting(&text)?,
            Event::SelectPreview(x, y) => {
                if let Some(hwnd) = self.popup.select(x, y) {
                    self.effects.request_close(hwnd, &self.p);
                }
                self.next_scan = Instant::now();
            }
            Event::Screen => self.rebuild()?,
            Event::Menu(pt) => {
                self.popup.close();
                return self.context(pt);
            }
            Event::Drop(paths) => {
                for path in paths {
                    self.insert(Entry::custom(&path));
                }
                self.save()?;
            }
            Event::Down => self.press = self.hover.map(|i| (i, self.mouse)),
            Event::Cancel => {
                self.press = None;
                self.dragging = false;
            }
            Event::Middle => {
                if let Some(i) = self.hover {
                    self.click(i, true)
                }
            }
            Event::Up => {
                if let Some((i, _)) = self.press.take() {
                    if self.dragging {
                        self.dragging = false;
                        if let Some(from) = self.pinned(i) {
                            let to =
                                self.hover
                                    .and_then(|idx| self.pinned(idx))
                                    .unwrap_or_else(|| {
                                        if self.mouse < 0 {
                                            0
                                        } else {
                                            self.p.items.len() - 1
                                        }
                                    });
                            if to != from {
                                let moved = self.p.items.remove(from);
                                self.p.items.insert(to, moved);
                                self.save()?;
                            }
                        }
                    } else if self.hover == Some(i) {
                        self.click(i, false)
                    }
                }
            }
        }
        Ok(true)
    }
    fn refresh(&mut self, now: Instant) -> io::Result<()> {
        if now >= self.next_scan && self.press.is_none() {
            let groups = shell::grouped(&self.p.items, shell::windows());
            let changed = groups.keys().chain(self.groups.keys()).any(|k| {
                !self.p.items.iter().any(|e| e.key == *k)
                    && groups.contains_key(k) != self.groups.contains_key(k)
            });
            if self.groups != groups {
                self.dirty = true;
                self.groups = groups;
            }
            if changed {
                self.sync_settings();
            }
            if self.p.running && changed {
                self.rebuild()?;
            }
            if unsafe { IsWindowVisible(self.hwnd) } != 0
                && (self.p.opening || self.p.minimizing || self.p.closing)
            {
                let icons = self
                    .items
                    .iter()
                    .zip(&self.row)
                    .map(|(e, t)| (e.key.as_str(), (e, self.tile_center(t))))
                    .collect();
                self.effects.scan(&self.groups, &icons, &self.p);
            }
            self.next_scan = now + Duration::from_millis(420);
        }
        if now >= self.bin_check {
            let full = shell::full_bin();
            self.dirty |= self.skin.bin_full != full;
            self.skin.bin_full = full;
            self.bin_check = now + Duration::from_secs(5);
        }
        Ok(())
    }
    pub fn transitioning(&self) -> bool {
        self.effects.active()
    }
    pub fn tick(&mut self) -> io::Result<u32> {
        let now = Instant::now();

        let fullscreen = self.p.bar_fullscreen && crate::desktop::fullscreen();
        if fullscreen != self.suspended {
            self.suspended = fullscreen;
            self.bar.tray.cancel_menu();
            self.effects.reset();
            self.popup.close();
            self.panels.hide();
            self.press = None;
            self.hover = None;
            self.dragging = false;
            self.jump = None;
            self.bar.suspend();
            self.edge_delay = Default::default();
            self.next_scan = now;
            self.last_inside = now;
            self.last_frame = now;
            self.dirty = true;
            if self.p.hide {
                self.phase = 1.;
                self.hidden = 1.
            }
            unsafe {
                ShowWindow(
                    self.hwnd,
                    if fullscreen {
                        SW_HIDE
                    } else {
                        SW_SHOWNOACTIVATE
                    },
                );
            }
        }
        if fullscreen {
            self.effects.tick();
            return Ok(95);
        }

        let monitor =
            self.p.device_monitor && (self.p.island || self.settings.is_some()) && !self.ui_test;
        if self.bar.tray.devices.poll(now, monitor) {
            self.bar.tray.devices.arrange(&mut self.p);
            self.bar.invalidate();
            self.sync_settings();
            if self.panels.device_id().is_some() {
                self.panels.sync(&self.p, &self.bar.tray, &mut self.skin);
            }
        }
        if (self.p.island && self.p.bar_tray || self.settings.is_some()) && self.bar.tray.poll(now)
        {
            self.bar.refresh_icons();
            self.sync_settings();
            self.panels
                .refresh_tray(&self.p, &self.bar.tray, &mut self.skin);
        }
        if self
            .bar
            .player
            .poll(now, self.p.island && self.p.show_media)
        {
            self.bar.invalidate();
            self.panels.update_media(
                &self.bar.player.track,
                &self.p,
                &self.bar.tray,
                &mut self.skin,
            );
        }
        let revealing = self.panels.tick(
            &self.p,
            &self.bar.tray,
            &mut self.skin,
            self.bar.under_mouse(),
        );
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        if self.popup.discard_closed() {
            self.next_scan = now;
            self.dirty = true;
        }
        if !self.transitioning() {
            self.refresh(now)?;
            self.bar.tick(&self.p, &self.groups, now);
        }
        let effect = self.effects.tick();
        let mut pt = POINT::default();
        unsafe {
            GetCursorPos(&mut pt);
        }
        if self.popup.contains(pt) && self.press.is_none() {
            self.last_inside = now;
            return Ok(16);
        }
        let mx = pt.x - self.origin.x - self.canvas.w / 2;
        let above = self.screen.bottom - pt.y;
        let bounds = self
            .row
            .last()
            .map_or(0., |t| t.center + t.width * 0.5 + 14. * self.scale);
        let height = if self.hover.is_some() {
            self.p.max
        } else {
            self.p.size
        };
        let near_row =
            above >= 0 && above as f32 <= (height + self.p.edge + 26) as f32 * self.scale;
        let in_width = mx.abs() as f32 <= bounds;
        let inside = in_width && near_row && self.phase < 1.;
        let at_edge =
            in_width && crate::hide::near_edge(pt.y, self.screen.bottom, self.monitor_bottom);
        let wake = self.edge_delay.ready(
            at_edge && self.phase >= 1.,
            unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() },
            self.p.reveal_delay,
        ) || (at_edge && self.phase < 1.);
        if inside || wake || self.press.is_some() || self.popup.visible() || self.jump.is_some() {
            self.last_inside = now;
        }
        let hide = self.p.hide
            && !inside
            && !wake
            && self.press.is_none()
            && !self.popup.visible()
            && self.jump.is_none()
            && now.duration_since(self.last_inside) > Duration::from_millis(self.p.delay as u64);
        let previous = self.hidden;
        self.hidden = crate::hide::advance(&mut self.phase, hide, dt, self.p.speed);
        if self.hidden < 1.
            && (now >= self.next_raise
                || wake && previous == 1.
                || inside && self.hover.is_none() && self.hidden > 0.)
        {
            crate::desktop::keep_above(self.hwnd);
            self.next_raise = now + Duration::from_millis(280);
        }
        let mut animating = effect || self.phase > 0. && self.phase < 1.;
        self.dirty |= previous != self.hidden;
        if let Some((i, start)) = self.press {
            if (mx - start).abs() > 6 && self.pinned(i).is_some() {
                self.dragging = true;
            }
        }
        self.dirty |= self.dragging && self.mouse != mx;
        self.mouse = mx;
        let pointer = (inside && self.hidden < 0.3 && !self.dragging).then_some(mx as f32);
        let divs: Vec<_> = self.items.iter().map(Entry::divider).collect();
        let dest = targets(&self.p, &divs, self.scale, pointer);
        for (current, want) in self.widths.iter_mut().zip(dest) {
            let old = *current;
            animating |= approach(current, want, dt, if pointer.is_some() { 31. } else { 23. });
            self.dirty |= old != *current;
        }
        if self.dirty {
            self.row = position(&self.widths, self.p.gap as f32 * self.scale);
        }
        let hover = if (inside && self.hidden < 0.3) || self.dragging {
            hit(&self.row, mx as f32, self.p.gap as f32 * self.scale)
        } else {
            None
        };
        self.dirty |= hover != self.hover;
        self.hover = hover;
        let was_visible = self.popup.visible();
        if self.press.is_some()
            || self.hidden > 0.05
            || !self.p.previews
            || unsafe { IsWindowVisible(self.hwnd) } == 0
        {
            self.popup.close();
        } else {
            let wins = hover
                .and_then(|i| self.groups.get(&self.items[i].key))
                .map_or(&[][..], |g| g.as_slice());
            let placement = hover
                .map(|i| self.origin.x + self.canvas.w / 2 + self.row[i].center as i32)
                .and_then(|center| {
                    let bottom = self.origin.y + self.canvas.h
                        - ((self.p.max + 24) as f32 * self.scale) as i32;
                    crate::popup::placement(self.screen, center, bottom, wins.len(), self.scale)
                });
            self.popup.update(now, hover, wins, placement);
        }
        self.dirty |= was_visible != self.popup.visible();
        let mut jump = None;
        if let Some((i, start)) = self.jump {
            let t = now.duration_since(start).as_secs_f32();
            if t < 0.65 {
                jump = Some((
                    i,
                    (t * std::f32::consts::PI / 0.325).sin().abs() * (1. - t / 0.65) * 32.,
                ));
                animating = true;
            } else {
                self.jump = None
            }
            self.dirty = true;
        }
        if self.dirty {
            self.skin.draw(
                &mut self.pixels,
                Frame {
                    p: &self.p,
                    items: &self.items,
                    row: &self.row,
                    groups: &self.groups,
                    scale: self.scale,
                    hover: self.hover.filter(|_| !self.popup.visible()),
                    pressed: self.press.map(|t| t.0),
                    jump,
                    drag: self
                        .press
                        .filter(|_| self.dragging)
                        .map(|(i, _)| (i, mx as f32)),
                },
            );
            let distance = ((self.p.size + self.p.edge + 28) as f32 * self.scale).ceil();
            let y = self.origin.y + (distance * self.hidden).round() as i32;
            let visible = (self.screen.bottom - y).clamp(1, self.canvas.h);
            self.canvas.show(
                self.hwnd,
                self.origin.x,
                y,
                &self.pixels,
                visible,
                ((1. - self.hidden.powi(3)) * 255.) as u8,
            )?;
            self.dirty = false;
        }
        Ok(if revealing || animating || self.dragging {
            6
        } else if self.phase == 1. {
            16
        } else if inside {
            14
        } else {
            40
        })
    }
}
