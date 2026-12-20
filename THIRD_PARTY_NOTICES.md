# Third-party notices · 第三方软件及图标声明

AI Monitor is an independent project. Codex, DeepSeek Harness, Doubao, Kimi Code and WorkBuddy are referenced to identify compatible applications. Their names, trademarks and icons belong to their respective owners. No partnership or endorsement is implied.

AI Monitor 与 OpenAI、DeepSeek、字节跳动、月之暗面、腾讯及其他相关企业无官方关联。项目使用应用名称和图标，旨在帮助用户识别正在监测的应用。项目无意侵犯任何第三方的合法权益，亦不鼓励或支持侵权行为。

The files under `assets/icons/` include third-party application icons. The Windows package includes copies and the display firmware embeds resized variants in `firmware/main/assets/monitor.bin`. These are not licensed by us under the GPL. Permission to redistribute those marks has not been independently verified. Check the relevant terms before reuse or commercial distribution.

第三方名称、商标、图标及标识归各自权利人所有。Windows 分发包和固件镜像均包含第三方图标。本声明不构成授权保证，也不免除法定责任。重新分发、修改或商业使用前请核实适用的许可要求。权利人可通过 [GitHub Issues](https://github.com/mmer1435/AI-Monitor/issues) 指明具体资源和诉求，维护者将在核实后依法处理。请勿在公开页面提交身份证件或其他敏感材料。

## Components

- The Windows packager reads [Cargo.lock](rust-host/Cargo.lock) through Cargo metadata and bundles the crates' notices plus Rust standard library and MinGW notices under `licenses/`.
- The display uses ESP-IDF 5.5.2, FreeRTOS, cJSON and LVGL 9.2.2. The firmware packager includes upstream license texts. See [board references](firmware/BOARD.md) for the Waveshare board documentation and driver references.
- The display contains a resized and adjusted Noto Sans SC bitmap subset. [SIL Open Font License 1.1 and copyright](firmware/main/assets/OFL.txt) · [font source](https://github.com/google/fonts/tree/main/ofl/notosanssc).
- The resource generator uses Pillow. Python, Zig, Cargo and ESP-IDF tools are development dependencies. Each retains its own terms.
