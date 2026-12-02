@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo ============================================
echo  RestoHub Partner Dashboard - сборка
echo ============================================
echo.

where cargo >nul 2>nul
if errorlevel 1 (
  echo ОШИБКА: компилятор Rust / cargo не найден в PATH.
  echo.
  echo Что сделать:
  echo  1. Скачайте и запустите https://win.rustup.rs ^(rustup-init.exe^)
  echo     На все вопросы просто нажимайте Enter.
  echo  2. Когда установка закончится - ЗАКРОЙТЕ все окна cmd и
  echo     запустите этот файл ещё раз.
  echo.
  echo Если Rust уже установлен только что - просто перезапустите
  echo этот батник из нового окна ^(PATH обновляется только в новых окнах^).
  echo.
  pause
  exit /b 1
)

echo Найден:
cargo --version
echo.
echo Идёт сборка (первый раз 3-10 минут, идут загрузки из интернета)...
echo.
cargo build --release
if errorlevel 1 (
  echo.
  echo СБОРКА ЗАВЕРШИЛАСЬ С ОШИБКОЙ - текст ошибки выше.
  echo Чаще всего помогает установка Visual Studio Build Tools C++
  echo ^(компонент "Desktop development with C++"^).
  echo.
  pause
  exit /b 1
)

echo.
echo ============================================
echo  ГОТОВО! Файл: target\release\resto-hub.exe
echo  Открываю папку с готовым файлом...
echo ============================================
start "" explorer "%~dp0target\release"
echo.
echo Запустите resto-hub.exe двойным кликом и откройте
echo в браузере: http://localhost:8090
echo Логин: admin  пароль: admin123
echo.
pause
