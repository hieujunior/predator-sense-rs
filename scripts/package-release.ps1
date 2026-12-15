<#
.SYNOPSIS
    Builds release binaries, bundles PredatorSense-RS-Setup.exe, and creates the portable ZIP in dist/.
#>
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
Push-Location $Root
try {
    cargo build --release -p predator-ui -p predator-cli
    if ($LASTEXITCODE -ne 0) { throw "cargo build predator-ui/cli failed" }

    cargo build --release -p predator-setup --features bundle
    if ($LASTEXITCODE -ne 0) { throw "cargo build predator-setup --features bundle failed" }

    $DistDir = Join-Path $Root "dist"
    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

    $SetupOut = Join-Path $DistDir "PredatorSense-RS-Setup.exe"
    Copy-Item -Force "target\release\predator-setup.exe" $SetupOut

    $StageDir = Join-Path $DistDir "_portable_stage"
    if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
    New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "scripts") | Out-Null

    Copy-Item -Force "target\release\predator-ui.exe" $StageDir
    Copy-Item -Force "target\release\predator-cli.exe" $StageDir
    Copy-Item -Force "scripts\cutover-to-rust.ps1" (Join-Path $StageDir "scripts")
    Copy-Item -Force "scripts\rollback-to-acer.ps1" (Join-Path $StageDir "scripts")
    Copy-Item -Force "README.md" $StageDir

    $ZipOut = Join-Path $DistDir "PredatorSense-RS-v0.1.0-win64-portable.zip"
    if (Test-Path $ZipOut) { Remove-Item -Force $ZipOut }
    Compress-Archive -Path "$StageDir\*" -DestinationPath $ZipOut
    Remove-Item -Recurse -Force $StageDir

    Get-Item $SetupOut, $ZipOut | Select-Object Name, Length
}
finally {
    Pop-Location
}
