#Requires -Version 7.2
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Path,[Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$Path = (Resolve-Path -LiteralPath $Path).Path
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid version' }
$utf = [Text.UTF8Encoding]::new($false,$true)
$base = "AI Monitor V$Version"
$tempBase = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
$label = "aim-verify-" + [Guid]::NewGuid().ToString("N")
$root = Join-Path $tempBase $label
if (Test-Path -LiteralPath $root) { throw 'Unexpected directory' }
[void][IO.Directory]::CreateDirectory($root)
try {
    $folder = Join-Path $root $base
    $allowed = @('AI Monitor.exe','SHA256SUMS.txt','使用说明.txt','隐私与第三方组件.txt',
        'assets/monitor.ico','assets/icons/codex-light.ico','licenses/Cargo.txt','licenses/Rust/COPYRIGHT-library.html',
        'licenses/MinGW/COPYING.RUNTIME','licenses/MinGW/COPYING3','licenses/MinGW/README.txt')
    foreach ($i in 0..4) { $allowed += "assets/icons/$i.png" }
    $notices = @('LICENSE','COPYRIGHT.md','THIRD_PARTY_NOTICES.md','DISCLAIMER.md','AI_DISCLOSURE.md','PRIVACY.md')
    $allowed += $notices
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    $zip = [IO.Compression.ZipFile]::OpenRead($Path)
    try {
        foreach ($entry in $zip.Entries) {
            if (!$entry.FullName.StartsWith("$base/",[StringComparison]::Ordinal)) { throw 'Root mismatch' }
            $name=$entry.FullName.Substring($base.Length+1)
            if (!$seen.Add($name) -or $name -match '\\|:|\.\.' -or $entry.Length -le 0 -or $entry.Length -gt 16MB) { throw 'Unexpected entry' }
            if ($name -cnotin $allowed -and $name -cnotmatch '^licenses/Rust/[A-Za-z0-9.-]+\.txt$') { throw "Unexpected file $name" }
        }
    } finally { $zip.Dispose() }
    if (!$seen.IsSupersetOf([string[]]$allowed)) { throw 'A required file is missing' }
    [IO.Compression.ZipFile]::ExtractToDirectory($Path,$root)
    $checks = [IO.File]::ReadAllLines("$folder/SHA256SUMS.txt",$utf)
    $pending = [Collections.Generic.HashSet[string]]::new($seen,[StringComparer]::Ordinal)
    [void]$pending.Remove('SHA256SUMS.txt')
    foreach ($line in $checks) {
        if ($line -cnotmatch '^([a-f0-9]{64})  (.+)$') { throw 'Manifest format' }
        $hash = $Matches[1]
        $name = $Matches[2]
        if (!$pending.Remove($name) -or (Get-FileHash -LiteralPath (Join-Path $folder $name)).Hash -ne $hash) { throw "Bad file $name" }
    }
    if ($pending.Count) { throw 'Missing manifest entries' }
    $exe = Join-Path $folder 'AI Monitor.exe'
    $data = [IO.File]::ReadAllBytes($exe)
    $pe = [BitConverter]::ToInt32($data,60)
    if ([BitConverter]::ToUInt16($data,$pe+4) -ne 0x8664 -or [BitConverter]::ToUInt16($data,$pe+92) -ne 2) { throw 'Expected Windows GUI x64' }
    if ((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -ne $Version) { throw 'Stale program' }
    $strings = [Text.Encoding]::ASCII.GetString($data)
    if ($strings -match 'python(\d|w?\.exe)|pyinstaller|_MEIPASS|tk86|tcl86|[c-z]:[\\/](Users|Programs|Codex)[\\/]') { throw 'Build machine or runtime included' }
    $docs = [IO.File]::ReadAllText("$folder/使用说明.txt",$utf)
    if (!$docs.Contains("V$Version") -or $docs.Contains('@DEFAULT@')) { throw 'Stale opening instructions' }
    if (!$docs.Contains('默认关闭')) { throw 'Unexpected startup defaults' }
    foreach ($notice in $notices) {
        $source = Join-Path "$PSScriptRoot/../.." $notice
        if ((Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath (Join-Path $folder $notice)).Hash) { throw "Notice differs: $notice" }
    }
    foreach ($arg in @('--check-lite','--self-test')) {
        $process = Start-Process -FilePath $exe -ArgumentList $arg -WorkingDirectory $folder -WindowStyle Hidden -PassThru
        try {
            if (!$process.WaitForExit(30000)) { throw "Self-check timed out $arg" }
            if ($process.ExitCode -ne 0) { throw "Self-check failed $arg" }
        } finally { $process.Dispose() }
    }
    if ((Get-ChildItem -LiteralPath $folder -File -Recurse -Force | Measure-Object).Count -ne $seen.Count -or (Test-Path -LiteralPath "$folder/config") -or (Test-Path -LiteralPath "$folder/logs")) { throw 'Self-check wrote files' }
    [pscustomobject]@{Filename=[IO.Path]::GetFileName($Path);Files=$seen.Count;Bytes=(Get-Item -LiteralPath $Path).Length;EXE=(Get-FileHash -LiteralPath $exe).Hash;SHA256=(Get-FileHash -LiteralPath $Path).Hash;Checks='compact, full'}
} finally {
    $real = (Resolve-Path -LiteralPath $root).Path
    if ([IO.Path]::GetDirectoryName($real) -ne $tempBase -or [IO.Path]::GetFileName($real) -ne $label -or (Get-Item -LiteralPath $real).Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) { throw 'Cleanup boundary' }
    Remove-Item -LiteralPath $real -Force -Recurse
    if (Test-Path -LiteralPath $real) { throw 'Cleanup failed' }
}
