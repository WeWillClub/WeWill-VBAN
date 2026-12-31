@echo off
title WeWill VBAN - Safe Start
echo [Safe Start] Closing any existing WeWill VBAN processes...
taskkill /F /IM WeWillVBAN.exe >nul 2>&1
timeout /t 1 /nobreak >nul
echo [Safe Start] Launching WeWill VBAN cleanly...
start "" "%~dp0WeWillVBAN.exe" --safe-start
exit
