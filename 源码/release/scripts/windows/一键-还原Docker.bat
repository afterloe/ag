@echo off
cd /d "%~dp0"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0restore-docker.ps1" %*
if errorlevel 1 (
  echo.
  echo 出错了，请查看上方信息。
  pause
)
