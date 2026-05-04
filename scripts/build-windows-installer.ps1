param(
    [Parameter(Mandatory = $true)]
    [string]$BinaryPath,

    [string]$OutputDir = "dist/windows-installer",

    [string]$RepoRoot = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
    $scriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
    $RepoRoot = (Resolve-Path (Join-Path $scriptRoot "..")).Path
}

function Read-ReleaseVersion([string]$RepoRoot) {
    $metadata = & (Join-Path $RepoRoot "scripts/validate-release-metadata.ps1") -RepoRoot $RepoRoot
    foreach ($line in $metadata) {
        if ($line -match '^release_version=(.+)$') {
            return $Matches[1]
        }
    }
    throw "release metadata validation did not emit release_version"
}

$resolvedBinary = Resolve-Path -LiteralPath $BinaryPath -ErrorAction Stop
$version = Read-ReleaseVersion $RepoRoot
$artifactName = "nox-windows-x86_64-installer-v$version"
$guiArtifactName = "nox-windows-x86_64-setup-v$version"
$resolvedOutputDir = Join-Path $RepoRoot $OutputDir
$stagingRoot = Join-Path $resolvedOutputDir "staging"
$packageRoot = Join-Path $stagingRoot $artifactName
$zipPath = Join-Path $resolvedOutputDir "$artifactName.zip"
$guiExePath = Join-Path $resolvedOutputDir "$guiArtifactName.exe"

if (Test-Path -LiteralPath $stagingRoot) {
    Remove-Item -LiteralPath $stagingRoot -Recurse -Force
}
New-Item -ItemType Directory -Path $packageRoot -Force | Out-Null

Copy-Item -LiteralPath $resolvedBinary.Path -Destination (Join-Path $packageRoot "nox.exe") -Force

@"
param(
    [string]`$InstallDir = "`$env:LOCALAPPDATA\nox\bin",
    [switch]`$NoPathUpdate
)

`$ErrorActionPreference = "Stop"
`$source = Join-Path `$PSScriptRoot "nox.exe"
if (-not (Test-Path -LiteralPath `$source)) {
    throw "missing nox.exe next to installer script"
}

function Remove-FileWithRetry([string]`$Path, [string]`$Purpose) {
    if (-not (Test-Path -LiteralPath `$Path)) {
        return
    }

    for (`$attempt = 1; `$attempt -le 10; `$attempt++) {
        try {
            Remove-Item -LiteralPath `$Path -Force
            return
        } catch {
            if (`$attempt -eq 10) {
                throw "`$Purpose failed: unable to remove '`$Path'. Close terminals, editors, antivirus scans, or other processes holding nox.exe and rerun this script. Original error: `$(`$_.Exception.Message)"
            }
            Start-Sleep -Milliseconds (200 * `$attempt)
        }
    }
}

New-Item -ItemType Directory -Path `$InstallDir -Force | Out-Null
`$destination = Join-Path `$InstallDir "nox.exe"
Remove-FileWithRetry -Path `$destination -Purpose "nox install"
Copy-Item -LiteralPath `$source -Destination `$destination -Force

if (-not `$NoPathUpdate) {
    `$currentPath = [Environment]::GetEnvironmentVariable("Path", "User")
    `$parts = @()
    if (`$currentPath) {
        `$parts = `$currentPath -split ';' | Where-Object { `$_.Trim().Length -gt 0 -and `$_ -ne `$InstallDir }
    }
    `$nextPath = ((@(`$InstallDir) + `$parts) -join ';')
    [Environment]::SetEnvironmentVariable("Path", `$nextPath, "User")
}

Write-Output "nox_installed=true"
Write-Output "install_dir=`$InstallDir"
Write-Output "version=$version"
Write-Output "path_precedence=prepended"
Write-Output "restart_shell_required=true"
"@ | Set-Content -LiteralPath (Join-Path $packageRoot "install-nox.ps1") -Encoding UTF8

