<#
.SYNOPSIS
    RyzenAdj HTTP Bridge - PowerShell version (no Python needed)
    Runs on Windows with Administrator/SYSTEM privileges.
    Exposes ryzenadj commands over HTTP for WSL2 daemons.

.DESCRIPTION
    Endpoints:
      GET  /health  -> {"status": "ok"}
      GET  /info    -> ryzenadj --info output (parsed JSON)
      POST /apply   -> apply TDP settings (JSON body)

.EXAMPLE
    .\ryzenadj_bridge.ps1
    .\ryzenadj_bridge.ps1 -Port 5930
#>

param(
    [int]$Port = 5930,
    [string]$RyzenAdjPath = "$env:LOCALAPPDATA\ryzenadj\ryzenadj.exe"
)

# Check ryzenadj exists
if (-not (Test-Path $RyzenAdjPath)) {
    Write-Host "ERROR: ryzenadj not found at $RyzenAdjPath" -ForegroundColor Red
    exit 1
}

Write-Host "RyzenAdj Bridge" -ForegroundColor Cyan
Write-Host "  RyzenAdj: $RyzenAdjPath"
Write-Host "  Port: $Port"
Write-Host ""

# Test ryzenadj
$test = & $RyzenAdjPath --info 2>&1
if ($LASTEXITCODE -ne 0) {
    Write-Host "WARNING: ryzenadj --info failed (exit $LASTEXITCODE)" -ForegroundColor Yellow
    Write-Host "  This bridge needs Administrator/SYSTEM privileges!" -ForegroundColor Yellow
} else {
    Write-Host "ryzenadj --info OK" -ForegroundColor Green
}

Write-Host ""
Write-Host "Bridge starting on http://127.0.0.1:$Port" -ForegroundColor Green
Write-Host "  GET  /health - health check"
Write-Host "  GET  /info   - CPU temp & power state"
Write-Host "  POST /apply  - set TDP limits"
Write-Host ""

# Create HTTP listener
$listener = New-Object System.Net.HttpListener
$listener.Prefixes.Add("http://127.0.0.1:${Port}/")
$listener.Start()

function Send-Json($context, $data, [int]$status = 200) {
    $json = $data | ConvertTo-Json -Depth 5
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($json)
    $context.Response.StatusCode = $status
    $context.Response.ContentType = "application/json"
    $context.Response.ContentLength64 = $bytes.Length
    $context.Response.AddHeader("Access-Control-Allow-Origin", "*")
    $context.Response.OutputStream.Write($bytes, 0, $bytes.Length)
    $context.Response.OutputStream.Close()
}

function Parse-RyzenAdjOutput($output) {
    $result = @{}
    
    foreach ($line in $output -split "`r?`n") {
        $line = $line.Trim()
        
        # Header lines
        if ($line -match "^CPU Family:\s*(.+)") {
            $result["cpu_family"] = $Matches[1].Trim()
        }
        elseif ($line -match "^SMU BIOS Interface Version:\s*(.+)") {
            $result["smu_version"] = $Matches[1].Trim()
        }
        elseif ($line -match "^PM Table Version:\s*(.+)") {
            $result["pm_table_version"] = $Matches[1].Trim()
        }
        # Table rows
        elseif ($line -match "^\|") {
            $parts = $line -split "\|" | Where-Object { $_.Trim() } | ForEach-Object { $_.Trim() }
            if ($parts.Count -ge 2 -and $parts[0] -notmatch "^[-Name]|^---") {
                $name = $parts[0]
                try {
                    $value = [double]$parts[1]
                } catch { continue }
                
                $nameUpper = $name.ToUpper()
                if ($nameUpper -eq "THM VALUE CORE") { $result["cpu_temp_c"] = $value }
                elseif ($nameUpper -eq "THM LIMIT CORE") { $result["thermal_limit_c"] = $value }
                elseif ($nameUpper -eq "STAPM LIMIT") { $result["stapm_limit_mw"] = $value }
                elseif ($nameUpper -eq "STAPM VALUE") { $result["stapm_value_mw"] = $value }
                elseif ($nameUpper -eq "PPT LIMIT FAST") { $result["fast_limit_mw"] = $value }
                elseif ($nameUpper -eq "PPT VALUE FAST") { $result["fast_value_mw"] = $value }
                elseif ($nameUpper -eq "PPT LIMIT SLOW") { $result["slow_limit_mw"] = $value }
                elseif ($nameUpper -eq "PPT VALUE SLOW") { $result["slow_value_mw"] = $value }
                elseif ($nameUpper -match "STT LIMIT APU") { $result["skin_temp_limit_c"] = $value }
                elseif ($nameUpper -match "STT VALUE APU") { $result["skin_temp_value_c"] = $value }
            }
        }
    }
    
    return $result
}

