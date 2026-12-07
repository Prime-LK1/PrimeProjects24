@echo off
setlocal
rem Shows the emails written in dev mail mode (run-server-devmail.cmd).
if not exist "%~dp0data\dev-mail\*.txt" (
  echo No dev-mail emails yet. Start the server with run-server-devmail.cmd first.
  pause
  exit /b
)
cd /d "%~dp0data\dev-mail"
echo.
echo  Newest emails first:
echo.
set NEWEST=
for /f "delims=" %%f in ('dir /b /o-d *.txt') do (
  if not defined NEWEST set NEWEST=%%f
  echo    %%f
)
echo.
echo  Opening the newest one: %NEWEST%
start "" notepad "%NEWEST%"
start "" explorer "%~dp0data\dev-mail"
