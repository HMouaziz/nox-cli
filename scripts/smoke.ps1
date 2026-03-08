param(
    [string]$SpecPath = "specs/v0/example.yml",
    [string]$Port = "7070"
)

$ErrorActionPreference = "Stop"

function Ensure-Tool {
    param([string]$Name)
    if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) {
        throw "Missing required tool: $Name"
    }
}

Ensure-Tool "scripts\cargo.cmd"

$env:NOXD_PORT = $Port
$env:NOXD_URL = "http://127.0.0.1:$Port"

Write-Host "Starting noxd on $env:NOXD_URL..."
$job = Start-Job { & scripts\cargo.cmd run -p noxd }

try {
    Start-Sleep -Seconds 5

    Write-Host "Running spec: $SpecPath"
    $runId = scripts\cargo.cmd run -p nox -- run --spec $SpecPath
    Write-Host "run_id=$runId"

    $logDir = ".nox\\runs\\$runId\\logs"
    New-Item -ItemType Directory -Force -Path $logDir | Out-Null
    Set-Content -Path (Join-Path $logDir "smoke.log") -Value "smoke"

    Write-Host "Status:"
    scripts\cargo.cmd run -p nox -- status $runId

    Write-Host "Logs:"
    scripts\cargo.cmd run -p nox -- logs $runId

    Write-Host "Diff:"
    scripts\cargo.cmd run -p nox -- diff $runId

    Write-Host "Stop:"
    scripts\cargo.cmd run -p nox -- stop $runId
}
finally {
    Write-Host "Stopping noxd..."
    Stop-Job $job
    Remove-Job $job
}
