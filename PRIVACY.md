# Privacy · 隐私

The Windows host checks running processes and windows. Enabled adapters read local work records in the current Windows profile. WorkBuddy can also query a stop button through UI Automation. See [record locations](rust-host/src/sources/reader.rs). No separate API key is required. AI Monitor has no built-in cloud reporting or automatic log upload.

By default all five adapters are enabled and task details can be shown. Before connecting a display, open **监测设置 → 隐私显示 → 仅状态 → 保存** to limit displayed information. Disable individual adapters to stop reading them. Filtering cannot catch every secret.

USB serial traffic is unencrypted and has no cryptographic device authentication. Use a trusted display. The host requests clearing on lock, and the firmware clears the view after a communication timeout. Check the screen before leaving it unattended. Switching windows can invoke a registered application handler.

Preferences live in `config/settings.json` with an optional `previous.json`. Startup and exit events rotate across two files of up to 128 KiB each under `logs/`. F8 recording or exports add diagnostics. Inspect them before sharing. Disable login startup, quit from the tray and remove the unpacked directory to uninstall.

上位机按所启用的应用读取本地工作记录、进程和窗口信息。默认五款全开并完整显示，过滤无法保证清除所有敏感信息。“仅状态”限制显示内容，停止读取某款应用须关闭其监测开关。程序没有内置云端上报或自动上传日志功能。串口明文传输，仅连接可信设备。导出诊断前请检查隐私，勿公开分享个人配置、原始日志、令牌或含任务内容的截图。
