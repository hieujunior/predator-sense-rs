<#
.SYNOPSIS
    Snapshots Acer PredatorSense Windows services and safely stops them for side-by-side
    testing of `predator-service` (use -DryRun:$false to actually stop services).
#>
param(
    [switch]$DryRun = $true,
    [string]$SnapshotPath = "$PSScriptRoot\.service-snapshot.json"
)

$ErrorActionPreference = "Stop"

$TargetServices = @(
    "AASSvc",
    "ASMSvc",
    "AcerServiceSvc",
    "AcerLightingService",
    "AcerQAAgentSvis",
    "AcerCCAgentSvis",
    "AcerDIAgentSvis",
    "AcerDeviceEnablingServiceV2",
    "AcerService",
    "AcerCentralService",
    "AcerAgentService",
    "AcerHardwareService",
    "AcerSystemCentralService",
    "AcerSysMonitorService",
    "AcerSysHardwareService"
)

$snapshot = @()
foreach ($name in $TargetServices) {
    $svc = Get-Service -Name $name -ErrorAction SilentlyContinue
    if ($null -ne $svc) {
        $snapshot += [pscustomobject]@{
            Name      = $svc.Name
            Status    = $svc.Status.ToString()
            StartType = $svc.StartType.ToString()
        }
    }
}

$snapshot | ConvertTo-Json -Depth 3 | Set-Content -Path $SnapshotPath -Encoding UTF8
Write-Host "Saved service snapshot ($($snapshot.Count) found) to $SnapshotPath"

foreach ($entry in $snapshot) {
    if ($entry.Status -eq "Running") {
        if ($DryRun) {
            Write-Host "[DRY-RUN] Would stop service: $($entry.Name)"
        } else {
            Write-Host "Stopping service: $($entry.Name)"
            Stop-Service -Name $entry.Name -Force
        }
    }
}
