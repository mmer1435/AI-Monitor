# Run with pwsh -NoProfile -File firmware/build.ps1 in a separate shell.
# Build only. Never enumerate or open a device.
$ErrorActionPreference='Stop'
$root=if ($env:AIM_SDK) { $env:AIM_SDK } else { Join-Path $HOME 'aim-esp' }
$env:IDF_PATH=Join-Path $root 'framework\esp-idf-v5.5.2'
$env:IDF_TOOLS_PATH=$root
$env:ESP_ROM_ELF_DIR=Join-Path $root 'esp-rom-elfs'
$env:IDF_PYTHON_ENV_PATH=Join-Path $root 'python'
$env:IDF_TARGET='esp32s3'
$env:PYTHONUTF8='1'
$env:PYTHONDONTWRITEBYTECODE='1'
$env:PATH="$root\python\Scripts;$root\cmake\cmake-3.30.2-windows-x86_64\bin;$root\ninja;$root\xtensa-esp-elf\xtensa-esp-elf\bin;$root\esp32ulp-elf\esp32ulp-elf\bin;$env:IDF_PATH\tools;$env:PATH"
$env:IDF_COMPONENT_CACHE_PATH="$root\cache"
$env:IDF_CCACHE_ENABLE='0'
$env:CMAKE_BUILD_PARALLEL_LEVEL='4'
$dir=if ($env:AIM_STAGE) { [IO.Path]::GetFullPath($env:AIM_STAGE) } else { Join-Path $root 'ai-monitor-public' }
$env:AIM_STAGE=$dir
if ($dir -match '[^\x00-\x7F]') { throw 'Set AIM_STAGE to a writable ASCII path.' }

if (-not (Test-Path -LiteralPath "$root\python\Scripts\python.exe")) {throw 'SDK layout not found. See docs/BUILD.md for standard idf.py instructions.'}
if (Test-Path -LiteralPath $dir) {
    if (!(Test-Path -LiteralPath "$dir/.ai-monitor-public") -or (Get-Item -LiteralPath $dir).LinkType) {
        throw 'Choose a new AIM_STAGE folder. Refusing to overwrite another project.'
    }
} else {
    [void](New-Item -ItemType Directory -Path $dir)
    [void](New-Item -ItemType File -Path "$dir/.ai-monitor-public")
}
$src=Get-Item -LiteralPath $PSScriptRoot
$inputs=@('CMakeLists.txt','dependencies.lock','partitions.csv','sdkconfig.defaults')
$inputs+=Get-ChildItem -LiteralPath "$PSScriptRoot\main" -File -Recurse |
    ForEach-Object {[IO.Path]::GetRelativePath($src.FullName,$_.FullName)}
foreach($item in $inputs) {
    $source=Join-Path $PSScriptRoot $item
    $target=Join-Path $dir $item
    if((Test-Path -LiteralPath $target) -and (Get-FileHash -LiteralPath $source).Hash -eq (Get-FileHash -LiteralPath $target).Hash){continue}
    if($item -eq 'sdkconfig.defaults' -and (Test-Path -LiteralPath "$dir\sdkconfig")) {
        throw 'Configuration changed. Use a clean staging directory.'
    }
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $target))
    Copy-Item -LiteralPath $source -Destination $target -Force
    (Get-Item -LiteralPath $target).LastWriteTime=[datetime]::Now
    if((Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath $target).Hash){throw $item}
}
Push-Location -LiteralPath $dir
try {
    python -B "$env:IDF_PATH\tools\idf.py" reconfigure
    if ($LASTEXITCODE) {throw 'Configuration failed'}
    Set-Location -LiteralPath "$dir\build"
    ninja -j4 all
    if ($LASTEXITCODE) {throw 'Build failed'}
    python -B -m esptool --chip esp32s3 image_info --version 2 ai_monitor.bin
    if ($LASTEXITCODE) {throw 'Image check failed'}
    python -B -m esptool --chip esp32s3 merge_bin -o aim-5.1.10-full.bin '@flash_args'
    if ($LASTEXITCODE) {throw 'Merge failed'}
    python -B -X utf8 "$PSScriptRoot\tools\package.py" --verify
    if ($LASTEXITCODE) {throw 'Segment verification failed'}
} finally {Pop-Location}
