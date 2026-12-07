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
rem Server address built into the app (same as the GitHub secret APP_SERVER_URL).
set "URL=%APP_SERVER_URL%"
if "%URL%"=="" set /p "URL=Server address for this build [https://pelaautomation.app/pp2]: "
if "%URL%"=="" set "URL=https://pelaautomation.app/pp2"
if "%URL:~-1%"=="/" set "URL=%URL:~0,-1%"
if /i "%URL:~-4%"=="/api" set "URL=%URL:~0,-4%"
echo  Server address: %URL%
echo.
echo  Building the Android app - the first build takes 5-15 minutes...
echo.
call flutter build apk --release --dart-define=SERVER_URL=%URL%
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
