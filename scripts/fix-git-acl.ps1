param(
    [string]$RepoRoot = ".",
    [string]$DenySid = "S-1-5-21-3640376460-1483740110-574851357-2740201597"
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

Write-Host "Fixing ACL for: $gitPath"
Write-Host "Target deny SID: $DenySid"

$acl = Get-Acl -Path $gitPath
$denyRules = $acl.Access | Where-Object {
    $_.AccessControlType -eq "Deny" -and $_.IdentityReference.Value -eq $DenySid
}

if (-not $denyRules) {
    Write-Host "No matching explicit DENY ACE found for SID $DenySid."
} else {
    foreach ($rule in $denyRules) {
        [void]$acl.RemoveAccessRuleSpecific($rule)
        Write-Host ("Removed DENY ACE: " + $rule.IdentityReference + " | " + $rule.FileSystemRights)
    }
    try {
        Set-Acl -Path $gitPath -AclObject $acl
        Write-Host "Updated ACL written via Set-Acl."
    } catch {
        Write-Warning "Set-Acl failed: $($_.Exception.Message)"
        Write-Host "Attempting icacls fallback..."
        icacls $gitPath /remove:d $DenySid /t /c | Out-Null
        Write-Host "icacls fallback executed. Re-check ACL output below."
    }
}

Write-Host ""
Write-Host "Current ACL summary for .git:"
$aclText = icacls $gitPath | Out-String
Write-Host $aclText.TrimEnd()
if ($aclText -match [regex]::Escape($DenySid) -and $aclText -match "\(DENY\)") {
    Write-Warning "DENY ACE still present. Run from elevated shell or inspect policy/process that re-applies ACL."
    exit 1
}
