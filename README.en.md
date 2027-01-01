# AI Monitor

**English** · [简体中文](README.md)　|　[Build](docs/BUILD.md) · [Add an adapter](docs/ADAPTERS.md) · [Privacy](PRIVACY.md)

Track AI tasks on a Windows desktop or a dedicated 4.3-inch USB touchscreen. See which sessions are working, which have finished and which need your input.

**No display required.** Try the simulator or monitor local applications in Full Mode. No additional AI API key or server is required. The interface is in Simplified Chinese.

| Windows host | Display firmware | Protocol | License |
| --- | --- | --- | --- |
| V5.2.0 · Rust · x64 | V5.2.0 · ESP32-S3 | USB UART v2 | [GPL-3.0-only](LICENSE) |

![R4 on a desk](docs/images/r4/03-desk.jpg)

These R4 renders use sample data. V5.2.0 passed USB communication tests on the original 4.3-inch touchscreen. Browser flashing failed during serial synchronization. Use the firmware ZIP from [GitHub Releases](https://github.com/mmer1435/AI-Monitor/releases/tag/v5.2.0).

[Web flashing instructions](#waveshare-web-flashing) · [Windows setup](#quick-start) · [Releases](https://github.com/mmer1435/AI-Monitor/releases) · [R4 gallery](docs/GALLERY.md)

## Currently Supported Applications (Extensible)

| Application | Scope |
| --- | --- |
| OpenAI Codex | Main work sessions, with child tasks filtered out |
| DeepSeek Harness | Local sessions and requests |
| Doubao Desktop | Agent tasks only, excluding ordinary chat |
| Kimi Code | Local coding tasks |
| Tencent WorkBuddy | Project activity and window state |

[Extend the source](docs/ADAPTERS.md) to support more applications. This version has five fixed slots. Adding a sixth requires updating and rebuilding both the host and firmware.

The home screen cycles through each application's sessions every five seconds. Open a card to keep one session in view. Progress, elapsed time, tool calls, token usage and model information depend on the records each application provides.

## Hardware and Estimated Cost

AI Monitor can run entirely on your Windows PC. For a dedicated desktop display, you need an ESP32-S3 touchscreen development board, a USB data cable and an optional 3D-printed enclosure.

No additional microcontroller, Raspberry Pi or custom PCB is required.

### Recommended Hardware

| Item | Specification |
| --- | --- |
| Board | Waveshare ESP32-S3 with the original 4.3-inch capacitive touchscreen |
| Resolution | 800 × 480 |
| Flash / PSRAM | 16 MB / 8 MB |
| Power and communication | USB-C via the UART port |

Check the board markings, touch option and port layout against the [board notes](firmware/BOARD.md) before ordering from Waveshare or an electronics distributor. Both the firmware and enclosures were designed for the original touchscreen version. The 4.3B, 4.3C and non-touch variants remain unverified.

### Estimated Build Cost

| Component | Tablet R4 | Triangular V1.1 |
| --- | ---: | ---: |
| ESP32-S3 touchscreen board, tax included | ¥195 | ¥195 |
| Bambu PLA Basic used | 71.09 g | 103.60 g |
| Filament cost | ¥8.58 | ¥12.50 |
| Screws, inserts and feet | None | ¥5–15 |
| **Estimated total** | **¥203.58** | **¥212.50–222.50** |

**With access to a 3D printer, budget approximately 200–225 CNY for one AI Monitor.**

The filament estimate uses the Bambu Lab US store price of USD 17.99 for a single 1 kg spool of PLA Basic, approximately 120.64 CNY/kg at the Bank of China reference rate on December 20, 2026. Each build is charged only for the filament used in the full-plate slice. Printing the triangular fit-test parts separately will use additional material. The board price includes tax. Estimates exclude the USB cable, printer, tools, electricity, shipping and failed prints.

## 3D-Printed Enclosures

[View the enclosures and print profile on MakerWorld](https://makerworld.com.cn/zh/models/3514184) · [Download source files from GitHub (STL, STEP, 3MF)](https://github.com/mmer1435/AI-Monitor/tree/main/hardware/enclosures/)

Two fixed-angle enclosure designs are available under the [MIT License](hardware/enclosures/LICENSE). You may print, modify and redistribute the designs.

### Option 1 — Tablet Enclosure R4

**✅ Physically tested and functional. Recommended for first-time builds.**

![Tablet enclosure stand](docs/images/tablet-r4.png)

The tablet design keeps the body compact while simplifying printing and assembly.

The front cover snaps onto the rear housing. Two removable feet hold the screen at a fixed 50° angle to the desk. Remove the feet for easier storage.

- Screwless assembly without threaded inserts or adhesive.
- Four printed parts with no supports required.
- Clearance for the USB connector and display ribbon cables.
- Print projects with and without a brim.
- Approximately 71 g of PLA.

[Download tablet enclosure files](hardware/enclosures/tablet-r4/) · [With brim](hardware/enclosures/tablet-r4/Full.3mf) · [Without brim](hardware/enclosures/tablet-r4/Full-NoBrim.3mf)

### Option 2 — Triangular Enclosure V1.1

**⚠️ Not physically tested. CAD geometry and slicing checks have passed. Physical fit and assembly remain unverified.**

![Triangular enclosure design](docs/images/triangular-v1.1.png)

The triangular design integrates the stand into the housing. Triangular side walls and internal reinforcement support the display without separate external feet.

The board attaches to an internal carrier through its original mounting points. The rear housing is secured from underneath. The fixed 50° viewing angle is intended for permanent desktop placement.

- Three main components consisting of a bezel, internal carrier and rear housing.
- Screw-fastened construction for easier disassembly.
- Recesses for anti-slip feet.
- A separate fit-test project for checking tolerances before printing the complete enclosure.
- Approximately 104 g of PLA.

#### Additional hardware

| Component | Specification | Quantity |
| --- | --- | ---: |
| Socket head cap screws | M2.5 × 6 mm | 8 |
| Through-hole heat-set inserts | M2.5, 4 mm long, 4 mm OD | 4 |
| Adhesive rubber feet | Ø10 × 0.5 mm | 4 |

One additional insert is recommended for testing.

[Download triangular enclosure files](hardware/enclosures/triangular-v1.1/) · [Fit test](hardware/enclosures/triangular-v1.1/Fit-Test.3mf) · [Full build](hardware/enclosures/triangular-v1.1/Full.3mf)

### Which Design Should I Choose?

| Feature | Tablet | Triangular |
| --- | --- | --- |
| Physical testing | Passed | Pending |
| Design priority | Compact and easy to store | Integrated desktop housing |
| Viewing angle | Fixed 50° | Fixed 50° |
| External stand | Removable | None |
| Screws | None | 8 |
| Print supports | No | Yes |
| Estimated print time | 3 h 42 min | 5 h 36 min |
| Assembly difficulty | Lower | Higher |

Choose the tablet enclosure for a tested first build. The triangular design is available for users who prefer an integrated housing and are comfortable testing a prototype.

### Printing Recommendations

The supplied 3MF projects were prepared using the following equipment and settings.

- Bambu Lab A1
- 0.4 mm nozzle
- Bambu PLA Basic
- Textured PEI plate
- 0.20 mm nominal layer height

Open the 3MF files as projects in Bambu Studio and preserve the original scale and orientation. STL files are available for other slicers. STEP files are provided for design modifications.

Disconnect power before assembly. Avoid applying pressure to the glass or ribbon cables. Material shrinkage, printer calibration and USB connector dimensions may affect the fit.

## Waveshare web flashing

Use only the original ESP32-S3-Touch-LCD-4.3 touch model, SKU 25948. Back up the existing firmware and data before writing. The AI Monitor project is not yet public on Waveshare. Wait for its listing. The factory demo in the [board directory](https://hub.waveshare.net/devices/ESP32-S3-Touch-LCD-4.3) is a different firmware.

1. Connect a data cable to **UART** and close any serial monitor or running host.
2. Once available, open the AI Monitor listing in desktop Edge or Chrome. Confirm the board and full image. Choose **网页直接烧录** and select the correct port.
3. Wait for verification, close the flasher and reset if necessary. Tap **体验演示** to explore three local examples. Tap **下一页 >** to move to the next example. Opening a card pauses the carousel. No real commands are sent.
4. Start the Windows host. Its first valid screen update replaces the local preview.

[Official browser guide](https://hub.waveshare.net/help/flashing) · [Manual flash and recovery](firmware/FLASH.md)

![A simulated request](docs/images/r4/07-confirm.jpg)

## Quick start

GitHub's **Download ZIP** contains source code. [Build a portable Windows package](docs/BUILD.md) or start with a trusted package for your version.

### Desktop only

1. Extract the entire portable package into a writable folder. Run `AI Monitor.exe`. The packaged app needs neither Python nor Rust.
2. Select **监测设置** (Monitoring settings). Choose apps and visibility, then **保存** (Save). All five adapters start enabled. A fresh installation shows status only.
3. Select **进入完整模式** (Full Mode). Open the control panel with F2 and choose **本机监测** (Local) or **模拟演示** (Demo).
4. Start a task in a supported desktop application. Select the lower part of a detail card to request a window switch. Check the actual session in the original app.

### With a pre-flashed touchscreen

Use the **Waveshare ESP32-S3 with the original 4.3-inch capacitive touchscreen**, 800 × 480, 16 MB flash and 8 MB PSRAM. Versions 4.3B, 4.3C and non-touch boards are unverified. Read the [board notes](firmware/BOARD.md) and [flash and recovery guide](firmware/FLASH.md) before writing to a board.

1. Check **仅状态** (Status Only) before connecting, especially if you imported older settings.
2. Connect a USB-C data cable to the **UART** port. Keep the Windows host running.
3. Check for **连接正常** (Connected) and verify the firmware version. If prompted, select the correct COM port. Check the cable, driver and competing serial programs if detection fails.

Handle approvals and answers in the original application. Demo actions only affect simulated data. Switching sources also changes what a connected display shows.

### Copy this prompt to an AI assistant

```text
Help me set up https://github.com/mmer1435/AI-Monitor on Windows.
Read README.en.md, docs/BUILD.md and PRIVACY.md. Check my local environment.
Verify an official portable package if one is available. Otherwise build
from source. Keep all assets, run --check-lite and --self-test, then verify
desktop monitoring. Without hardware, use Full Mode. With a display,
check the board SKU, UART port and firmware first. Ask before installing
dependencies or changing system settings. Never upload private work logs
or approve real requests. Do not flash hardware without separate approval,
a verified backup and a recovery plan. Report what passed, what was
skipped, any errors and how to exit.
```

## Status and controls

| Light | Meaning |
| --- | --- |
| Pulsing blue | Working, thinking or generating |
| Pulsing / solid green | Idle / complete |
| Yellow | Input, review or progress update pending |
| Orange | Interrupted, retrying or unable to read records |
| Red | Failure or high-risk alert |

F2 controls · F8 diagnostics · F9 devices · F10 compact mode. Closing the window hides it. Use **退出** (Exit) from the system tray to stop monitoring. Disable login startup before removing the folder.

## Data and development

Windows reads enabled local work records, processes and window information. There is no built-in cloud reporting. USB serial traffic is unencrypted. Connect only trusted hardware. Share synthetic examples when reporting issues.

[Architecture and protocol](docs/PROTOCOL.md) · [Copyright and source](COPYRIGHT.md) · [Application marks and dependencies](THIRD_PARTY_NOTICES.md) · [AI disclosure](AI_DISCLOSURE.md) · [Limitations](DISCLAIMER.md)

The Windows host and ESP32 firmware are licensed under [GPL-3.0-only](LICENSE). The 3D-printable enclosure designs are licensed under the [MIT License](hardware/enclosures/LICENSE).
