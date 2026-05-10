@echo off
:: Uninstall the RyzenAdj Bridge Scheduled Task

set "TASK_NAME=RyzenAdjBridge"

echo Stopping and removing RyzenAdj Bridge...

schtasks /end /tn "%TASK_NAME%" >nul 2>&1
schtasks /delete /tn "%TASK_NAME%" /f >nul 2>&1

if %ERRORLEVEL% equ 0 (
    echo ✅ Bridge task removed successfully.
) else (
    echo Task not found or already removed.
)
pause