# Main loop
try {
    while ($listener.IsListening) {
        $context = $listener.GetContext()
        $request = $context.Request
        $response = $context.Response
        
        $timestamp = Get-Date -Format "HH:mm:ss"
        
        switch ($request.HttpMethod) {
            "OPTIONS" {
                $response.StatusCode = 200
                $response.AddHeader("Access-Control-Allow-Origin", "*")
                $response.AddHeader("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
                $response.AddHeader("Access-Control-Allow-Headers", "Content-Type")
                $response.OutputStream.Close()
            }
            "GET" {
                switch ($request.Url.AbsolutePath) {
                    "/health" {
                        Write-Host "[$timestamp] GET /health"
                        Send-Json $context @{ status = "ok"; ryzenadj = $RyzenAdjPath }
                    }
                    "/info" {
                        Write-Host "[$timestamp] GET /info" -NoNewline
                        try {
                            $output = & $RyzenAdjPath --info 2>&1 | Out-String
                            if ($LASTEXITCODE -ne 0) {
                                Write-Host " FAILED ($LASTEXITCODE)" -ForegroundColor Red
                                Send-Json $context @{ error = "ryzenadj exit code $LASTEXITCODE"; stdout = $output.Trim() } 500
                            } else {
                                $parsed = Parse-RyzenAdjOutput $output
                                $parsed["raw"] = $output.Trim()
                                $temp = if ($parsed.ContainsKey("cpu_temp_c")) { "$($parsed['cpu_temp_c'])°C" } else { "N/A" }
                                Write-Host " temp=$temp" -ForegroundColor Green
                                Send-Json $context $parsed
                            }
                        } catch {
                            Write-Host " ERROR" -ForegroundColor Red
                            Send-Json $context @{ error = $_.Exception.Message } 500
                        }
                    }
                    default {
                        Send-Json $context @{ error = "Unknown endpoint: $($request.Url.AbsolutePath)" } 404
                    }
                }
            }
            "POST" {
                switch ($request.Url.AbsolutePath) {
                    "/apply" {
                        try {
                            $reader = New-Object System.IO.StreamReader($request.InputStream, $request.ContentEncoding)
                            $body = $reader.ReadToEnd()
                            $reader.Close()
                            $data = $body | ConvertFrom-Json
                            
                            $args = @()
                            if ($data.stapm) { $args += @("--stapm-limit", [int]$data.stapm) }
                            if ($data.fast) { $args += @("--fast-limit", [int]$data.fast) }
                            if ($data.slow) { $args += @("--slow-limit", [int]$data.slow) }
                            if ($data.tctl_temp) { $args += @("--tctl-temp", [int]$data.tctl_temp) }
                            
                            if ($args.Count -eq 0) {
                                Send-Json $context @{ error = "No TDP parameters provided" } 400
                                continue
                            }
                            
                            $allArgs = @("--info") + $args
                            Write-Host "[$timestamp] POST /apply: $($args -join ' ')" -NoNewline
                            
                            $output = & $RyzenAdjPath @allArgs 2>&1 | Out-String
                            $success = $LASTEXITCODE -eq 0
                            
                            if ($success) {
                                Write-Host " OK" -ForegroundColor Green
                            } else {
                                Write-Host " FAILED ($LASTEXITCODE)" -ForegroundColor Red
                            }
                            
                            Send-Json $context @{
                                success = $success
                                returncode = $LASTEXITCODE
                                stdout = $output.Trim()
                                applied = $data
                            }
                        } catch {
                            Send-Json $context @{ error = $_.Exception.Message } 500
                        }
                    }
                    default {
                        Send-Json $context @{ error = "Unknown endpoint: $($request.Url.AbsolutePath)" } 404
                    }
                }
            }
        }
    }
} catch [System.OperationCanceledException] {
    # Normal shutdown
} finally {
    Write-Host "`nBridge stopping..." -ForegroundColor Yellow
    $listener.Stop()
    $listener.Close()
    Write-Host "Bridge stopped."
}
