@echo off
cd /d "%~dp0"
start "" /wait "MyRustDock.exe" --tray-test
exit /b %errorlevel%
