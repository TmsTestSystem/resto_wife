@echo off
rem RestoHub Partner Dashboard - сборка под Windows (нужен установленный Rust: https://rustup.rs)
cargo build --release
if errorlevel 1 (
  echo Ошибка сборки. Установите Rust и Visual Studio Build Tools, затем повторите.
  exit /b 1
)
echo.
echo Готово: target\release\resto-hub.exe
echo Запустите его двойным кликом и откройте http://localhost:8090
pause