@"
param(
    [string]`$InstallDir = "`$env:LOCALAPPDATA\nox\bin",
    [switch]`$RemovePath
)

`$ErrorActionPreference = "Stop"
`$binary = Join-Path `$InstallDir "nox.exe"
function Remove-FileWithRetry([string]`$Path, [string]`$Purpose) {
    if (-not (Test-Path -LiteralPath `$Path)) {
        return
    }

    for (`$attempt = 1; `$attempt -le 10; `$attempt++) {
        try {
            Remove-Item -LiteralPath `$Path -Force
            return
        } catch {
            if (`$attempt -eq 10) {
                throw "`$Purpose failed: unable to remove '`$Path'. Close terminals, editors, antivirus scans, or other processes holding nox.exe and rerun this script. Original error: `$(`$_.Exception.Message)"
            }
            Start-Sleep -Milliseconds (200 * `$attempt)
        }
    }
}
Remove-FileWithRetry -Path `$binary -Purpose "nox uninstall"

if (`$RemovePath) {
    `$currentPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (`$currentPath) {
        `$parts = `$currentPath -split ';' | Where-Object { `$_.Trim().Length -gt 0 -and `$_ -ne `$InstallDir }
        [Environment]::SetEnvironmentVariable("Path", (`$parts -join ';'), "User")
    }
}

Write-Output "nox_uninstalled=true"
Write-Output "install_dir=`$InstallDir"
"@ | Set-Content -LiteralPath (Join-Path $packageRoot "uninstall-nox.ps1") -Encoding UTF8

@"
nox Windows installer

Version: $version

Install:
  powershell -ExecutionPolicy Bypass -File .\install-nox.ps1

Verify in a new terminal:
  nox --version
  nox -v

Uninstall:
  powershell -ExecutionPolicy Bypass -File .\uninstall-nox.ps1 -RemovePath
"@ | Set-Content -LiteralPath (Join-Path $packageRoot "README-INSTALL.txt") -Encoding UTF8

@"
{
  "package": "nox",
  "version": "$version",
  "artifact": "$artifactName.zip",
  "installer_format": "installer-wrapped-zip",
  "binary": "nox.exe"
}
"@ | Set-Content -LiteralPath (Join-Path $packageRoot "RELEASE-METADATA.json") -Encoding UTF8

function Write-IExpressSed(
    [string]$SedPath,
    [string]$PackageRoot,
    [string]$TargetPath,
    [string]$Version
) {
    $sourceRoot = $PackageRoot.TrimEnd('\')
    @"
[Version]
Class=IEXPRESS
SEDVersion=3

[Options]
PackagePurpose=InstallApp
ShowInstallProgramWindow=0
HideExtractAnimation=0
UseLongFileName=1
InsideCompressed=0
CAB_FixedSize=0
CAB_ResvCodeSigning=0
RebootMode=N
InstallPrompt=Install nox $Version for the current Windows user?
DisplayLicense=
FinishMessage=
TargetName=$TargetPath
FriendlyName=nox $Version installer
AppLaunched=powershell.exe -NoProfile -ExecutionPolicy Bypass -File install-nox.ps1
PostInstallCmd=<None>
AdminQuietInstCmd=powershell.exe -NoProfile -ExecutionPolicy Bypass -File install-nox.ps1
UserQuietInstCmd=powershell.exe -NoProfile -ExecutionPolicy Bypass -File install-nox.ps1
SourceFiles=SourceFiles

[Strings]
FILE0="nox.exe"
FILE1="install-nox.ps1"
FILE2="uninstall-nox.ps1"
FILE3="README-INSTALL.txt"
FILE4="RELEASE-METADATA.json"

[SourceFiles]
SourceFiles0=$sourceRoot\

[SourceFiles0]
%FILE0%=
%FILE1%=
%FILE2%=
%FILE3%=
%FILE4%=
"@ | Set-Content -LiteralPath $SedPath -Encoding ASCII
}

if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}
Compress-Archive -Path (Join-Path $packageRoot "*") -DestinationPath $zipPath -Force

if (Test-Path -LiteralPath $guiExePath) {
    Remove-Item -LiteralPath $guiExePath -Force
}
$sedPath = Join-Path $stagingRoot "$guiArtifactName.sed"
Write-IExpressSed -SedPath $sedPath -PackageRoot $packageRoot -TargetPath $guiExePath -Version $version
& iexpress.exe /N $sedPath | Out-Host
if (-not (Test-Path -LiteralPath $guiExePath)) {
    throw "GUI installer build failed: expected artifact was not created at '$guiExePath'"
}

Write-Output "windows_installer_built=true"
Write-Output "installer_format=installer-wrapped-zip+iexpress-gui-exe"
Write-Output "version=$version"
Write-Output "artifact=$zipPath"
Write-Output "gui_artifact=$guiExePath"
