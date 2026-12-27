@echo off
setlocal
echo === LofyDownloader Browser Bridge Registration ===
if exist "%~dp0Bridge.exe" (
  "%~dp0Bridge.exe" install
) else (
  echo Bridge.exe not found next to Connect.cmd.
  exit /b 1
)
echo Done! Reopen your browser extension popup to verify connection.
pause
