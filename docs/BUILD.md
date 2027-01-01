# Build and verify · 构建与验证

Run commands from the repository root unless a step changes directories. Use a new PowerShell 7.2+ session. The Windows app requires an interactive Windows desktop for GUI checks. No physical device is needed for offline tests.

以下命令默认从仓库根目录执行。Windows 端使用 **GNU** 工具链，默认的 MSVC 工具链不适用。编译和测试无需启动正在使用的程序，也不需要连接硬件。

## Windows x64

Install [Rust via rustup](https://rustup.rs/) with the GNU x64 host and MinGW-w64 binutils (including `as` and `dlltool`). Keep the Rust documentation and license files for packaging. Tested with Rust 1.100.1 and binutils 2.47. On a machine with several toolchains, set the toolchain for this shell only.

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu --profile default --component clippy,rustfmt
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
rustc -vV
cargo fetch --locked --manifest-path rust-host/Cargo.toml
pwsh -NoProfile -File rust-host/tools/build.ps1 -Check
if ($LASTEXITCODE) { throw 'Build failed' }
$dest = Join-Path $PWD ('dist/' + [guid]::NewGuid().ToString('N'))
pwsh -NoProfile -File rust-host/tools/package.ps1 -Destination $dest
if ($LASTEXITCODE) { throw 'Package failed' }
Get-ChildItem -LiteralPath $dest
```

First fetch requires network access. Later builds use the locked cache offline. The package command requires a **new** output folder. It bundles assets and license notices, verifies the checksum list and runs both offscreen checks in a temporary extraction. Extract the whole resulting ZIP before starting the GUI. A bare Cargo executable lacks the adjacent application icons.

正常构建使用系统工具链。可选的 `-Sdk` 或 `AIM_RUST_SDK` 指向含 `cargo/bin`、`rustup/toolchains`、`mingw64/bin` 的独立 SDK。此时请先加载 `. ./rust-host/tools/env.ps1` 再执行依赖获取，以使用相同缓存。打包时若提示缺少许可文件，请检查工具链的 `share/doc/rust`、MinGW 许可及 rust-docs 组件。

MinGW may fail to link to a non-ASCII output path. The default target is under LocalAppData, keyed by source location. If necessary, set `$env:CARGO_TARGET_DIR` to a dedicated, writable ASCII path before building. 源码可以放在中文目录，遇到链接器找不到输出文件时先检查编译输出目录。

### Extra regression tests

Run the two resource-intensive tests separately. The second creates about 340 MiB of temporary synthetic records. Do not run examples that enumerate applications, access real sessions or open serial ports on unattended systems.

```powershell
. ./rust-host/tools/env.ps1
Push-Location rust-host
try {
    cargo test --locked --offline --release --lib compact_full_compact -- --ignored --test-threads=1
    if ($LASTEXITCODE) { throw 'Mode test failed' }
    cargo test --locked --offline --release --test migration -- --ignored --test-threads=1
    if ($LASTEXITCODE) { throw 'Large record test failed' }
} finally { Pop-Location }
```

## ESP32-S3 · 构建固件

Use the [ESP-IDF v5.5.2 setup guide](https://docs.espressif.com/projects/esp-idf/en/v5.5.2/esp32s3/get-started/index.html) and a fresh ESP-IDF PowerShell session. The component manager fetches LVGL 9.2.2. Use a short ASCII checkout path for ESP-IDF. The checked-in display bundle is already complete.

```powershell
Set-Location firmware
idf.py build
if ($LASTEXITCODE) { throw 'Firmware build failed' }
$env:AIM_STAGE = (Get-Location).Path
Push-Location build
try {
    python -m esptool --chip esp32s3 merge_bin -o aim-5.2.0-full.bin '@flash_args'
    if ($LASTEXITCODE) { throw 'Image merge failed' }
} finally { Pop-Location }
python -B -X utf8 tools/package.py --verify
```

Build in a clean tree with `sdkconfig.defaults`. The verifier checks ESP32-S3, flash capacity, section offsets, image bytes, embedded version and digests. After verification, `python -B -X utf8 tools/package.py --release` exports both images, notices and a manifest into a new version directory under `release/`. Set `AIM_OUTPUT` to choose another destination. Never overwrite an existing release. Do not flash a board as part of a build.

从仓库根目录运行的 `pwsh -File firmware/build.ps1` 是另一条可选的 Windows 构建路径，适用于按脚本顶部布局安装的独立 SDK。设置 `AIM_SDK` 指向工具根目录，`AIM_STAGE` 指向全新英文目录。再次构建时保留相同的环境变量，改变配置或移除文件后使用新目录。此路径已在隔离目录测试。标准 IDF 安装请使用上面的命令。刷机前请阅读[烧录与恢复](../firmware/FLASH.md)。

### Offscreen firmware tests

From the repository root, use Python 3.12 and [Zig](https://ziglang.org/download/) 0.13.0 for Windows. Set `IDF_PATH` to ESP-IDF and `AIM_LVGL` to the LVGL source folder in the build tree. Set `ZIG` if zig.exe is outside PATH.

```powershell
$env:AIM_LVGL = (Resolve-Path firmware/managed_components/lvgl__lvgl).Path
python -B -X utf8 firmware/tools/host_check.py
```

For a staged build use the LVGL directory under that stage instead. The UI and UART tests use the actual C implementation and synthetic input. Install Pillow in the test environment for the optional `--preview` export and set `AIM_PREVIEW_DIR` to an empty folder. No board is accessed. The optional `--ui` or `--wire` switches select one test.

### Regenerating assets

Optional. In a clean, disposable copy, generate the five geometric marks and the compatibility ICO using `python -B firmware/tools/channel_marks.py`. This rewrites six icon files. With Pillow 13, run `python -B firmware/tools/make_assets.py` in an isolated checkout. The generator fetches a checksum-pinned Noto Sans SC font and OFL text and reads the six local icon resources. It refuses to overwrite differing assets. For new resources, work in a disposable copy without the old generated monitor.h and monitor.bin, then review both together. The embedded file is a font and icon bundle, not an executable firmware image.
