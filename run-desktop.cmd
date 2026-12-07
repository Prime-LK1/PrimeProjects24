@echo off
setlocal
cd /d "%~dp0desktop\src-tauri"
title PrimeProjects24 desktop app

where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust is not installed. Run check-setup.cmd first.
  pause
  exit /b 1
)
where npx >nul 2>nul
if errorlevel 1 (
  echo Node.js is not installed. Run check-setup.cmd first.
  pause
  exit /b 1
)

echo.
echo  Building and starting the PrimeProjects24 desktop app...
echo  The first build can take 5-10 minutes. Later starts are quick.
echo.
echo  Start the server first with run-server.cmd - the app connects to http://localhost:8080
echo  To use another server, click "Server settings" on the sign-in screen.
echo.
echo  Closing the app window keeps it running in the system tray, near the clock.
echo  To quit: right-click the tray icon and choose Quit, or press Ctrl+C here.
echo  Changes to files in desktop\ui reload automatically while this is running.
echo.
call npx -y @tauri-apps/cli@2 dev
echo.
pause
