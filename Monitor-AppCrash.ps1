# ================================
# Run and Monitor Application Crash
# ================================

param (
    [Parameter(Mandatory = $true)]
    [string]$AppPath,  # Full path to the application executable
    [string]$Arguments = "" # Optional arguments for the app
)

# Validate file exists
if (-not (Test-Path $AppPath)) {
    Write-Error "Application not found: $AppPath"
    exit 1
}

try {
    Write-Host "Starting application: $AppPath $Arguments" -ForegroundColor Cyan

    # Start the process and wait for it to exit
    $process = Start-Process -FilePath $AppPath -ArgumentList $Arguments -PassThru -Wait

    Write-Host "Application exited with code: $($process.ExitCode)" -ForegroundColor Yellow

    # Check Windows Event Logs for crash events in the last 5 minutes
    $events = Get-WinEvent -FilterHashtable @{
        LogName = 'Application'
        StartTime = (Get-Date).AddMinutes(-5)
        Level = 2  # Error events
    } | Where-Object { $_.Message -match [System.IO.Path]::GetFileName($AppPath) }

    if ($events) {
        Write-Host "Crash detected! Event log entries:" -ForegroundColor Red
        $events | Format-List TimeCreated, Id, LevelDisplayName, Message
    }
    else {
        Write-Host "No crash events found in the last 5 minutes." -ForegroundColor Green
    }

} catch {
    Write-Error "Error running application: $_"
}
