@echo off
setlocal
title PrimeProjects24 - UI in browser
rem Opens the app screens in your web browser without building the desktop app.
rem Handy for signing in as a second user at the same time as the desktop app.
rem No tray or desktop pop-ups in this mode.
where npx >nul 2>nul
if errorlevel 1 (
  echo Node.js is not installed. Run check-setup.cmd first.
  pause
  exit /b 1
)
echo.
echo  Opening http://localhost:5500 in your browser...
echo  Tip: use a private/incognito window to sign in as yet another user.
echo  Stop with Ctrl+C or by closing this window.
echo.
call npx -y http-server "%~dp0desktop\ui" -p 5500 -c-1 -o
pause
