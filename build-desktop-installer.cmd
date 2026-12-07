@echo off
setlocal
cd /d "%~dp0desktop\src-tauri"
title PrimeProjects24 - build Windows installer
echo.
echo  Building the Windows installers - takes several minutes...
echo.
call npx -y @tauri-apps/cli@2 build --bundles nsis,msi
if errorlevel 1 (
  echo.
  echo  Build failed - see the messages above.
  pause
  exit /b 1
)
echo.
echo  Done. Opening the folder with the installers...
start "" explorer "%~dp0desktop\src-tauri\target\release\bundle"
pause
