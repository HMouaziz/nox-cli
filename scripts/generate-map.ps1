param(
    [string]$OutputDir = "docs/map"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Resolve-RepoRoot {
    $scriptDir = Split-Path -Parent $PSScriptRoot
    return (Resolve-Path $scriptDir).Path
}

function Require-Command([string]$Name) {
    $cmd = Get-Command $Name -ErrorAction SilentlyContinue
    if (-not $cmd) {
        throw "Missing required tool: $Name"
    }
    return $cmd.Source
}

$repoRoot = Resolve-RepoRoot
$outputPath = Join-Path $repoRoot $OutputDir
$cratesPath = Join-Path $outputPath "crates"

New-Item -ItemType Directory -Force -Path $outputPath | Out-Null
New-Item -ItemType Directory -Force -Path $cratesPath | Out-Null

$modules = Require-Command "cargo-modules"
$dotPath = "C:\Program Files\Graphviz\bin\dot.exe"
if (-not (Test-Path $dotPath)) {
    throw "Graphviz dot not found at $dotPath"
}

Write-Host "Generating workspace dependency graph..."
$workspaceDot = Join-Path $outputPath "workspace.dot"
$workspaceSvg = Join-Path $outputPath "workspace.svg"
$env:CARGO_NET_OFFLINE = "true"
$metadata = cargo metadata --no-deps --offline --format-version 1 --manifest-path (Join-Path $repoRoot "Cargo.toml") | ConvertFrom-Json
$packages = $metadata.packages | Where-Object { $_.manifest_path -like "$repoRoot*" }
$workspaceNames = $packages.name
$dot = @()
$dot += "digraph workspace {"
$dot += "  rankdir=LR;"
foreach ($pkg in $packages) {
    $dot += "  `"$($pkg.name)`";"
}
foreach ($pkg in $packages) {
    foreach ($dep in $pkg.dependencies) {
        if ($workspaceNames -contains $dep.name) {
            $dot += "  `"$($pkg.name)`" -> `"$($dep.name)`";"
        }
    }
}
$dot += "}"
$dot | Out-File -FilePath $workspaceDot -Encoding utf8
& $dotPath -Tsvg $workspaceDot -o $workspaceSvg

Write-Host "Generating per-crate module graphs..."

foreach ($pkg in $packages) {
    $name = $pkg.name
    $libTarget = $pkg.targets | Where-Object { $_.kind -contains "lib" } | Select-Object -First 1
    $binTarget = $pkg.targets | Where-Object { $_.kind -contains "bin" } | Select-Object -First 1
    $dotFile = Join-Path $cratesPath "$name.dot"
    $svgFile = Join-Path $cratesPath "$name.svg"
    try {
        $env:CARGO_NET_OFFLINE = "true"
        if ($libTarget) {
            cargo modules dependencies -p $name --lib --manifest-path (Join-Path $repoRoot "Cargo.toml") | Out-File -FilePath $dotFile -Encoding utf8
        } elseif ($binTarget) {
            cargo modules dependencies -p $name --bin $binTarget.name --manifest-path (Join-Path $repoRoot "Cargo.toml") | Out-File -FilePath $dotFile -Encoding utf8
        } else {
            Write-Warning "Skipping ${name}: no lib or bin targets detected."
            continue
        }
        & $dotPath -Tsvg $dotFile -o $svgFile
    } catch {
        Write-Warning "Failed to generate module graph for ${name}: $($_.Exception.Message)"
    }
}

Write-Host "Done. Outputs in $outputPath"
