# Adding an application · 如何拓展监测应用

The fastest experiment is to replace one of the five slots in a development copy. A sixth slot requires host, protocol and display changes. No runtime plugin loader is provided. Keep old numeric IDs stable for existing devices.

## 1. Define the evidence · 确定状态依据

Use documented or user-accessible local work events. Capture only synthetic examples in the repository. Model the beginning and end of a job, tool events, interruption, choice prompts, approvals and absent fields. Do not infer completion from silence or turn a missing counter into zero.

先在开发副本中替换一个现有槽位跑通流程。记录一条任务从开始、等待到完成的最小事件序列。使用自造的会话编号、标题和路径，不提交真实聊天、密钥或工具参数。

## 2. Connect a parser · 接入上位机

| File under [rust-host/src](../rust-host/src) | Responsibility |
| --- | --- |
| `model.rs`, `desktop.rs` | Stable ID, label, process and window identification |
| `sources/reader.rs`, `sources/lines.rs` | Local roots, candidate files, incremental reads and large records |
| `sources/mod.rs`, `sources/<app>.rs` | Route events and update one session at a time |
| `sources/reference.rs`, `audit.rs` | Independent F8 comparison and diagnostics |
| `monitor.rs`, `lifecycle.rs`, `dashboard.rs` | Scheduling, deduplication, session lifetime, rotation and interactions |
| `config.rs`, `gui/` | Preferences, visibility, preview, demo and settings |
| `usb/view.rs`, `usb/wire.rs` | Bounded payloads, opaque touch targets and navigation |

For a new slot, update application-sized arrays, loops and default order. Provide migration for saved five-slot preferences. Never globally replace the number 5. Some five-element lists describe unrelated timers. Keep older preferences readable and privacy settings intact.

增加第六款时，还要更新诊断、模拟、图标和打包清单。协议中的应用编号必须和固件保持一致。不得把旧配置自动恢复为更宽松的隐私设置。

## 3. Update the display · 同步固件

Review `firmware/main/wire.h` and `wire.c` for app capacity, ID validation, request routing, layout bits and pin arrays. In `ui.c`, review names, validity checks, time labels, touch targets and the icon size index. Regenerate matching assets. Keep the 8,192-byte frame limit or explicitly negotiate a compatible protocol revision. Gate changes for old firmware. Do not send a sixth ID to five-slot firmware.

## 4. Prove the change · 验收

Add synthetic events under [tests](../rust-host/tests) and cover concurrent work, partial writes, history rollover, hidden windows, large logs, lock, disconnect and stale touches. Compare the primary reader with the independent implementation. Run the [build checks](BUILD.md), test the device UI offline and label physical tests separately.

### 给 AI 开发助手的提示词

```text
请先阅读 docs/ADAPTERS.md、docs/PROTOCOL.md、docs/BUILD.md 和 PRIVACY.md。
我希望为 AI Monitor 接入【应用名和版本】。先分析我提供的脱敏事件，
列出可以证实的状态、缺失字段和需要改动的文件。禁止提交真实用户记录。
明确区分替换槽位和添加第六款。增加槽位时兼顾旧配置、固件和帧长度。
保留模拟与真实操作隔离。用合成样例验证，不自动审批，不自动刷机。
```
