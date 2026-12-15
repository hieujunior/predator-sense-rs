<#
.SYNOPSIS
    Runs Cargo checks, clippy, unit tests, and rust-anything app replay parity checks.
#>
param(
    [ValidateSet("all", "test", "clippy", "capture", "record", "replay")]
    [string]$Mode = "all",
    [int]$Port = 15150
)

$ErrorActionPreference = "Stop"
$RustAnything = "C:\Users\Hieu Junior\.cargo\bin\rust-anything.exe"

if (-not (Test-Path $RustAnything)) {
    throw "rust-anything binary not found at $RustAnything"
}

switch ($Mode) {
    "all" {
        cargo check --workspace
        cargo clippy --workspace --all-targets -- -D warnings
        cargo test --workspace
        cargo build -p predator-cli
        if (Test-Path "rust\app-cases") {
            & $RustAnything app replay . --build "target\debug\predator-cli.exe"
        }
    }
    "test" {
        cargo check --workspace
        cargo test --workspace
    }
    "clippy" {
        cargo clippy --workspace --all-targets -- -D warnings
    }
    "capture" {
        New-Item -ItemType Directory -Force -Path "rust\app-cases\captures" | Out-Null
        & $RustAnything app capture --port $Port --out "rust\app-cases\captures\trace.jsonl"
    }
    "record" {
        cargo build -p predator-cli
        & $RustAnything app record . --inputs rust\inputs.jsonl --no-traps -- target\debug\predator-cli.exe
    }
    "replay" {
        cargo build -p predator-cli
        & $RustAnything app replay . --build "target\debug\predator-cli.exe"
    }
}
