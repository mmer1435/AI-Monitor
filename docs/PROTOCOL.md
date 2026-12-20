# USB UART v2 · 通信协议

The [Rust host](../rust-host/src/usb) reads enabled local sources and projects the active view. The [firmware](../firmware/main/wire.c) validates frames, updates LVGL and returns touch intentions. The host retains responsibility for navigation and privacy.

**Transport** · UART0, 921600 baud, 8N1. One UTF-8 JSON object per line. Limit 8,192 bytes plus newline. The envelope contains `v`, `seq`, `cmd`, `data`. The host paces full frames in 128-byte chunks. Keep that pacing until loss and latency are retested.

| Direction | Command | Meaning |
| --- | --- | --- |
| Display → PC | DEVICE_READY | Device model, firmware, device identifier and boot ID |
| PC → Display | HELLO | Bind the boot and link identifiers |
| Display → PC | ACK | Acknowledge a sequence number |
| PC → Display | FULL_SYNC | A complete view with revision, cards, pending requests, time and sleep state |
| Both | PING / PONG | Keepalive and drop counters |
| PC → Display | PC_LOCK | Clear sensitive content |
| Display → PC | TOUCH | Action, target, revision and value for host validation |

An acknowledgement confirms receipt, not physical pixels. Identifiers protect against stale events and accidental mix-ups. They do not authenticate devices or encrypt data.

协议 v2 当前允许五个不同应用编号（0 到 4），每页最多四个请求。快照包含当前页显示信息。断开约三秒后板端清屏并等待新连接。锁屏、切换会话和重连后不得重放旧操作。详情导航只有在目标持续有效时允许短时间跨画面更新，不能把这个例外用于审批或选择。真实审批仅在原应用处理。

For synthetic message examples see [wire_check.py](../firmware/tools/wire_check.py). Rust link tests cover the host state machine independently.
