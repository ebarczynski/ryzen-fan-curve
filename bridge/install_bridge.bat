@echo off
:: ============================================================
:: RyzenAdj Bridge - Windows Service Installer
:: Creates a Scheduled Task running with SYSTEM privileges
:: so the bridge can access the WinRing0 kernel driver.
::
:: Run this from an Administrator Command Prompt.
:: ============================================================

setlocal enabledelayedexpansion

set "BRIDGE_DIR=%~dp0"
set "BRIDGE_DIR=%BRIDGE_DIR:~0,-1%"
set "BRIDGE_SCRIPT=%BRIDGE_DIR%\ryzenadj_bridge.ps1"
set "TASK_NAME=RyzenAdjBridge"

echo.
echo =========================================
echo  RyzenAdj Bridge Service Installer
echo =========================================
echo.

:: Verify bridge script exists
if not exist "%BRIDGE_SCRIPT%" (
    echo ERROR: Bridge script not found at %BRIDGE_SCRIPT%
    pause
    exit /b 1
)
echo   Bridge script: %BRIDGE_SCRIPT%

:: Verify PowerShell
where powershell >nul 2>&1
if %ERRORLEVEL% neq 0 (
    echo ERROR: PowerShell not found.
    pause
    exit /b 1
)

:: Remove existing task
schtasks /query /tn "%TASK_NAME%" >nul 2>&1
if %ERRORLEVEL% equ 0 (
    echo Removing existing task...
    schtasks /delete /tn "%TASK_NAME%" /f >nul 2>&1
)

:: Create Scheduled Task
:: Uses PowerShell with -ExecutionPolicy Bypass and -WindowStyle Hidden
echo Creating Scheduled Task (SYSTEM, HIGHEST privileges)...
schtasks /create ^
    /tn "%TASK_NAME%" ^
    /tr "powershell.exe -ExecutionPolicy Bypass -WindowStyle Hidden -File \"%BRIDGE_SCRIPT%\"" ^
    /sc onstart ^
    /ru SYSTEM ^
    /rl HIGHEST ^
    /f

if %ERRORLEVEL% neq 0 (
    echo ERROR: Failed to create scheduled task.
    echo Make sure you're running this as Administrator.
    pause
    exit /b 1
)

echo.
echo ✅ Task created successfully!
echo.

:: Start it now
echo Starting the bridge...
schtasks /run /tn "%TASK_NAME%"

:: Wait and test
timeout /t 3 /nobreak >nul

echo.
echo Testing bridge at http://127.0.0.1:5930/health ...
powershell -Command "try { (Invoke-WebRequest -Uri 'http://127.0.0.1:5930/health' -TimeoutSec 5 -UseBasicParsing).Content } catch { Write-Host 'Health check failed: ' $_.Exception.Message }"

echo.
echo =========================================
echo  To manage the bridge:
echo    Start:   schtasks /run /tn "RyzenAdjBridge"
echo    Stop:    schtasks /end /tn "RyzenAdjBridge"
echo    Remove:  schtasks /delete /tn "RyzenAdjBridge" /f
echo    Status:  schtasks /query /tn "RyzenAdjBridge"
echo =========================================
echo.
pause
