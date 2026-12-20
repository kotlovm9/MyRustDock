use crate::shell::wide;
use image::RgbaImage;
use std::{io, mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    data: *mut u8,
    pub w: i32,
    pub h: i32,
}
impl Surface {
    pub fn new(w: i32, h: i32) -> io::Result<Self> {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() {
                DeleteDC(dc);
                return Err(io::Error::last_os_error());
            }
            let old = SelectObject(dc, bmp);
            Ok(Self {
                dc,
                bmp,
                old,
                data: bits.cast(),
                w,
                h,
            })
        }
    }
    fn bytes(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.data, (self.w * self.h * 4) as usize) }
    }
    pub fn text_mask(&mut self, text: &str, size: i32, face: &str) -> Vec<u8> {
        unsafe {
            let font = CreateFontW(
                -size,
                0,
                0,
                0,
                500,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                wide(face).as_ptr(),
            );
            let old = SelectObject(self.dc, font);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, 0xffffff);
            self.bytes().fill(0);
            let mut area = RECT {
                right: self.w,
                bottom: self.h,
                ..Default::default()
            };
            DrawTextW(
                self.dc,
                wide(text).as_mut_ptr(),
                -1,
                &mut area,
                DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            );
            GdiFlush();
            SelectObject(self.dc, old);
            DeleteObject(font);
            self.bytes()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|v| v[0])
                .collect()
        }
    }
    pub fn show(
        &mut self,
        hwnd: HWND,
        x: i32,
        y: i32,
        frame: &RgbaImage,
        visible_height: i32,
        alpha: u8,
    ) -> io::Result<()> {
        self.bytes().copy_from_slice(frame.as_raw());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = unsafe {
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &POINT { x, y },
                &SIZE {
                    cx: self.w,
                    cy: visible_height,
                },
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
#[test]
fn loads_native_large_shell_icon() {
    let path = std::env::var("WINDIR").unwrap() + r"\explorer.exe";
    unsafe {
        windows_sys::Win32::System::Com::CoInitializeEx(std::ptr::null(), 2);
    }
    let img = system_icon(&path).unwrap();
    assert!(img.width() >= 128, "{}", img.width());
    assert!(img.pixels().any(|p| p[3] > 0));
    unsafe {
        windows_sys::Win32::System::Com::CoUninitialize();
    }
}
fn large_icon(path: &str) -> Option<RgbaImage> {
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::SIZE,
            UI::Shell::{
                IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK,
                SIIGBF_ICONONLY,
            },
        },
    };
    unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide(path).as_ptr()), None).ok()?;
        let bitmap = item
            .GetImage(
                SIZE { cx: 256, cy: 256 },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?
            .0;
        let result = read_icon(bitmap);
        DeleteObject(bitmap);
        result
    }
}
unsafe fn read_icon(bitmap: HBITMAP) -> Option<RgbaImage> {
    let mut bm = BITMAP::default();
    if GetObjectW(
        bitmap,
        size_of::<BITMAP>() as i32,
        (&mut bm as *mut BITMAP).cast(),
    ) == 0
    {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight);
    if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut img = RgbaImage::new(w as u32, h as u32);
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return None;
    }
    let rows = GetDIBits(
        dc,
        bitmap,
        0,
        h as u32,
        img.as_mut_ptr().cast(),
        &mut info,
        DIB_RGB_COLORS,
    );
    DeleteDC(dc);
    if rows != h || !img.pixels().any(|p| p[3] > 0) {
        return None;
    }
    if img.pixels().any(|p| p.0[..3].iter().any(|&c| c > p[3])) {
        for p in img.pixels_mut() {
            let a = p[3] as u16;
            for c in &mut p.0[..3] {
                *c = ((*c as u16 * a + 127) / 255) as u8
            }
        }
    }
    Some(img)
}
pub fn system_icon(path: &str) -> Option<RgbaImage> {
    if let Some(icon) = large_icon(path) {
        return Some(icon);
    }
    unsafe {
        let mut info = SHFILEINFOW::default();
        if SHGetFileInfoW(
            wide(path).as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        ) == 0
        {
            return None;
        }
        let Ok(mut canvas) = Surface::new(32, 32) else {
            DestroyIcon(info.hIcon);
            return None;
        };
        canvas.bytes().fill(0);
        let ok = DrawIconEx(
            canvas.dc,
            0,
            0,
            info.hIcon,
            32,
            32,
            0,
            null_mut(),
            DI_NORMAL,
        );
        GdiFlush();
        DestroyIcon(info.hIcon);
        if ok == 0 || canvas.bytes().as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            return None;
        }
        RgbaImage::from_raw(32, 32, canvas.bytes().to_vec())
    }
}
pub fn label(text: &str, scale: f32) -> Option<RgbaImage> {
    unsafe {
        let mut s = Surface::new((340. * scale) as i32, (36. * scale) as i32).ok()?;
        let font = CreateFontW(
            -(15. * scale).round() as i32,
            0,
            0,
            0,
            500,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            ANTIALIASED_QUALITY as u32,
            0,
            wide("Segoe UI").as_ptr(),
        );
        let old = SelectObject(s.dc, font);
        SetBkMode(s.dc, TRANSPARENT as i32);
        SetTextColor(s.dc, 0xffffff);
        let mut name = wide(text);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: s.w,
            bottom: s.h,
        };
        let flags = DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS;
        DrawTextW(s.dc, name.as_mut_ptr(), -1, &mut rect, flags | DT_CALCRECT);
        let width = (rect.right + (26. * scale) as i32).clamp(1, s.w);
        rect.right = width;
        rect.bottom = s.h;
        s.bytes().fill(0);
        DrawTextW(s.dc, name.as_mut_ptr(), -1, &mut rect, flags);
        GdiFlush();
        SelectObject(s.dc, old);
        DeleteObject(font);
        let (stride, height) = (s.w, s.h);
        let data = s.bytes();
        let mut img = RgbaImage::new(width as u32, height as u32);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let dx = (x as f32 + 0.5 - width as f32 / 2.).abs() - width as f32 / 2.;
            let dy = (y as f32 + 0.5 - height as f32 / 2.).abs() - height as f32 / 2.;
            let r = 10. * scale;
            let d = (dx + r).max(0.).hypot((dy + r).max(0.)) - r;
            let alpha = ((0.5 - d).clamp(0., 1.) * 232.) as u8;
            let t = data[((y * stride as u32 + x) * 4) as usize] as f32 / 255.;
            let color = if d > -1. { 92. } else { 37. };
            let v = (color * (1. - t) + 255. * t).min((alpha as f32 + 23. * t).min(255.)) as u8;
            p.0 = [v, v, v, alpha.saturating_add((23. * t) as u8)];
        }
        Some(img)
    }
}
