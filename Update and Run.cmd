@echo off
rem Double-click to update eSync to the latest version and start it.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\update-and-run.ps1"
if errorlevel 1 pause
