param(
    [Parameter(Mandatory = $true)]
    [string]$ArtifactPath,

    [string]$RepoRoot = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
    $scriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
    $RepoRoot = (Resolve-Path (Join-Path $scriptRoot "..")).Path
}

$resolvedArtifact = Resolve-Path -LiteralPath $ArtifactPath -ErrorAction Stop
$metadata = & (Join-Path $RepoRoot "scripts/validate-release-metadata.ps1") -RepoRoot $RepoRoot
$version = $null
foreach ($line in $metadata) {
    if ($line -match '^release_version=(.+)$') {
        $version = $Matches[1]
    }
}
if (-not $version) {
    throw "release metadata validation did not emit release_version"
}

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("nox-installer-smoke-" + [guid]::NewGuid().ToString("N"))
$extractRoot = Join-Path $tempRoot "extract"
$installDir = Join-Path $tempRoot "install\bin"
New-Item -ItemType Directory -Path $extractRoot -Force | Out-Null

function Remove-TreeWithRetry([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) {
        return
    }

    for ($attempt = 1; $attempt -le 10; $attempt++) {
        try {
            Remove-Item -LiteralPath $Path -Recurse -Force
            return
        } catch {
            if ($attempt -eq 10) {
                throw "installer smoke cleanup failed: unable to remove '$Path'. Original error: $($_.Exception.Message)"
            }
            Start-Sleep -Milliseconds (200 * $attempt)
        }
    }
}

function Invoke-NoxVersion([string]$BinaryPath, [string[]]$Arguments, [string]$Label) {
    $output = & $BinaryPath @Arguments 2>&1
    $exitCode = $LASTEXITCODE
    $text = ($output | ForEach-Object { "$_" }) -join "`n"
    if ($exitCode -ne 0) {
        throw "installer smoke failed: $Label exited with code $exitCode. Output: $text"
    }
    if ([string]::IsNullOrWhiteSpace($text)) {
        throw "installer smoke failed: $Label produced no output"
    }
    return $text.Trim()
}

try {
    Expand-Archive -LiteralPath $resolvedArtifact.Path -DestinationPath $extractRoot -Force
    $installScript = Join-Path $extractRoot "install-nox.ps1"
    $uninstallScript = Join-Path $extractRoot "uninstall-nox.ps1"
    if (-not (Test-Path -LiteralPath $installScript)) {
        throw "installer smoke failed: missing install-nox.ps1"
    }
    if (-not (Test-Path -LiteralPath $uninstallScript)) {
        throw "installer smoke failed: missing uninstall-nox.ps1"
    }

    & $installScript -InstallDir $installDir -NoPathUpdate | Out-Host
    $installedBinary = Join-Path $installDir "nox.exe"
    if (-not (Test-Path -LiteralPath $installedBinary)) {
        throw "installer smoke failed: nox.exe was not installed"
    }

    $longVersion = Invoke-NoxVersion -BinaryPath $installedBinary -Arguments @("--version") -Label "--version"
    $shortVersion = Invoke-NoxVersion -BinaryPath $installedBinary -Arguments @("-v") -Label "-v"
    $expected = "nox $version"
    if ($longVersion -ne $expected) {
        throw "installer smoke failed: --version expected '$expected', got '$longVersion'"
    }
    if ($shortVersion -ne $expected) {
        throw "installer smoke failed: -v expected '$expected', got '$shortVersion'"
    }

    & $uninstallScript -InstallDir $installDir | Out-Host
    if (Test-Path -LiteralPath $installedBinary) {
        throw "installer smoke failed: nox.exe remained after uninstall"
    }
} finally {
    Remove-TreeWithRetry -Path $tempRoot
}

Write-Output "windows_installer_smoke_ok=true"
Write-Output "artifact=$($resolvedArtifact.Path)"
Write-Output "version=$version"
