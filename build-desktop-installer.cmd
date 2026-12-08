@echo off
setlocal
cd /d "%~dp0desktop\src-tauri"
title PrimeProjects24 - build Windows installer
rem Server address built into the app (same as the GitHub secret APP_SERVER_URL).
set "URL=%APP_SERVER_URL%"
if "%URL%"=="" set /p "URL=Server address for this build [https://pelaautomation.app/pp2]: "
if "%URL%"=="" set "URL=https://pelaautomation.app/pp2"
if "%URL:~-1%"=="/" set "URL=%URL:~0,-1%"
if /i "%URL:~-4%"=="/api" set "URL=%URL:~0,-4%"
echo  Server address: %URL%
set "CFG=%~dp0desktop\ui\js\config.js"
copy /y "%CFG%" "%CFG%.bak" >nul
> "%CFG%" echo export const SERVER_URL = "%URL%";
>> "%CFG%" echo export const APP_VERSION = "local";
>> "%CFG%" echo export const APP_BUILD = 0;
echo.
echo  Building the Windows installers - takes several minutes...
echo.
call npx -y @tauri-apps/cli@2 build --bundles nsis,msi
set "RC=%errorlevel%"
move /y "%CFG%.bak" "%CFG%" >nul
if not "%RC%"=="0" (
  echo.
  echo  Build failed - see the messages above.
  pause
  exit /b 1
)
echo.
echo  Done. Opening the folder with the installers...
start "" explorer "%~dp0desktop\src-tauri\target\release\bundle"
pause
