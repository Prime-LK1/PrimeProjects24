@echo off
setlocal
cd /d "%~dp0mobile"
title PrimeProjects24 - build Android app
where flutter >nul 2>nul
if errorlevel 1 (
  echo Flutter is not installed. See mobile\README.md - "Build it yourself".
  pause
  exit /b 1
)
if exist "android\app\google-services.json" (
  echo  Firebase found: background push notifications will be included.
) else (
  echo  No android\app\google-services.json: the app works, but without background push.
  echo  See mobile\README.md - Notifications.
)
echo.
echo  Building the Android app - the first build takes 5-15 minutes...
echo.
call flutter build apk --release
if errorlevel 1 (
  echo.
  echo  Build failed - see the messages above.
  pause
  exit /b 1
)
if not exist "%~dp0dist" mkdir "%~dp0dist"
copy /y "build\app\outputs\flutter-apk\app-release.apk" "%~dp0dist\PrimeProjects24-android.apk" >nul
echo.
echo  Done: dist\PrimeProjects24-android.apk  - copy it to a phone and open it to install.
start "" explorer "%~dp0dist"
pause
