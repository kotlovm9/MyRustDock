use crate::{
    profile::{Entry, Profile},
    shell::Window,
    skin::Skin,
    surface::Surface,
};
use image::RgbaImage;
use std::{
    io,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

#[derive(Clone)]
struct Row {
    id: i32,
    label: String,
    glyph: char,
    thumb: Option<RgbaImage>,
    checked: bool,
    line: bool,
}
fn rows(p: &Profile, item: Option<&Entry>, pinned: bool, wins: &[Window]) -> Vec<Row> {
    let mut list = vec![];
    let mut add = |id, label: String, glyph, line| {
        list.push(Row {
            id,
            label,
            glyph,
            line,
            thumb: None,
            checked: id == 13 && p.hide,
        })
    };
    if let Some(e) = item.filter(|e| !e.divider()) {
        add(1, format!("Открыть «{}»", e.label), '\u{e8a7}', false);
        if e.key == "trash" {
            add(23, "Очистить корзину".into(), '\u{e74d}', false);
        }
        for (i, win) in wins.iter().enumerate() {
            add(1000 + i as i32, win.title.clone(), '\u{e737}', i == 0);
        }
        if e.can_reveal() {
            add(25, "Открыть папку программы".into(), '\u{e8b7}', false);
        }
        if pinned {
            add(2, "Заменить ярлык…".into(), '\u{e8ab}', true);
            add(26, "Иконки…".into(), '\u{e91b}', false);
            if p.items.iter().filter(|e| !e.divider()).count() > 1 {
                add(3, "Открепить".into(), '\u{e77a}', false);
            }
        } else {
            add(4, "Закрепить в доке".into(), '\u{e718}', true);
        }
    }
    if item.is_some_and(Entry::divider) {
        add(6, "Убрать разделитель".into(), '\u{e74d}', false);
    }
    add(7, "Добавить разделитель".into(), '\u{e948}', item.is_some());
    add(13, "Автоскрытие".into(), '\u{e70d}', false);
    add(22, "Настройки MyRustDock…".into(), '\u{e713}', false);
    add(21, "Выйти из MyRustDock".into(), '\u{e7e8}', true);
    list
}

pub enum IconChoice {
    Cancel,
    Original,
    File(String),
}

fn choice(id: i32, label: &str, glyph: char, image: Option<RgbaImage>) -> Row {
    Row {
        id,
        label: label.into(),
        glyph,
        thumb: image,
        checked: false,
        line: false,
    }
}
fn icon_options(e: &Entry, recent: &[(String, RgbaImage)]) -> Vec<Row> {
    let mut original = e.clone();
    original.icon_path = None;
    let mut options = vec![
        choice(1, "Загрузить PNG, ICO или JPG…", '\u{e8e5}', None),
        choice(2, "Из программы или ярлыка…", '\u{e8b7}', None),
        choice(
            3,
            "Исходная иконка",
            ' ',
            Some(crate::skin::icon(&original)),
        ),
    ];
    options[2].checked = e.icon_path.is_none();
    for (i, (path, img)) in recent.iter().enumerate() {
        let mut row = choice(
            10 + i as i32,
            &format!("Моя иконка {}", i + 1),
            ' ',
            Some(img.clone()),
        );
        row.line = i == 0;
        row.checked = e.icon_path.as_deref() == Some(path);
        options.push(row);
    }
    options.push(choice(0, "Отмена", '\u{e711}', None));
    options
}
pub fn icons(
    owner: HWND,
    skin: &mut Skin,
    p: &Profile,
    screen: RECT,
    anchor: POINT,
    e: &Entry,
) -> io::Result<IconChoice> {
    use crate::{icons, shell, surface};
    use std::path::Path;
    let root = crate::profile::file().with_file_name("Icons");
    let recent = icons::recent(&root);
    let cmd = select(owner, skin, p, screen, anchor, icon_options(e, &recent))?;
    let (image, failure) = match cmd {
        1 => {
            let Some(path) = shell::choose_icon(owner) else {
                return Ok(IconChoice::Cancel);
            };
            (
                icons::read(Path::new(&path)),
                "Выберите PNG, ICO или JPEG до 32 МБ с размерами до 4096 × 4096 пикселей.",
            )
        }
        2 => {
            let Some(path) = shell::choose(owner) else {
                return Ok(IconChoice::Cancel);
            };
            (
                surface::system_icon(&path),
                "У выбранного файла нет доступной иконки.",
            )
        }
        3 => return Ok(IconChoice::Original),
        10.. => {
            return Ok(recent
                .get((cmd - 10) as usize)
                .map_or(IconChoice::Cancel, |(path, _)| {
                    IconChoice::File(path.clone())
                }))
        }
        _ => return Ok(IconChoice::Cancel),
    };
    let Some(image) = image else {
        shell::message(owner, failure);
        return Ok(IconChoice::Cancel);
    };
    let confirm = vec![
        choice(1, "Применить иконку", ' ', Some(image.clone())),
        choice(0, "Отмена", '\u{e711}', None),
    ];
    if select(owner, skin, p, screen, anchor, confirm)? == 1 {
        Ok(IconChoice::File(icons::store(&root, &image)?))
    } else {
        Ok(IconChoice::Cancel)
    }
}

const WINDOW_ROWS: usize = 5;
fn page(rows: &[Row], offset: usize) -> Vec<Row> {
    let mut visible = Vec::new();
    for row in rows {
        if row.id >= 1000 {
            let index = (row.id - 1000) as usize;
            if !(offset..offset + WINDOW_ROWS).contains(&index) {
                continue;
            }
        }
        visible.push(row.clone());
    }
    visible
}
struct Layout {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    pad: i32,
    step: i32,
}
impl Layout {
    fn new(screen: RECT, anchor: POINT, n: i32, dpi: f32) -> Self {
        let scale = dpi
            .min((screen.bottom - screen.top - 16) as f32 / (n * 35 + 32) as f32)
            .min((screen.right - screen.left - 16) as f32 / 310.);
        let pad = (16. * scale) as i32;
        let step = (35. * scale) as i32;
        let h = step * n + 2 * pad;
        let w = (310. * scale) as i32;
        Self {
            x: (anchor.x - w / 2).clamp(screen.left + 6, screen.right - w - 6),
            y: (anchor.y - h - 4).clamp(screen.top + 6, screen.bottom - h - 6),
            w,
            h,
            pad,
            step,
        }
    }
    fn hit(&self, pt: POINT) -> Option<usize> {
        let x = pt.x - self.x;
        let y = pt.y - self.y;
        ((self.pad..self.w - self.pad).contains(&x) && (self.pad..self.h - self.pad).contains(&y))
            .then(|| ((y - self.pad) / self.step) as usize)
    }
    fn paint(
        &self,
        skin: &mut Skin,
        p: &Profile,
        rows: &[Row],
        selected: Option<usize>,
    ) -> io::Result<RgbaImage> {
        let scale = self.step as f32 / 35.;
        let mut theme = p.clone();
        theme.opacity = 82 + p.opacity * 16 / 100;
        let cap = (31. * scale) as i32;
        let glass = skin.background(self.w, 2 * cap + 1, &theme);
        let mut img = RgbaImage::from_fn(self.w as u32, self.h as u32, |x, y| {
            let k = y as i32;
            let sy = if k < cap {
                k
            } else if k >= self.h - cap {
                2 * cap + 1 - (self.h - k)
            } else {
                cap
            };
            *glass.get_pixel(x, sy as u32)
        });
        let mut text = Surface::new(self.w - 2 * self.step - 2 * self.pad, self.step)?;
        let mut icon = Surface::new(self.step, self.step)?;
        for (i, r) in rows.iter().enumerate() {
            let top = self.pad + self.step * i as i32;
            let active = Some(i) == selected;
            if r.line && !active && selected != i.checked_sub(1) {
                for x in 2 * self.pad..self.w - 2 * self.pad {
                    mix(
                        &mut img.get_pixel_mut(x as u32, top as u32).0,
                        if p.dark { 255 } else { 0 },
                        39,
                    );
                }
            }
            if active {
                let radius = self.pad as f32 * 0.62;
                for y in 1..self.step - 1 {
                    let dy = (radius - y.min(self.step - 1 - y) as f32).max(0.);
                    let dx = (radius - (radius * radius - dy * dy).sqrt()).round() as i32;
                    for x in self.pad + dx..self.w - self.pad - dx {
                        mix(
                            &mut img.get_pixel_mut(x as u32, (top + y) as u32).0,
                            if p.dark { 255 } else { 0 },
                            if p.dark { 43 } else { 24 },
                        );
                    }
                }
            }
            if let Some(thumb) = &r.thumb {
                let pad = (self.step - thumb.width() as i32) / 2;
                crate::skin::blit(&mut img, thumb, self.pad + pad, top + pad, 255);
            }
            let ink = if p.dark { 250 } else { 25 };
            let mut write = |surface: &mut Surface, x: i32, s: &str, face: &str| {
                let mask = surface.text_mask(s, (15. * scale).round() as i32, face);
                for (k, a) in mask.into_iter().enumerate().filter(|(_, a)| *a > 0) {
                    mix(
                        &mut img
                            .get_pixel_mut(
                                (x + k as i32 % surface.w) as u32,
                                (top + k as i32 / surface.w) as u32,
                            )
                            .0,
                        ink,
                        a,
                    );
                }
            };
            if r.thumb.is_none() {
                write(
                    &mut icon,
                    self.pad + (9. * scale) as i32,
                    &r.glyph.to_string(),
                    "Segoe MDL2 Assets",
                );
            }
            write(&mut text, self.pad + self.step, &r.label, "Segoe UI");
            if r.checked {
                write(
                    &mut icon,
                    self.w - self.step - self.pad,
                    "\u{e73e}",
                    "Segoe MDL2 Assets",
                );
            }
        }
        Ok(img)
    }
}
fn mix(pixel: &mut [u8; 4], ink: u8, a: u8) {
    for (v, color) in pixel.iter_mut().zip([ink, ink, ink, 255]) {
        *v = ((u32::from(*v) * u32::from(255 - a) + u32::from(color) * u32::from(a)) / 255) as u8;
    }
}

struct Popup(HWND);
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            if GetCapture() == self.0 {
                ReleaseCapture();
            }
            DestroyWindow(self.0);
        }
    }
}
pub struct Context<'a> {
    pub item: Option<&'a Entry>,
    pub pinned: bool,
    pub wins: &'a [Window],
    pub anchor: POINT,
    pub screen: RECT,
}
pub fn show(owner: HWND, skin: &mut Skin, p: &Profile, c: Context<'_>) -> io::Result<i32> {
    select(
        owner,
        skin,
        p,
        c.screen,
        c.anchor,
        rows(p, c.item, c.pinned, c.wins),
    )
}

