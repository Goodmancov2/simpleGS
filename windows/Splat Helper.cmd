@echo off
title Splat Helper
rem The first time this puts the tools in the "files" folder beside it. After that it only starts the helper.
rem Nothing is installed anywhere else: to remove it all, delete this folder.
powershell -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0files\setup.ps1"
if errorlevel 1 goto end
set "SPLAT_TOOLS=%~dp0files\tools"
"%~dp0files\env\Scripts\python.exe" -B "%~dp0files\maker\helper.py" --folder "%~dp0files\data" %*
:end
echo.
pause
