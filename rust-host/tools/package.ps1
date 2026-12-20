#Requires -Version 7.2
# Builds a portable archive using an explicit allowlist, never a running folder.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Destination,[string]$Sdk=$env:AIM_RUST_SDK)
. "$PSScriptRoot/env.ps1" -Sdk $Sdk
$Destination = [IO.Path]::GetFullPath($Destination)
if (Test-Path -LiteralPath $Destination) { throw "A new destination is required" }
Push-Location -LiteralPath $RustRoot
try {
    Set-MonitorReleaseFlags
    Invoke-MonitorCargo build --locked --offline --release --bin ai-monitor
    $meta = (Invoke-MonitorCargo metadata --locked --offline --format-version 1 | ConvertFrom-Json)
    $package = $meta.packages | Where-Object name -eq 'ai-monitor'
    $v = $package.version
    if ($v -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid version' }
    $base = "AI Monitor V$v"
    $exe = Join-Path $env:CARGO_TARGET_DIR 'release/ai-monitor.exe'
    if ((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -ne $v) { throw 'Unexpected PE version' }
    $entries = [Collections.Generic.SortedDictionary[string,byte[]]]::new([StringComparer]::Ordinal)
    function Add-MonitorFile([string]$Name,[string]$Path) {
        $entries.Add($Name, [IO.File]::ReadAllBytes($Path))
    }
    Add-MonitorFile 'AI Monitor.exe' $exe
    Add-MonitorFile 'assets/monitor.ico' "$ProjectRoot/outputs/星盾/AI-Monitor.ico"
    foreach ($icon in @('0.png','1.png','2.png','3.png','4.png','codex-light.ico')) {
        Add-MonitorFile "assets/icons/$icon" "$ProjectRoot/assets/icons/$icon"
    }
    $licenses = [Text.StringBuilder]::new()
    [void]$licenses.AppendLine("AI Monitor $v  |  Cargo dependencies  |  Build and runtime notices")
    foreach ($dep in ($meta.packages | Where-Object name -ne 'ai-monitor' | Sort-Object name,version)) {
        $path = Split-Path -Parent $dep.manifest_path
        $texts = @(Get-ChildItem -LiteralPath $path -File | Where-Object Name -Match '^(license|copying|unlicense|copyright|notice)' | Sort-Object Name)
        if (!$texts.Count -or !$dep.license) { throw "Missing license for $($dep.name)" }
        [void]$licenses.AppendLine("")
        [void]$licenses.AppendLine("=== $($dep.name) $($dep.version) | $($dep.license) ===")
        [void]$licenses.AppendLine("https://crates.io/crates/$($dep.name)/$($dep.version)")
        foreach ($t in $texts) {
            [void]$licenses.AppendLine("--- $($t.Name) ---")
            [void]$licenses.AppendLine([IO.File]::ReadAllText($t.FullName,$Utf8).TrimEnd())
        }
    }
    $entries.Add('licenses/Cargo.txt',$Utf8.GetBytes($licenses.ToString()))
    $doc = Join-Path $RustSysroot 'share/doc'
    Add-MonitorFile 'licenses/Rust/COPYRIGHT-library.html' "$doc/rust/COPYRIGHT-library.html"
    foreach ($t in (Get-ChildItem -LiteralPath "$doc/rust/licenses" -File | Sort-Object Name)) {
        Add-MonitorFile "licenses/Rust/$($t.Name)" $t.FullName
    }
    foreach ($file in @('COPYING.RUNTIME','COPYING3','README.txt')) {
        Add-MonitorFile "licenses/MinGW/$file" "$doc/$file"
    }
    foreach ($notice in @('LICENSE','COPYRIGHT.md','THIRD_PARTY_NOTICES.md','DISCLAIMER.md','AI_DISCLOSURE.md','PRIVACY.md')) {
        Add-MonitorFile $notice (Join-Path $ProjectRoot $notice)
    }
    [void][IO.Directory]::CreateDirectory($Destination)
    $caption = '开源便携版的“开机自启动”和“启动默认后台运行”默认关闭。已有设置按用户原选择保留。'
    foreach ($docName in @('使用说明.txt','隐私与第三方组件.txt')) {
        $text = [IO.File]::ReadAllText("$RustRoot/distribution/$docName",$Utf8)
        $text = $text.Replace('@VERSION@',$v).Replace('@DEFAULT@',$caption).Replace([Environment]::NewLine,[string][char]10)
        $entries[$docName] = $Utf8.GetBytes($text.Replace([string][char]10,[Environment]::NewLine))
    }
    $manifest = [Text.StringBuilder]::new()
    foreach ($name in $entries.Keys) {
        $hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($entries[$name])).ToLowerInvariant()
        [void]$manifest.AppendLine("$hash  $name")
    }
    $entries.Add('SHA256SUMS.txt',$Utf8.GetBytes($manifest.ToString()))
    $output = Join-Path $Destination "$base Windows x64.zip"
    $zip = [IO.Compression.ZipFile]::Open($output,[IO.Compression.ZipArchiveMode]::Create,$Utf8)
    try {
        foreach ($pair in $entries.GetEnumerator()) {
            $entry = $zip.CreateEntry("$base/$($pair.Key)",[IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime = [DateTimeOffset]::new(2026,12,19,0,0,0,[TimeSpan]::Zero)
            $stream = $entry.Open()
            try { $stream.Write($pair.Value,0,$pair.Value.Length) } finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }
    [void]$entries.Remove('SHA256SUMS.txt')
    & "$PSScriptRoot/verify.ps1" -Path $output -Version $v
} finally {
    Pop-Location
}
