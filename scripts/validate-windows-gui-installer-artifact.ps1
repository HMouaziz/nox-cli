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

$expectedName = "nox-windows-x86_64-setup-v$version.exe"
if ((Split-Path -Leaf $resolvedArtifact.Path) -ne $expectedName) {
    throw "unexpected GUI installer artifact name: expected '$expectedName', got '$(Split-Path -Leaf $resolvedArtifact.Path)'"
}

$item = Get-Item -LiteralPath $resolvedArtifact.Path
if ($item.Length -le 0) {
    throw "GUI installer artifact is empty"
}

$stream = [System.IO.File]::OpenRead($resolvedArtifact.Path)
try {
    $header = New-Object byte[] 2
    $read = $stream.Read($header, 0, 2)
    if ($read -ne 2 -or $header[0] -ne 0x4D -or $header[1] -ne 0x5A) {
        throw "GUI installer artifact is not a Windows PE executable"
    }
} finally {
    $stream.Dispose()
}

Write-Output "windows_gui_installer_artifact_ok=true"
Write-Output "artifact=$($resolvedArtifact.Path)"
Write-Output "version=$version"
