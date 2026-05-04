param(
    [string]$RepoRoot = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
    $scriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
    $RepoRoot = (Resolve-Path (Join-Path $scriptRoot "..")).Path
}

function Read-TextFile([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) {
        throw "missing file: $Path"
    }
    return Get-Content -LiteralPath $Path -Raw
}

function Get-TomlString([string]$Text, [string]$Key) {
    $pattern = "(?m)^\s*$([regex]::Escape($Key))\s*=\s*`"([^`"]+)`"\s*$"
    $match = [regex]::Match($Text, $pattern)
    if (-not $match.Success) {
        throw "missing TOML string key '$Key'"
    }
    return $match.Groups[1].Value
}

function Get-TomlStringArray([string]$Text, [string]$Key) {
    $pattern = "(?m)^\s*$([regex]::Escape($Key))\s*=\s*\[(.*?)\]\s*$"
    $match = [regex]::Match($Text, $pattern)
    if (-not $match.Success) {
        throw "missing TOML string array key '$Key'"
    }
    $rawItems = $match.Groups[1].Value.Split(",")
    $items = @()
    foreach ($raw in $rawItems) {
        $item = $raw.Trim().Trim('"')
        if ($item.Length -gt 0) {
            $items += $item
        }
    }
    return $items
}

function Get-TomlSection([string]$Text, [string]$SectionName) {
    $escaped = [regex]::Escape($SectionName)
    $pattern = "(?ms)^\[$escaped\]\s*(.*?)(?=^\[|\z)"
    $match = [regex]::Match($Text, $pattern)
    if (-not $match.Success) {
        throw "missing TOML section [$SectionName]"
    }
    return $match.Groups[1].Value
}

function Get-PackageMetadata([string]$CargoTomlPath) {
    $text = Read-TextFile $CargoTomlPath
    $packageSection = Get-TomlSection $text "package"
    return @{
        Name = Get-TomlString $packageSection "name"
        Version = Get-TomlString $packageSection "version"
        Text = $text
    }
}

$workspaceCargo = Join-Path $RepoRoot "Cargo.toml"
$workspaceText = Read-TextFile $workspaceCargo
$releaseSection = Get-TomlSection $workspaceText "workspace.metadata.nox.release"

$publicCrate = Get-TomlString $releaseSection "public_crate"
$versionSource = Get-TomlString $releaseSection "version_source"
$installerBinary = Get-TomlString $releaseSection "installer_binary"
$excludedCrates = Get-TomlStringArray $releaseSection "excluded_crates"

$versionSourcePath = Join-Path $RepoRoot $versionSource
$releasePackage = Get-PackageMetadata $versionSourcePath

if ($releasePackage.Name -ne $publicCrate) {
    throw "release metadata drift: public_crate='$publicCrate' but $versionSource package name='$($releasePackage.Name)'"
}

if ($installerBinary -ne "nox") {
    throw "unsupported installer_binary '$installerBinary'; v0.1 distribution expects 'nox'"
}

if ($releasePackage.Version -notmatch '^\d+\.\d+\.\d+([+-][0-9A-Za-z.-]+)?$') {
    throw "release metadata drift: version '$($releasePackage.Version)' is not valid SemVer"
}

$legacyCliPath = "crates/nox-cli"
$legacyCliCargo = Join-Path $RepoRoot (Join-Path $legacyCliPath "Cargo.toml")
if (Test-Path -LiteralPath $legacyCliCargo) {
    $legacyCli = Get-PackageMetadata $legacyCliCargo
    if ($legacyCli.Text -match '(?ms)^\[\[bin\]\].*?^\s*name\s*=\s*"nox"\s*$') {
        if ($excludedCrates -notcontains $legacyCliPath) {
            throw "release metadata drift: $legacyCliPath also builds a 'nox' binary and must be listed in excluded_crates"
        }
    }
}

Write-Output "release_metadata_ok=true"
Write-Output "release_crate=$publicCrate"
Write-Output "release_version=$($releasePackage.Version)"
Write-Output "version_source=$versionSource"
Write-Output "installer_binary=$installerBinary"
