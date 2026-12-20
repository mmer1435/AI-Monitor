# AI Monitor

**English** · [简体中文](README.zh-CN.md)　|　[Build](docs/BUILD.md) · [Add an adapter](docs/ADAPTERS.md) · [Privacy](PRIVACY.md)

Track AI tasks on a Windows desktop or a dedicated 4.3-inch USB touchscreen. See which sessions are working, which have finished and which need your input.

**No display required.** Try the simulator or monitor local applications in Full Mode. No additional AI API key or server is required. The interface is in Simplified Chinese.

| Windows host | Display firmware | Protocol | License |
| --- | --- | --- | --- |
| V5.1.2 · Rust · x64 | V5.1.10 · ESP32-S3 | USB UART v2 | [GPL-3.0-only](LICENSE) |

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

## Quick start

GitHub's **Download ZIP** contains source code. [Build a portable Windows package](docs/BUILD.md) or start with a trusted package for your version.

### Desktop only

1. Extract the entire portable package into a writable folder. Run `AI Monitor.exe`. The packaged app needs neither Python nor Rust.
2. Select **监测设置** (Monitoring settings). Choose apps and visibility, then **保存** (Save). All five adapters and full details are enabled by default.
3. Select **进入完整模式** (Full Mode). Open the control panel with F2 and choose **本机监测** (Local) or **模拟演示** (Demo).
4. Start a task in a supported desktop application. Select the lower part of a detail card to request a window switch. Check the actual session in the original app.

### With a pre-flashed touchscreen

Use the original **Waveshare ESP32-S3-Touch-LCD-4.3, SKU 25948** with touch, 800 × 480, 16 MB flash and 8 MB PSRAM. Versions 4.3B, 4.3C and non-touch boards are unverified. Read the [board notes](firmware/BOARD.md) and [flash and recovery guide](firmware/FLASH.md) before writing to a board.

1. Select **仅状态** (Status Only) in monitoring settings before connecting if details are sensitive.
2. Connect a USB-C data cable to the **UART** port. Keep the Windows host running.
3. Check for **连接正常** (Connected) and verify the firmware version. If prompted, select the correct COM port. Check the cable, driver and competing serial programs if detection fails.

Handle approvals and answers in the original application. Demo actions only affect simulated data. Switching sources also changes what a connected display shows.

### Copy this prompt to an AI assistant

```text
Help me set up https://github.com/mmer1435/AI-Monitor on Windows.
Read README.md, docs/BUILD.md and PRIVACY.md. Check my local environment.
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

[Architecture and protocol](docs/PROTOCOL.md) · [Copyright and source](COPYRIGHT.md) · [Third-party icons and dependencies](THIRD_PARTY_NOTICES.md) · [AI disclosure](AI_DISCLOSURE.md) · [Limitations](DISCLAIMER.md)

This repository does not include enclosure designs.
