@echo off
setlocal
echo === LofyDownloader Windows Setup ===
where winget >nul 2>&1
if errorlevel 1 (
  echo WinGet is not available. Install App Installer from the Microsoft Store and re-run.
  pause
  exit /b 1
)
echo Installing / checking yt-dlp, FFmpeg, and Deno...
winget install --id yt-dlp.yt-dlp -e --accept-source-agreements --accept-package-agreements
winget install --id Gyan.FFmpeg -e --accept-source-agreements --accept-package-agreements
winget install --id DenoLand.Deno -e --accept-source-agreements --accept-package-agreements
if exist "%~dp0Bridge.exe" (
  echo Registering Chrome and Firefox native messaging bridge...
  "%~dp0Bridge.exe" install
)
echo.
echo Done!
echo Chrome/Chromium/Edge/Brave: chrome://extensions -^> Developer mode -^> Load unpacked -^> %~dp0Extension
echo Firefox: about:debugging#/runtime/this-firefox -^> Load Temporary Add-on -^> %~dp0Extension-Firefox\manifest.json
echo          (or install %~dp0LofyDownloader-Firefox.xpi in Firefox Developer Edition)
pause