fn select(
    owner: HWND,
    skin: &mut Skin,
    p: &Profile,
    screen: RECT,
    anchor: POINT,
    mut all: Vec<Row>,
) -> io::Result<i32> {
    let mut offset = 0usize;
    let max_offset = all
        .iter()
        .filter(|r| r.id >= 1000)
        .count()
        .saturating_sub(WINDOW_ROWS);
    let mut entries = page(&all, offset);
    let layout = Layout::new(
        screen,
        anchor,
        entries.len() as i32,
        unsafe { GetDpiForWindow(owner) }.max(96) as f32 / 96.,
    );
    // Resize once per menu rather than for every hover change.
    let side = (layout.step * 4 / 5).max(1) as u32;
    for row in &mut entries {
        if let Some(img) = row.thumb.as_mut() {
            *img = image::imageops::resize(img, side, side, image::imageops::FilterType::Lanczos3)
        }
    }
    let mut canvas = Surface::new(layout.w, layout.h)?;
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("STATIC"),
            null(),
            WS_POPUP,
            layout.x,
            layout.y,
            layout.w,
            layout.h,
            owner,
            null_mut(),
            null_mut(),
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let _popup = Popup(hwnd);
        let mut selected = None;
        let mut pressed = None;
        let mut dirty = true;
        loop {
            if dirty {
                let image = layout.paint(skin, p, &entries, selected)?;
                canvas.show(hwnd, layout.x, layout.y, &image, layout.h, 255)?;
                dirty = false;
                if IsWindowVisible(hwnd) == 0 {
                    ShowWindow(hwnd, SW_SHOW);
                    SetForegroundWindow(hwnd);
                    SetFocus(hwnd);
                    SetCapture(hwnd);
                }
            }
            if GetCapture() != hwnd || GetForegroundWindow() != hwnd || IsWindowVisible(hwnd) == 0 {
                break;
            }
            let mut msg = MSG::default();
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                MsgWaitForMultipleObjectsEx(0, null(), 80, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                continue;
            }
            if msg.message == WM_QUIT {
                PostQuitMessage(msg.wParam as i32);
                break;
            }
            let old = selected;
            let mut activate = None;
            match msg.message {
                WM_MOUSEWHEEL if max_offset > 0 => {
                    let delta = (msg.wParam >> 16) as i16;
                    offset = if delta < 0 {
                        (offset + 1).min(max_offset)
                    } else {
                        offset.saturating_sub(1)
                    };
                    entries = page(&all, offset);
                    pressed = None;
                    dirty = true;
                }
                WM_MOUSEMOVE => selected = layout.hit(msg.pt),
                WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                    pressed = layout.hit(msg.pt);
                    if pressed.is_none() {
                        break;
                    }
                    selected = pressed;
                }
                WM_LBUTTONUP | WM_RBUTTONUP => {
                    activate = pressed.filter(|&i| Some(i) == layout.hit(msg.pt));
                    if activate.is_none() {
                        break;
                    }
                }
                WM_KEYDOWN => match msg.wParam as u16 {
                    VK_ESCAPE => break,
                    VK_DOWN => selected = Some(selected.map_or(0, |i| (i + 1) % entries.len())),
                    VK_UP => {
                        selected = Some((selected.unwrap_or(0) + entries.len() - 1) % entries.len())
                    }
                    VK_RETURN | VK_SPACE => activate = selected,
                    _ => {}
                },
                WM_CLOSE | WM_CANCELMODE | WM_DISPLAYCHANGE | WM_MBUTTONDOWN => {
                    if msg.hwnd != hwnd {
                        DispatchMessageW(&msg);
                    }
                    break;
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if let Some(i) = activate {
                if entries[i].id != 23 {
                    return Ok(entries[i].id);
                }
                // A second click at the original position must cancel, never empty the bin.
                all[0].label = "Да, очистить корзину".into();
                all[0].glyph = '\u{e74d}';
                all[0].id = 24;
                all[1].label = "Отмена".into();
                all[1].glyph = '\u{e711}';
                all[1].id = 0;
                entries = page(&all, offset);
                selected = Some(1);
                pressed = None;
                dirty = true;
            }
            dirty |= selected != old;
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn program_locations_are_available_on_both_kinds_of_shortcuts() {
        let p = Profile::default();
        for pinned in [true, false] {
            let has_location =
                |e: Option<&Entry>| rows(&p, e, pinned, &[]).iter().any(|r| r.id == 25);
            assert!(has_location(Some(&p.items[9])));
            assert!(!has_location(None));
            for e in p.items.iter().filter(|e| e.divider() || e.key == "trash") {
                assert!(!has_location(Some(e)))
            }
        }
    }
    #[test]
    fn stays_on_screen_and_padding_is_inert() {
        let bounds = RECT {
            left: -1280,
            top: 0,
            right: 0,
            bottom: 720,
        };
        for x in [-1280, -640, -1] {
            let m = Layout::new(bounds, POINT { x, y: 700 }, 8, 1.5);
            assert!(m.x >= -1280 && m.x + m.w <= 0 && m.y >= 0 && m.y + m.h <= 700);
            assert_eq!(
                m.hit(POINT {
                    x: m.x + 20,
                    y: m.y + 2
                }),
                None
            );
            assert_eq!(
                m.hit(POINT {
                    x: m.x + m.w / 2,
                    y: m.y + m.h - m.pad - m.step / 2
                }),
                Some(7)
            );
        }
    }
    #[test]
    fn menu_frame_is_rounded_and_interactive() {
        let mut skin = Skin::new();
        for dark in [false, true] {
            let p = Profile {
                dark,
                ..Default::default()
            };
            let entries = rows(&p, Some(&p.items[9]), true, &[]);
            let layout = Layout::new(
                RECT {
                    right: 1280,
                    bottom: 720,
                    ..Default::default()
                },
                POINT { x: 700, y: 560 },
                entries.len() as i32,
                1.,
            );
            let mut panel = layout.paint(&mut skin, &p, &entries, Some(5)).unwrap();
            assert_eq!(panel.get_pixel(0, 0)[3], 0);
            assert!(panel.get_pixel(50, 100)[3] > 195);
            assert_ne!(panel.get_pixel(220, 25), panel.get_pixel(220, 200));
            if let Ok(dir) = std::env::var("QUAYDOCK_RENDER_DIR") {
                for px in panel.pixels_mut() {
                    px.0.swap(0, 2);
                    let a = px[3] as u32;
                    for c in &mut px.0[..3] {
                        *c = (*c as u32 * 255).checked_div(a).unwrap_or(0).min(255) as u8;
                    }
                }
                panel
                    .save(std::path::Path::new(&dir).join(format!("menu-{dark}.png")))
                    .unwrap();
            }
        }
    }
    #[test]
    fn scrolling_preserves_command_ids() {
        let p = Profile::default();
        let wins = vec![Window::default(); 15];
        let list = rows(&p, Some(&p.items[0]), true, &wins);
        let ids: Vec<_> = page(&list, 10).iter().map(|r| r.id).collect();
        assert_eq!(&ids[1..6], &[1010, 1011, 1012, 1013, 1014]);
        assert_eq!(ids.last(), Some(&21));
    }
    #[test]
    fn commands_match_pinning_and_autohide() {
        let p = Profile::default();
        for pinned in [true, false] {
            let r = rows(&p, Some(&p.items[1]), pinned, &[]);
            assert!(r.iter().any(|a| a.id == if pinned { 3 } else { 4 }));
            assert!(!r.iter().any(|a| a.id == 5));
            assert!(r.iter().any(|a| a.id == 22));
            assert!(r.iter().any(|a| a.id == 13 && a.checked));
        }
    }
}
#[test]
fn separate_icon_menu_preserves_shortcut_command() {
    let p = Profile::default();
    let item = Some(&p.items[0]);
    let entries = rows(&p, item, true, &[]);
    assert!(entries
        .iter()
        .any(|e| e.id == 2 && e.label.contains("ярлык")));
    assert!(entries
        .iter()
        .any(|e| e.id == 26 && e.label.contains("Иконки")));
    for r in [
        rows(&p, item, false, &[]),
        rows(&p, None, false, &[]),
        rows(&p, p.items.iter().find(|e| e.divider()), true, &[]),
    ] {
        assert!(!r.iter().any(|e| e.id == 26));
    }
}
