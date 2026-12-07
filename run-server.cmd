@echo off
setlocal
cd /d "%~dp0"
title PrimeProjects24 server

where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust is not installed. Run check-setup.cmd first.
  pause
  exit /b 1
)
if not exist ".env" (
  echo No .env file found.
  echo Copy .env.example to .env, fill it in, then run this again. See TESTING.md.
  pause
  exit /b 1
)

if /i "%~1"=="dev" set DEV_MAIL=true
if /i "%~1"=="dev" (
  echo.
  echo  DEV MAIL MODE - no real emails are sent.
  echo  One-time passwords and reset codes go to the data\dev-mail folder.
  echo  Open the newest one with show-dev-mail.cmd
)

echo.
echo  Starting the PrimeProjects24 server...
echo  The first start compiles everything and can take 5-10 minutes. Later starts are quick.
echo.
echo  Ready when you see:  PrimeProjects24 server listening on 0.0.0.0:8080
echo  Check it in a browser: http://localhost:8080/api/health
echo  Stop it with Ctrl+C or by closing this window.
echo.
cargo run --release -p prime-server
echo.
echo Server stopped.
pause
