# Third-party notices · 第三方软件及图标声明

AI Monitor is an independent project. Codex, DeepSeek Harness, Doubao, Kimi Code and WorkBuddy are referenced to identify compatible applications. Their names and trademarks belong to their respective owners. No affiliation or endorsement is implied.

V5.2.0 ships five project-drawn geometric channel markers under GPL-3.0-only. Run `firmware/tools/channel_marks.py` with Pillow 13 to generate the six host files before regenerating the firmware resources. The historical filename codex-light.ico is retained for compatibility. The first-party application icon is separate.

应用名称仅作兼容性说明，商标归各自权利人所有。参赛候选版的五款几何标记由本项目程序绘制，Windows 资源及固件内嵌图形均已替换。旧版品牌图标不属于此授权范围。

## Components

- The Windows packager reads [Cargo.lock](rust-host/Cargo.lock) through Cargo metadata and bundles the crates' notices plus Rust standard library and MinGW notices under `licenses/`.
- The display uses ESP-IDF 5.5.2, FreeRTOS, cJSON and LVGL 9.2.2. The firmware packager includes upstream license texts. See [board references](firmware/BOARD.md) for the Waveshare board documentation and driver references.
- The display contains a resized and adjusted Noto Sans SC bitmap subset. [SIL Open Font License 1.1 and copyright](firmware/main/assets/OFL.txt) · [font source](https://github.com/google/fonts/tree/main/ofl/notosanssc).
- The resource generator uses Pillow. Python, Zig, Cargo and ESP-IDF tools are development dependencies. Each retains its own terms.
