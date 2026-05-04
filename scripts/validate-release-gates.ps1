param(
    [string]$RepoRoot = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
    $scriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
    $RepoRoot = (Resolve-Path (Join-Path $scriptRoot "..")).Path
}

$workflowPath = Join-Path $RepoRoot ".github/workflows/ci-master.yml"
if (-not (Test-Path -LiteralPath $workflowPath)) {
    throw "missing master release workflow: $workflowPath"
}

$workflow = Get-Content -LiteralPath $workflowPath -Raw

$requiredMarkers = @(
    "Validate release metadata",
    "./scripts/validate-release-metadata.ps1",
    "Build Windows installer",
    "./scripts/build-windows-installer.ps1",
    "Validate Windows installer artifact",
    "./scripts/validate-windows-installer-artifact.ps1",
    "Validate Windows GUI installer artifact",
    "./scripts/validate-windows-gui-installer-artifact.ps1",
    "Smoke Windows installer",
    "./scripts/smoke-windows-installer.ps1",
    "Upload Windows installer artifact",
    "nox-windows-x86_64-installer",
    "if: github.repository != format('{0}/nox-cli', github.repository_owner)",
    "Fail if tag exists or version unchanged",
    "git ls-remote --tags",
    "Export filtered source",
    "--exclude `"specs/`"",
    "--exclude `"AGENTS.md`"",
    "Validate export excludes SDD files",
    "Write release metadata",
    "Download build artifacts",
    "Prepare release assets",
    "dist/nox-windows-x86_64-installer/*.zip",
    "dist/nox-windows-x86_64-installer/*.exe",
    "Create release in public repo",
    "gh release create",
    "gh release upload"
)

$missing = @()
foreach ($marker in $requiredMarkers) {
    if (-not $workflow.Contains($marker)) {
        $missing += $marker
    }
}

if ($missing.Count -gt 0) {
    throw "release gate validation failed; missing markers: $($missing -join ', ')"
}

Write-Output "release_gates_ok=true"
Write-Output "workflow=.github/workflows/ci-master.yml"
Write-Output "mandatory_gates=$($requiredMarkers.Count)"
