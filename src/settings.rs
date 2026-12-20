use crate::{send, shell::wide, Event};
use std::{
    ptr::{null, null_mut},
    sync::mpsc,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::core::{PCWSTR, PWSTR};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForSystem, WindowsAndMessaging::*},
    },
};

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => send(Event::Resize),
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
        }
        WM_DPICHANGED => {
            if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME != 0 {
                preferences_frame(hwnd);
            }
            let r = &*(lp as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
struct Host(HWND);
impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
pub struct Settings {
    host: Host,
    controller: ICoreWebView2Controller,
    view: ICoreWebView2,
}
impl Drop for Settings {
    fn drop(&mut self) {
        unsafe {
            let _ = self.controller.Close();
        }
    }
}
fn window_theme(hwnd: HWND, dark: bool) {
    use windows_sys::Win32::Graphics::Dwm::*;
    let mode = i32::from(dark);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&mode as *const i32).cast(),
            4,
        );
    }
}

fn preferences_frame(hwnd: HWND) {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        for (slot, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let size = GetSystemMetricsForDpi(metric, dpi);
            let icon = LoadImageW(
                GetModuleHandleW(null()),
                std::ptr::without_provenance(1),
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            );
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, slot as usize, icon as isize);
            }
        }
    }
}

// A system backdrop covers the entire HWND, including the corners outside
// the WebView content. SetWindowRgn owns the only clip for this popup.
unsafe fn configure_flyout(hwnd: HWND, controller: &ICoreWebView2Controller) {
    use windows_sys::Win32::Graphics::Dwm::*;
    for (attr, value) in [
        (DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE as u32),
        (DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE),
        (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND as u32),
    ] {
        DwmSetWindowAttribute(hwnd, attr as u32, (&value as *const u32).cast(), 4);
    }
    if let Ok(c) = windows::core::Interface::cast::<ICoreWebView2Controller2>(controller) {
        let _ = c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
            A: 255,
            R: 36,
            G: 41,
            B: 46,
        });
    }
}
impl Settings {
    pub fn apply_theme(&self, dark: bool) {
        window_theme(self.hwnd(), dark)
    }
    pub fn new(fly: bool) -> std::result::Result<Self, Box<dyn std::error::Error>> {
        unsafe {
            let class = if fly {
                w!("QuayDock.Panel")
            } else {
                w!("QuayDock.Preferences")
            };
            let instance = GetModuleHandleW(null());
            RegisterClassW(&WNDCLASSW {
                hInstance: instance,
                lpszClassName: class,
                lpfnWndProc: Some(proc),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            });
            let dpi = GetDpiForSystem() as i32;
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let (w, h) = (
                (1170 * dpi / 96).min(sw - 32),
                (850 * dpi / 96).min(sh - 90),
            );
            let hwnd = CreateWindowExW(
                if fly {
                    WS_EX_TOOLWINDOW | WS_EX_TOPMOST
                } else {
                    0
                },
                class,
                wide("MyRustDock  ·  Настройки").as_ptr(),
                if fly {
                    WS_POPUP
                } else {
                    WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX
                },
                (sw - w) / 2,
                (sh - h) / 2,
                w,
                h,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            window_theme(hwnd, true);
            if !fly {
                preferences_frame(hwnd);
            }
            let host = Host(hwnd);
            let data = std::path::PathBuf::from(
                std::env::var_os("LOCALAPPDATA")
                    .unwrap_or_else(|| std::env::temp_dir().into_os_string()),
            )
            .join("QuayDock")
            .join("WebView");
            let dir = wide(&data.to_string_lossy());
            let (tx, rx) = mpsc::channel();
            CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| {
                    CreateCoreWebView2EnvironmentWithOptions(
                        PCWSTR::null(),
                        PCWSTR(dir.as_ptr()),
                        None,
                        &handler,
                    )
                    .map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(move |status, env| {
                    status?;
                    let _ = tx.send(env);
                    Ok(())
                }),
            )?;
            let env = rx.recv()?.ok_or("WebView2 недоступен")?;
            let (tx, rx) = mpsc::channel();
            let parent = windows::Win32::Foundation::HWND(hwnd);
            CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| {
                    env.CreateCoreWebView2Controller(parent, &handler)
                        .map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(move |status, controller| {
                    status?;
                    let _ = tx.send(controller);
                    Ok(())
                }),
            )?;
            let controller = rx.recv()?.ok_or("Не удалось создать окно WebView2")?;
            if fly {
                configure_flyout(hwnd, &controller);
            }
            let view = controller.CoreWebView2()?;
            let options = view.Settings()?;
            options.SetAreDefaultContextMenusEnabled(false)?;
            options.SetAreDevToolsEnabled(false)?;
            options.SetIsStatusBarEnabled(false)?;
            if let Ok(c) = windows::core::Interface::cast::<ICoreWebView2Controller4>(&controller) {
                c.SetAllowExternalDrop(false)?;
            }
            let mut token = 0;
            view.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut s = PWSTR(null_mut());
                        if args.TryGetWebMessageAsString(&mut s).is_ok() {
                            let text = CoTaskMemPWSTR::from(s).to_string();
                            send(if fly {
                                Event::Fly(text)
                            } else {
                                Event::Setting(text)
                            });
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let mut first = true;
            view.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(a) = args {
                        let mut url = PWSTR(null_mut());
                        a.Uri(&mut url)?;
                        let url = CoTaskMemPWSTR::from(url).to_string();
                        if !first || !(url == "about:blank" || url.starts_with("data:text/html;")) {
                            a.SetCancel(true)?;
                        }
                        first = false;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let page = Self {
                host,
                controller,
                view,
            };
            page.resize();
            page.controller.SetIsVisible(true)?;
            page.view.NavigateToString(PCWSTR(
                wide(
                    &(if fly {
                        include_str!("flyout.html").to_owned()
                    } else {
                        use base64::Engine;
                        let logo = base64::engine::general_purpose::STANDARD
                            .encode(include_bytes!("../assets/logo.ico"));
                        include_str!("settings.html")
                            .replace("/*app-logo*/", &format!("data:image/x-icon;base64,{logo}"))
                    })
                    .replace("/*tray-ui*/", include_str!("tray-ui.js")),
                )
                .as_ptr(),
            ))?;
            Ok(page)
        }
    }
    pub fn hwnd(&self) -> HWND {
        self.host.0
    }
    pub fn maximized(&self) -> bool {
        unsafe { IsZoomed(self.hwnd()) != 0 }
    }
    pub fn window_command(&self, command: &str) {
        unsafe {
            let h = self.hwnd();
            match command {
                "drag" => {
                    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                        GetAsyncKeyState, ReleaseCapture, VK_LBUTTON,
                    };
                    if GetAsyncKeyState(VK_LBUTTON as i32) >= 0 {
                        return;
                    }
                    let mut pt = POINT::default();
                    GetCursorPos(&mut pt);
                    ReleaseCapture();
                    let pos = ((pt.y as u16 as usize) << 16) | pt.x as u16 as usize;
                    SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as usize, pos as isize);
                }
                "close" => {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
                "maximize" => {
                    ShowWindow(
                        h,
                        if self.maximized() {
                            SW_RESTORE
                        } else {
                            SW_MAXIMIZE
                        },
                    );
                }
                "minimize" => {
                    ShowWindow(h, SW_MINIMIZE);
                }
                _ => {}
            }
        }
    }
    pub fn show(&self) {
        unsafe {
            let hwnd = self.hwnd();
            ShowWindow(
                hwnd,
                if IsIconic(hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            SetForegroundWindow(hwnd);
        }
    }
    pub fn resize(&self) {
        unsafe {
            let mut rect = RECT::default();
            GetClientRect(self.hwnd(), &mut rect);
            let _ = self.controller.SetBounds(windows::Win32::Foundation::RECT {
                right: rect.right,
                bottom: rect.bottom,
                ..Default::default()
            });
        }
    }
    pub fn update(&self, state: serde_json::Value) {
        unsafe {
            let _ = self
                .view
                .PostWebMessageAsJson(PCWSTR(wide(&state.to_string()).as_ptr()));
        }
    }
}
