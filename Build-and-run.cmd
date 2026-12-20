@echo off
setlocal
cd /d "%~dp0"
if not exist "%USERPROFILE%\.cargo\bin\cargo.exe" goto compiler
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
:compiler
where cargo.exe >nul 2>nul || goto fail
for %%p in ("%ProgramFiles(x86)%" "%ProgramFiles%") do (
  for /d %%v in ("%%~p\Microsoft Visual Studio\*") do (
    for /d %%e in ("%%v\*") do (
      for /d %%m in ("%%e\VC\Tools\MSVC\*") do if exist "%%m\bin\Hostx64\x64\link.exe" set "MSVC=%%m"
    )
  )
)
for /d %%s in ("%ProgramFiles(x86)%\Windows Kits\10\Lib\*") do if exist "%%s\um\x64\kernel32.lib" set "KITS=%%s"
if not defined MSVC goto build
if not defined KITS goto build
set "PATH=%MSVC%\bin\Hostx64\x64;%PATH%"
set "LIB=%MSVC%\lib\x64;%KITS%\um\x64;%KITS%\ucrt\x64"
:build
if not exist Cargo.lock cargo generate-lockfile --offline
if not exist Cargo.lock cargo generate-lockfile
if not exist Cargo.lock goto fail
cargo test --release --locked || goto fail
cargo build --release --locked || goto fail
copy /y "target\release\quay_tray.dll" "quay_tray.dll" >nul || goto fail
copy /y "target\release\MyRustDock.exe" "MyRustDock.exe" >nul || goto fail
start "" /wait "MyRustDock.exe" --smoke
if errorlevel 1 goto fail
start "" "MyRustDock.exe"
exit /b 0
:fail
echo Close MyRustDock if open. Check Rust MSVC, Visual C++ Build Tools and Windows SDK.
pause
exit /b 1
