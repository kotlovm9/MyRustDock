use crate::profile::Entry;
use std::{
    collections::BTreeMap,
    mem::size_of,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    System::Threading::*,
    UI::{Controls::Dialogs::*, Shell::*, WindowsAndMessaging::*},
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn message(hwnd: HWND, s: &str) {
    unsafe {
        MessageBoxW(
            hwnd,
            wide(s).as_ptr(),
            wide("MyRustDock").as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}
pub fn reveal(hwnd: HWND, item: &Entry, wins: &[Window]) {
    let live = wins
        .iter()
        .find(|w| !w.path.is_empty())
        .map(|w| w.path.as_str());
    let Some(path) = item.location(live) else {
        message(
            hwnd,
            "Не удалось найти файл программы. Проверьте путь к ярлыку.",
        );
        return;
    };
    let selected = unsafe {
        let mut pidl = std::ptr::null_mut();
        if SHParseDisplayName(wide(&path).as_ptr(), null_mut(), &mut pidl, 0, null_mut()) < 0
            || pidl.is_null()
        {
            false
        } else {
            let result = SHOpenFolderAndSelectItems(pidl, 0, null(), 0);
            ILFree(pidl);
            result >= 0
        }
    };
    if selected {
        return;
    }
    if let Some(parent) = Path::new(&path).parent().filter(|p| p.is_dir()) {
        let dir = wide(&parent.to_string_lossy());
        if unsafe { ShellExecuteW(hwnd, null(), dir.as_ptr(), null(), null(), SW_SHOWNORMAL) }
            as isize
            > 32
        {
            return;
        }
    }
    message(hwnd, "Проводник не смог открыть расположение программы.")
}
pub fn launch(hwnd: HWND, item: &Entry) {
    if item.divider() {
        return;
    }
    let mut target = item.target.clone();
    let mut args = item.args.clone();
    if item.pwa() && !Path::new(&target).is_file() {
        target = match item.key.as_str() {
            "gmail" => "https://mail.google.com/",
            "youtube" => "https://www.youtube.com/",
            "notebook" => "https://notebooklm.google.com/",
            "gemini" => "https://gemini.google.com/",
            _ => return,
        }
        .into();
        args.clear();
    }
    if Path::new(&target).is_absolute() && !Path::new(&target).exists() {
        message(hwnd,&format!("Файл для «{}» не найден.\nУкажи новый путь через контекстное меню → Заменить ярлык…",item.label));
        return;
    }
    let args = wide(&args);
    let code = unsafe {
        ShellExecuteW(
            hwnd,
            null(),
            wide(&target).as_ptr(),
            if args.len() > 1 {
                args.as_ptr()
            } else {
                null()
            },
            null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if code <= 32 {
        message(
            hwnd,
            &format!("Не удалось открыть «{}». Код Windows {code}.", item.label),
        );
    }
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Window {
    pub hwnd: HWND,
    pub path: String,
    pub title: String,
}
pub fn windows() -> Vec<Window> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
        if IsWindowVisible(hwnd) == 0
            || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
            || !GetWindow(hwnd, GW_OWNER).is_null()
        {
            return 1;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            4,
        );
        if cloaked != 0 {
            return 1;
        }
        let mut buf = [0u16; 1024];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), 1024);
        if len == 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        let len = GetClassNameW(hwnd, buf.as_mut_ptr(), 1024);
        let class = String::from_utf16_lossy(&buf[..len as usize]);
        if matches!(
            class.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | "ApplicationManager_DesktopShellWindow"
        ) {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == GetCurrentProcessId() {
            return 1;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return 1;
        }
        let mut n = buf.len() as u32;
        let success = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(handle);
        if success == 0 {
            return 1;
        }
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        if path.to_lowercase().ends_with("\\explorer.exe")
            && !matches!(class.as_str(), "CabinetWClass" | "ExploreWClass")
        {
            return 1;
        }
        (*(data as *mut Vec<Window>)).push(Window { hwnd, path, title });
        1
    }
    let mut result = vec![];
    unsafe {
        EnumWindows(Some(collect), &mut result as *mut Vec<Window> as isize);
    }
    result
}
pub fn grouped(entries: &[Entry], open: Vec<Window>) -> BTreeMap<String, Vec<Window>> {
    let mut groups = BTreeMap::new();
    for win in open {
        let path = win.path.to_lowercase();
        let program = path.rsplit('\\').next().unwrap_or("");
        let title = win.title.to_lowercase();
        let pwa = entries.iter().find(|e| {
            e.pwa()
                && matches!(program, "chrome.exe" | "chrome_proxy.exe")
                && !title.ends_with(" - cent browser")
                && !title.ends_with(" - google chrome")
                && (title.contains(&e.label.to_lowercase())
                    || (e.key == "notebook" && title.contains("notebooklm")))
        });
        let exact = entries.iter().find(|e| {
            !e.pwa()
                && (e.key.strip_prefix("file:") == Some(path.as_str())
                    || e.target.to_lowercase() == path)
        });
        let matched = pwa.or(exact).or_else(|| {
            entries
                .iter()
                .find(|e| !e.key.starts_with("file:") && !e.pwa() && e.program == program)
        });
        let key = matched
            .map(|e| e.key.clone())
            .unwrap_or_else(|| format!("file:{path}"));
        groups.entry(key).or_insert_with(Vec::new).push(win);
    }
    groups
}
pub fn activate(hwnd: HWND, minimize: bool) {
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        if minimize && GetForegroundWindow() == hwnd {
            ShowWindowAsync(hwnd, SW_MINIMIZE);
            return;
        }
        if IsIconic(hwnd) != 0 {
            ShowWindowAsync(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
}
pub fn choose(hwnd: HWND) -> Option<String> {
    pick_file(
        hwnd,
        false,
        "Программы и ярлыки\0*.exe;*.lnk;*.url\0Все файлы\0*.*\0",
    )
}
pub fn choose_icon(hwnd: HWND) -> Option<String> {
    pick_file(hwnd, false, "Иконки и изображения\0*.png;*.ico;*.jpg;*.jpeg\0PNG\0*.png\0ICO\0*.ico\0JPEG\0*.jpg;*.jpeg\0")
}
pub fn pick_file(hwnd: HWND, save: bool, filter: &str) -> Option<String> {
    unsafe {
        let mut path = [0u16; 32768];
        let filter = wide(filter);
        let mut dialog = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: path.as_mut_ptr(),
            nMaxFile: path.len() as u32,
            lpstrDefExt: if save {
                windows_sys::core::w!("quay")
            } else {
                null()
            },
            Flags: (if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            }) | OFN_NOCHANGEDIR
                | OFN_PATHMUSTEXIST
                | OFN_NODEREFERENCELINKS,
            ..Default::default()
        };
        if (if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }) == 0
        {
            return None;
        }
        Some(String::from_utf16_lossy(
            &path[..path.iter().position(|&x| x == 0)?],
        ))
    }
}
pub fn full_bin() -> bool {
    unsafe {
        let mut info = SHQUERYRBINFO {
            cbSize: size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        SHQueryRecycleBinW(null(), &mut info) >= 0 && info.i64NumItems > 0
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notebook_and_browser_are_distinct() {
        let list = crate::profile::original();
        let window = |title: &str| Window {
            path: r"C:\CentBrowser\chrome.exe".into(),
            title: title.into(),
            ..Default::default()
        };
        let result = grouped(
            &list,
            vec![
                window("Gemini Notebook"),
                window("Gmail - Google Chrome"),
                window("NotebookLM"),
            ],
        );
        assert_eq!(result.get("notebook").map(Vec::len), Some(2));
        assert_eq!(result.get("cent").map(Vec::len), Some(1));
    }
    #[test]
    fn different_executables_with_identical_names_are_kept_separate() {
        let pins = vec![
            Entry::custom(r"C:\Dev\app.exe"),
            Entry::custom(r"D:\Tools\app.exe"),
        ];
        let win = Window {
            path: pins[1].target.clone(),
            ..Default::default()
        };
        let result = grouped(&pins, vec![win]);
        assert!(result.contains_key(&pins[1].key));
    }
    #[test]
    fn matching() {
        let entries = crate::profile::original();
        let make = |title: &str, exe: &str| Window {
            path: format!("C:\\test\\{exe}"),
            title: title.into(),
            ..Default::default()
        };
        let map = grouped(
            &entries,
            vec![
                make("Gmail", "chrome.exe"),
                make("YouTube - Cent Browser", "chrome.exe"),
                make("Editor", "code.exe"),
                make("Editor 2", "code.exe"),
            ],
        );
        assert_eq!(map["gmail"].len(), 1);
        assert_eq!(map["cent"].len(), 1);
        assert_eq!(map["code"].len(), 2);
    }
}
