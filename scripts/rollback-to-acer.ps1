<#
.SYNOPSIS
    One-click rollback script that restores Acer PredatorSense Windows services
    from `scripts/.service-snapshot.json`.
#>
param(
    [switch]$DryRun = $true,
    [string]$SnapshotPath = "$PSScriptRoot\.service-snapshot.json"
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $SnapshotPath)) {
    throw "No service snapshot found at $SnapshotPath"
}

$snapshot = Get-Content -Path $SnapshotPath -Raw | ConvertFrom-Json
foreach ($entry in $snapshot) {
    if ($entry.Status -eq "Running") {
        if ($DryRun) {
            Write-Host "[DRY-RUN] Would start service: $($entry.Name)"
        } else {
            Write-Host "Restoring service: $($entry.Name)"
            Start-Service -Name $entry.Name
        }
    }
}
