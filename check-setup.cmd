@echo off
setlocal EnableDelayedExpansion
cd /d "%~dp0"
title PrimeProjects24 - setup check
echo.
echo  PrimeProjects24 - checking this PC for what's needed
echo  ====================================================
echo.
set MISSING=0

where cargo >nul 2>nul
if errorlevel 1 (
  echo  [MISSING] Rust - install from https://rustup.rs  ^(run rustup-init.exe, accept the defaults^)
  set MISSING=1
) else (
  for /f "delims=" %%v in ('rustc --version') do echo  [OK]      %%v
)

where node >nul 2>nul
if errorlevel 1 (
  echo  [MISSING] Node.js - install the LTS version from https://nodejs.org  ^(needed for the desktop app only^)
  set MISSING=1
) else (
  for /f "delims=" %%v in ('node --version') do echo  [OK]      Node.js %%v
)

set VSWHERE="%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
set HAVE_MSVC=
if exist %VSWHERE% (
  for /f "delims=" %%p in ('%VSWHERE% -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath') do set HAVE_MSVC=%%p
)
if defined HAVE_MSVC (
  echo  [OK]      Microsoft C++ Build Tools
) else (
  echo  [MISSING] Microsoft C++ Build Tools - https://visualstudio.microsoft.com/visual-cpp-build-tools/
  echo            In the installer tick "Desktop development with C++". rustup-init usually offers this.
  set MISSING=1
)

if exist ".env" (
  echo  [OK]      .env settings file found
  findstr /b /c:"JWT_SECRET=change-me" .env >nul && (
    echo  [FIX]     JWT_SECRET in .env is still the example value - replace it with a long random string
    set MISSING=1
  )
  findstr /b /c:"SUPER_ADMIN_EMAIL=admin@prime.lk" .env >nul && echo  [NOTE]    SUPER_ADMIN_EMAIL in .env is still the example address
) else (
  echo  [MISSING] .env - copy .env.example to .env and fill it in  ^(see TESTING.md^)
  set MISSING=1
)

echo.
if "!MISSING!"=="0" (
  echo  All good. Start the server with run-server.cmd, then the app with run-desktop.cmd.
) else (
  echo  Install / fix the items above, then run this check again.
  echo  After installing Rust or Node.js, open a NEW Command Prompt window or double-click again.
)
echo.
pause
