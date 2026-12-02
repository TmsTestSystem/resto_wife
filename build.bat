@echo off
cd /d "%~dp0"
echo ============================================
echo  RestoHub Partner Dashboard - build
echo ============================================
echo.

where cargo >nul 2>nul
if errorlevel 1 (
  echo ERROR: Rust cargo not found in PATH.
  echo.
  echo What to do:
  echo  1. Download and run https://win.rustup.rs (rustup-init.exe)
  echo     Press Enter on every question.
  echo  2. When it finishes, CLOSE this window and run this file
  echo     again (PATH updates only in new windows).
  echo.
  echo If Rust was just installed - just re-run this .bat file.
  echo.
  pause
  exit /b 1
)

echo Found:
cargo --version
echo.
echo Building (first time takes 3-10 minutes, downloads from internet)...
echo.
cargo build --release
if errorlevel 1 (
  echo.
  echo BUILD FAILED - see errors above.
  echo Most common fix: install Visual Studio Build Tools with
  echo component "Desktop development with C++", then re-run.
  echo.
  pause
  exit /b 1
)

echo.
echo ============================================
echo  DONE! File: target\release\resto-hub.exe
echo ============================================
start "" explorer "%~dp0target\release"
echo.
echo Run resto-hub.exe (double click), then open in browser:
echo http://localhost:8090
echo Login: admin  Password: admin123
echo.
pause
