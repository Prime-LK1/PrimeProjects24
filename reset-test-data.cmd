@echo off
setlocal
cd /d "%~dp0"
title PrimeProjects24 - reset test data
echo.
echo  This DELETES the local test database and all uploaded files in the "data" folder.
echo  Users, tasks, chats and files will be gone. On the next start the Super Admin from .env
echo  is created again and gets a new one-time password.
echo.
echo  Stop the server first.
echo.
set /p ANSWER=Type DELETE to continue: 
if not "%ANSWER%"=="DELETE" (
  echo Cancelled. Nothing was deleted.
  pause
  exit /b
)
if exist "data" rmdir /s /q "data"
echo Test data deleted.
pause
