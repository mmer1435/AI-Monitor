#Requires -Version 7.2
[CmdletBinding()]
param([string]$Sdk = $env:AIM_RUST_SDK, [switch]$Check)
. "$PSScriptRoot/env.ps1" -Sdk $Sdk
Push-Location -LiteralPath $RustRoot
try {
    if ($Check) {
        Invoke-MonitorCargo fmt --all '--' --check
        Invoke-MonitorCargo clippy --locked --offline --all-targets '--' -D warnings
        Invoke-MonitorCargo test --locked --offline
    }
    Set-MonitorReleaseFlags
    Invoke-MonitorCargo build --locked --offline --release --bin ai-monitor
    $file = Join-Path $env:CARGO_TARGET_DIR 'release/ai-monitor.exe'
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw 'No executable' }
    Get-FileHash -LiteralPath $file -Algorithm SHA256
} finally {
    Pop-Location
}
