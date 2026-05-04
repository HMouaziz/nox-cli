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

$expectedName = "nox-windows-x86_64-installer-v$version.zip"
if ((Split-Path -Leaf $resolvedArtifact.Path) -ne $expectedName) {
    throw "unexpected installer artifact name: expected '$expectedName', got '$(Split-Path -Leaf $resolvedArtifact.Path)'"
}

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("nox-installer-validate-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null
try {
    Expand-Archive -LiteralPath $resolvedArtifact.Path -DestinationPath $tempRoot -Force
    $required = @(
        "nox.exe",
        "install-nox.ps1",
        "uninstall-nox.ps1",
        "README-INSTALL.txt",
        "RELEASE-METADATA.json"
    )
    foreach ($relative in $required) {
        $path = Join-Path $tempRoot $relative
        if (-not (Test-Path -LiteralPath $path)) {
            throw "installer artifact missing required file: $relative"
        }
    }
} finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}

Write-Output "windows_installer_artifact_ok=true"
Write-Output "artifact=$($resolvedArtifact.Path)"
Write-Output "version=$version"
