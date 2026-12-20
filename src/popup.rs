use crate::{
    preview::{fit, place, Placement},
    shell::{self, Window},
};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

pub(crate) struct Thumbnail(pub(crate) isize);
impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            DwmUnregisterThumbnail(self.0);
        }
    }
}
pub(crate) fn thumbnail(dest: HWND, source: HWND, cell: RECT) -> Option<Thumbnail> {
    unsafe {
        let mut id = 0;
        if DwmRegisterThumbnail(dest, source, &mut id) < 0 {
            return None;
        }
        let handle = Thumbnail(id);
        let mut size = SIZE::default();
        if DwmQueryThumbnailSourceSize(id, &mut size) < 0 {
            return None;
        }
        let (w, h) = fit(
            (size.cx, size.cy),
            (cell.right - cell.left, cell.bottom - cell.top),
        );
        if w == 0 || h == 0 {
            return None;
        }
        let x = (cell.left + cell.right - w) / 2;
        let y = (cell.top + cell.bottom - h) / 2;
        let attrs = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
            rcDestination: RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            opacity: 255,
            fVisible: 1,
            ..Default::default()
        };
        (DwmUpdateThumbnailProperties(id, &attrs) >= 0).then_some(handle)
    }
}
thread_local! {static TITLES:RefCell<Vec<String>>=const{RefCell::new(Vec::new())};}
unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_LBUTTONUP => {
            crate::send(crate::Event::SelectPreview(
                lp as i16 as i32,
                (lp >> 16) as i16 as i32,
            ));
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut area = RECT::default();
            GetClientRect(hwnd, &mut area);
            let brush = CreateSolidBrush(0x00292524);
            FillRect(dc, &area, brush);
            DeleteObject(brush);
            let prev = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00ffffff);
            TITLES.with(|list| {
                let list = list.borrow();
                for (i, title) in list.iter().enumerate() {
                    let mut r = cell(area.right, area.bottom, list.len(), i);
                    let mut close = close_box(r);
                    r.right = close.left - 3;
                    let brush = CreateSolidBrush(0x00454bdf);
                    let prev_brush = SelectObject(dc, brush);
                    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
                    let pad = ((close.bottom - close.top) / 6).max(1);
                    Ellipse(
                        dc,
                        close.left + pad,
                        close.top + pad,
                        close.right - pad,
                        close.bottom - pad,
                    );
                    SelectObject(dc, pen);
                    SelectObject(dc, prev_brush);
                    DeleteObject(brush);
                    DrawTextW(
                        dc,
                        shell::wide("×").as_mut_ptr(),
                        -1,
                        &mut close,
                        DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
                    );
                    r.bottom = r.top - 1;
                    r.top = 2;
                    let mut text = shell::wide(title);
                    DrawTextW(
                        dc,
                        text.as_mut_ptr(),
                        -1,
                        &mut r,
                        DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }
            });
            SelectObject(dc, prev);
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
fn cell(w: i32, h: i32, n: usize, i: usize) -> RECT {
    let col = (w - 12) / n as i32;
    let left = 6 + i as i32 * col;
    RECT {
        left: left + 4,
        right: left + col - 4,
        top: h / 5,
        bottom: h - 9,
    }
}
fn close_box(tile: RECT) -> RECT {
    let size = (tile.top - 2).clamp(14, 36).min(tile.right - tile.left);
    let top = (tile.top - size) / 2;
    RECT {
        left: tile.right - size,
        top,
        right: tile.right,
        bottom: top + size,
    }
}
fn select_at(w: i32, h: i32, count: usize, x: i32, y: i32) -> Option<(usize, bool)> {
    (0..count).find_map(|i| {
        let area = cell(w, h, count, i);
        let close = close_box(area);
        let inside = (area.left..area.right).contains(&x) && (0..area.bottom).contains(&y);
        inside.then_some((i, x >= close.left && (close.top..close.bottom).contains(&y)))
    })
}
fn create() -> HWND {
    unsafe {
        let h = GetModuleHandleW(null());
        let class = w!("QuayDock.WindowPreviews");
        let wc = WNDCLASSW {
            hInstance: h,
            lpszClassName: class,
            lpfnWndProc: Some(popup_proc),
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            ..Default::default()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class,
            null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            h,
            null(),
        )
    }
}
pub fn round(hwnd: HWND, w: i32, h: i32, diameter: i32) {
    unsafe {
        let r = CreateRoundRectRgn(0, 0, w + 1, h + 1, diameter, diameter);
        if !r.is_null() && SetWindowRgn(hwnd, r, 1) == 0 {
            DeleteObject(r);
        }
    }
}
#[derive(Default)]
pub struct Popup {
    hwnd: HWND,
    thumbs: Vec<Thumbnail>,
    targets: Vec<HWND>,
    rect: Option<Placement>,
    pending: Option<(usize, Instant)>,
    last_hover: Option<Instant>,
}
impl Drop for Popup {
    fn drop(&mut self) {
        self.close();
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}
impl Popup {
    pub fn close(&mut self) {
        if self.rect.take().is_some() {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.targets.clear();
        self.thumbs.clear();
        self.pending = None;
        self.last_hover = None;
    }
    pub fn visible(&self) -> bool {
        self.rect.is_some()
    }
    pub fn discard_closed(&mut self) -> bool {
        if self
            .targets
            .iter()
            .any(|&window| unsafe { IsWindow(window) == 0 })
        {
            self.close();
            return true;
        }
        false
    }
    pub fn contains(&self, pt: POINT) -> bool {
        self.rect
            .is_some_and(|r| pt.x >= r.x && pt.x < r.x + r.w && pt.y >= r.y && pt.y < r.y + r.h + 9)
    }
    pub fn select(&mut self, x: i32, y: i32) -> Option<HWND> {
        let r = self.rect?;
        let (i, close) = select_at(r.w, r.h, self.targets.len(), x, y)?;
        let hwnd = self.targets[i];
        self.close();
        if close {
            return Some(hwnd);
        }
        shell::activate(hwnd, false);
        None
    }
    pub fn update(
        &mut self,
        now: Instant,
        hover: Option<usize>,
        windows: &[Window],
        placement: Option<Placement>,
    ) {
        if self.discard_closed() {
            return;
        }
        let Some(i) = hover else {
            if self
                .last_hover
                .is_some_and(|t| now.duration_since(t) > Duration::from_millis(160))
            {
                self.close();
            }
            return;
        };
        if windows.is_empty() {
            self.close();
            return;
        }
        if self.pending.map(|(idx, _)| idx) != Some(i) {
            self.close();
            self.pending = Some((i, now));
        }
        self.last_hover = Some(now);
        if self
            .pending
            .is_some_and(|(_, t)| now.duration_since(t) < Duration::from_millis(300))
        {
            return;
        }
        let Some(r) = placement else { return };
        if self.rect == Some(r)
            && self
                .targets
                .iter()
                .copied()
                .eq(windows.iter().take(4).map(|w| w.hwnd))
        {
            let changed = TITLES.with(|t| {
                !t.borrow()
                    .iter()
                    .map(|title| title.trim_start_matches("↗ "))
                    .eq(windows.iter().take(4).map(|w| w.title.as_str()))
            });
            if !changed {
                return;
            }
        }
        if !self.show(windows, r, true) {
            self.close();
        }
    }
    fn show(&mut self, wins: &[Window], r: Placement, visible: bool) -> bool {
        if self.hwnd.is_null() {
            self.hwnd = create();
        }
        if self.hwnd.is_null() {
            return false;
        }
        self.thumbs.clear();
        self.targets.clear();
        let n = wins.len().min(4);
        let mut titles = vec![];
        unsafe {
            SetWindowPos(self.hwnd, HWND_TOPMOST, r.x, r.y, r.w, r.h, SWP_NOACTIVATE);
        }
        round(self.hwnd, r.w, r.h, 24);
        for (i, w) in wins.iter().take(n).enumerate() {
            let title = if let Some(t) = thumbnail(self.hwnd, w.hwnd, cell(r.w, r.h, n, i)) {
                self.thumbs.push(t);
                w.title.clone()
            } else {
                format!("↗ {}", w.title)
            };
            titles.push(title);
            self.targets.push(w.hwnd);
        }
        TITLES.with(|l| *l.borrow_mut() = titles);
        self.rect = Some(r);
        unsafe {
            if visible {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            InvalidateRect(self.hwnd, null(), 0);
        }
        true
    }
}
pub fn placement(
    screen: RECT,
    center: i32,
    bottom: i32,
    n: usize,
    scale: f32,
) -> Option<Placement> {
    place(
        Placement {
            x: screen.left,
            y: screen.top,
            w: screen.right - screen.left,
            h: screen.bottom - screen.top,
        },
        center,
        bottom,
        n,
        scale.clamp(0.8, 1.8),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn close_button_only_closes_its_own_preview() {
        for count in 1..=4 {
            let w = 212 * count as i32 + 12;
            for i in 0..count {
                let tile = cell(w, 162, count, i);
                assert_eq!(
                    select_at(w, 162, count, tile.right - 10, 15),
                    Some((i, true))
                );
                assert_eq!(
                    select_at(w, 162, count, tile.right - 10, 95),
                    Some((i, false))
                );
                assert_eq!(select_at(w, 162, count, tile.left, 15), Some((i, false)));
            }
            assert_eq!(select_at(w, 162, count, w, 0), None);
        }
    }
    #[test]
    fn dwm_can_register_and_release_a_local_window() {
        let mut popup = Popup::default();
        let source = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Test"),
                WS_POPUP,
                0,
                0,
                400,
                225,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        assert!(!source.is_null());
        let window = Window {
            hwnd: source,
            ..Default::default()
        };
        assert!(popup.show(
            &[window],
            Placement {
                x: 20,
                y: 20,
                w: 224,
                h: 162
            },
            false
        ));
        let count = popup.thumbs.len();
        unsafe {
            DestroyWindow(source);
        }
        popup.update(Instant::now(), None, &[], None);
        assert!(!popup.visible());
        popup.close();
        assert!(popup.thumbs.is_empty() && !popup.visible());
        assert_eq!(count, 1);
    }
}
