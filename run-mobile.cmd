@echo off
setlocal
cd /d "%~dp0mobile"
title PrimeProjects24 - mobile app on a connected phone
where flutter >nul 2>nul
if errorlevel 1 (
  echo Flutter is not installed. See mobile\README.md - "Build it yourself".
  pause
  exit /b 1
)
echo.
echo  Connect an Android phone by USB with USB debugging turned on
echo  (or start an Android emulator), then press a key.
echo  In an emulator the server address is http://10.0.2.2:8080
pause >nul
call flutter run
pause
