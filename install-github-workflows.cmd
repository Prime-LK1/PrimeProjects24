@echo off
rem Copies the GitHub Actions workflows into .github\workflows so GitHub runs them.
rem Run once (and again whenever the files in deploy\github-workflows change), then commit and push.
cd /d "%~dp0"
if not exist ".github\workflows" mkdir ".github\workflows"
copy /Y "deploy\github-workflows\deploy-backend.yml" ".github\workflows\deploy-backend.yml" >nul || goto :fail
copy /Y "deploy\github-workflows\build-apps.yml" ".github\workflows\build-apps.yml" >nul || goto :fail
if exist ".github\workflows\desktop.yml" del ".github\workflows\desktop.yml"
if exist "deploy\github-workflow-desktop.yml" del "deploy\github-workflow-desktop.yml"
echo Workflows installed in .github\workflows:
dir /b ".github\workflows"
echo.
echo Next: git add .github ^&^& git commit -m "CI workflows" ^&^& git push
pause
exit /b 0
:fail
echo Copy failed.
pause
exit /b 1
