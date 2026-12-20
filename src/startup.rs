use crate::shell::wide;
use std::{io, path::Path, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, System::Registry::*};
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "QuayDock";
fn command(path: &Path) -> String {
    format!(r#""{}" --autostart"#, path.display())
}
fn value() -> io::Result<Option<String>> {
    let mut data = vec![0u16; 32768];
    let mut bytes = (data.len() * 2) as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide(NAME).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match code {
        ERROR_FILE_NOT_FOUND => Ok(None),
        ERROR_SUCCESS => Ok(Some(String::from_utf16_lossy(
            &data[..(bytes as usize / 2).saturating_sub(1)],
        ))),
        _ => Err(io::Error::from_raw_os_error(code as i32)),
    }
}
pub fn enabled() -> bool {
    std::env::current_exe()
        .is_ok_and(|path| value().ok().flatten().as_deref() == Some(&command(&path)))
}
pub fn set(enable: bool) -> io::Result<()> {
    let path = std::env::current_exe()?;
    let target = command(&path);
    if enable && target.encode_utf16().count() >= 260 {
        return Err(io::Error::other(
            "Слишком длинный путь для автозапуска. Переместите MyRustDock ближе к корню диска.",
        ));
    }
    let key = wide(RUN);
    let name = wide(NAME);
    let code = unsafe {
        if enable {
            let data = wide(&target);
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
        }
    };
    if code != ERROR_SUCCESS && !(code == ERROR_FILE_NOT_FOUND && !enable) {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    if value()? != enable.then_some(target) {
        return Err(io::Error::other("Не удалось подтвердить автозапуск."));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotes_spaced_path() {
        assert_eq!(
            command(Path::new(r"C:\Мои программы\QuayDock.exe")),
            r#""C:\Мои программы\QuayDock.exe" --autostart"#
        );
    }
}
