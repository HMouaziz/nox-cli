param(
    [string]$RepoRoot = "."
)

$ErrorActionPreference = "Stop"

function Resolve-GitPath {
    param([string]$Root)
    $resolved = Resolve-Path -Path $Root
    $gitPath = Join-Path $resolved.Path ".git"
    if (-not (Test-Path -LiteralPath $gitPath)) {
        throw "No .git directory found at '$gitPath'"
    }
    return $gitPath
}

$gitPath = Resolve-GitPath -Root $RepoRoot
$acl = Get-Acl -Path $gitPath
$denyRules = $acl.Access | Where-Object { $_.AccessControlType -eq "Deny" }

Write-Host "ACL check for: $gitPath"
if (-not $denyRules) {
    Write-Host "OK: no DENY ACEs found on .git"
    exit 0
}

Write-Warning "Found DENY ACE(s) on .git. This can block git worktree operations."
foreach ($rule in $denyRules) {
    Write-Host ("DENY: " + $rule.IdentityReference + " | rights=" + $rule.FileSystemRights + " | inherited=" + $rule.IsInherited)
}

exit 2
