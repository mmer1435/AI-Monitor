# Load with . ./tools/env.ps1 in a new PowerShell 7 process. No persistent PATH edits.
[CmdletBinding()]
param([string]$Sdk = $env:AIM_RUST_SDK)
$ErrorActionPreference = 'Stop'
$RustRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$ProjectRoot = [IO.Path]::GetDirectoryName($RustRoot)
$Triplet = 'stable-x86_64-pc-windows-gnu'
if ($Sdk) {
    if (!(Test-Path -LiteralPath (Join-Path $Sdk 'cargo/bin/cargo.exe') -PathType Leaf)) {
        throw 'Expected cargo/bin/cargo.exe below -Sdk. Omit -Sdk for a system toolchain.'
    }
    $Sdk = (Resolve-Path -LiteralPath $Sdk).Path
    $env:RUSTUP_HOME = Join-Path $Sdk 'rustup'
    $env:CARGO_HOME = Join-Path $Sdk 'cargo'
    $env:RUSTUP_TOOLCHAIN = $Triplet
    $Tools = Join-Path $Sdk 'mingw64/bin'
    $Bundled = Join-Path $env:RUSTUP_HOME "toolchains/$Triplet/lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained"
    $env:PATH = "$Tools;$Bundled;$env:CARGO_HOME\bin;$env:PATH"
}
if (!$env:CARGO_TARGET_DIR) {
    $pathBytes = [Text.Encoding]::UTF8.GetBytes($RustRoot)
    $tag = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($pathBytes)).Substring(0,16)
    $env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA "AI-Monitor/build/$tag"
}
if ($env:CARGO_TARGET_DIR -match '[^\x00-\x7F]') {
    throw 'MinGW requires an ASCII build path on this system. Set CARGO_TARGET_DIR to a writable ASCII path.'
}
if (!$env:CARGO_HOME) { $env:CARGO_HOME = Join-Path $HOME '.cargo' }
if ((rustc -vV | Out-String) -notmatch 'host: x86_64-pc-windows-gnu') { throw 'Requires Rust x86_64-pc-windows-gnu.' }
$RustSysroot = rustc --print sysroot
$Utf8 = [Text.UTF8Encoding]::new($false,$true)
function Invoke-MonitorCargo {
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "cargo exited with $LASTEXITCODE" }
}
function Set-MonitorReleaseFlags {
    # Remove build host paths from diagnostics embedded by rustc.
    $flags = @(
        "--remap-path-prefix=$ProjectRoot=/src"
        "--remap-path-prefix=$env:CARGO_HOME=/cargo"
        "--remap-path-prefix=$RustSysroot=/rust"
        "--remap-path-prefix=$env:CARGO_TARGET_DIR=/build"
        "-C"
        "link-arg=-Wl,--no-insert-timestamp"
    )
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
}
