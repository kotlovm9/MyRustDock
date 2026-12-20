use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=assets/logo.rc");
    let target = env::var("TARGET").unwrap();
    if target == "x86_64-pc-windows-gnu" {
        let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("logo.o");
        let status = Command::new("x86_64-w64-mingw32-windres")
            .args(["-i", "assets/logo.rc", "-O", "coff", "-o"])
            .arg(&output)
            .status()
            .expect("MinGW windres");
        assert!(status.success());
        println!("cargo:rustc-link-arg-bin=MyRustDock={}", output.display());
        return;
    }
    if !target.ends_with("windows-msvc") {
        return;
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("logo.res");
    let mut rc = PathBuf::from("rc.exe");
    if let Some(base) = env::var_os("ProgramFiles(x86)") {
        let dir = PathBuf::from(base).join("Windows Kits/10/bin");
        if let Ok(entries) = dir.read_dir() {
            if let Some(path) = entries
                .flatten()
                .map(|x| x.path().join("x64/rc.exe"))
                .filter(|p| p.is_file())
                .max()
            {
                rc = path;
            }
        }
    }
    let status = Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&output)
        .arg("assets/logo.rc")
        .status()
        .expect("Windows SDK rc.exe");
    assert!(status.success());
    println!("cargo:rustc-link-arg-bin=MyRustDock={}", output.display());
}
