# AI Monitor 5.1 固件板级说明

面向微雪 ESP32-S3-Touch-LCD-4.3 触摸版，SKU 25948，ESP32-S3-WROOM-1-N16R8。4.3B、4.3C 和无触摸版的硬件未验证。本文描述软件配置和待实测项目，不代表已经点亮实体屏幕。

## 资料与版本

[产品与引脚](https://docs.waveshare.net/ESP32-S3-Touch-LCD-4.3/) · [原理图及芯片资料](https://docs.waveshare.net/ESP32-S3-Touch-LCD-4.3/Resources-And-Documents/) · [ESP-IDF 示例说明](https://docs.waveshare.net/ESP32-S3-Touch-LCD-4.3/ESP-IDF/) · [USB 与 CAN 复用说明](https://docs.waveshare.net/ESP32-S3-Touch-LCD-4.3/FAQ/)

2026-12-14 查阅时，网页列出了 09_lvgl_v9_demo，但[中文站下载包](https://files.waveshare.net/wiki/ESP32-S3-LCD-4.3/ESP32-S3-Touch-LCD-4.3-Demo.zip)和[英文站下载包](https://files.waveshare.com/wiki/ESP32-S3-Touch-LCD-4.3/ESP32-S3-Touch-LCD-4.3-Demo.zip)均为 64,753,079 字节，ESP-IDF 示例止于 08_lvgl_Porting，内附 LVGL 8.4.0。本项目按其中 waveshare_rgb_lcd_port.c 和 .h 的 RGB 引脚、时序及 GT911 复位顺序适配，采用 ESP-IDF 5.5.2 新版 I²C 主机 API 和 LVGL 9.2.2 的显示、触摸接口。

## 板级分配

| 功能 | 连接与配置 |
| --- | --- |
| ST7262 显示 | 800 × 480，RGB565，PCLK 16 MHz 下降沿，水平和垂直同步均为脉宽 4、后沿 8、前沿 8 |
| LCD 信号 | HSYNC GPIO46，VSYNC GPIO3，DE GPIO5，PCLK GPIO7 |
| LCD 数据 D0 至 D15 | GPIO14、38、18、17、10、39、0、45、48、47、21、1、2、42、41、40 |
| I²C0 | SDA GPIO8，SCL GPIO9，400 kHz。CH422G 使用 0x24 和 0x38 |
| GT911 | EXIO1 复位，GPIO4 在复位期间拉低以选择 0x5D，随后设为输入。探测失败再尝试 0x14。两者均无响应时继续显示，触摸不可用 |
| 背光 | EXIO2 使能，只有开与关。EXIO3 与 EXIO4 保持高电平；EXIO5 保持低电平，避免背光变化影响 USB 选择 |
| 通信 | 首版用丝印 UART 的 Type-C 接口经 CH343P 连接 UART0。原生 USB 的 GPIO19、20 已保留，固件未启用 USB CDC 或 CAN |

构建时按本机 ESP-IDF 环境运行 `idf.py build`。工程默认锁定 esp32s3，首次配置需要取得 lvgl/lvgl 9.2.2。若工程路径中的中文影响工具链，可使用英文路径的独立构建副本。使用本项目的 sdkconfig.defaults 新建配置，避免继承示例的 8 MB Flash 设置。不要把 IDF monitor 和上位机同时连接到同一端口。应用控制台与引导程序日志关闭，ROM 启动时仍可能发出少量串口文本。

## 运行方式

- CPU0 初始化板级驱动。两帧 PSRAM 缓冲共 1,536,000 字节，两个 10 行 DMA 缓冲共 32,000 字节。LVGL 采用双缓冲 DIRECT 模式，末块更新后切换帧并等待 RGB 驱动确认。连续两次等待超时会触发系统异常恢复。
- CPU1 运行 LVGL 定时任务。其他任务修改界面前调用 `board_lock(timeout_ms)`，成功后配对调用 `board_unlock()`。非正超时表示一直等待。初始化期间先关闭背光，第一帧准备好后由应用开启。
- 触摸按约 16 毫秒间隔轮询 GT911，只接受单触点。多触点、坐标越界、按下期间数据超时或总线出错会取消当前触摸。触摸响应与多点防误触仍需实机测试。
- Flash 与八线 PSRAM 均为 80 MHz。字体、图标通过 `assets/monitor.bin` 静态链接进应用。每个应用槽为 0x7B0000 字节，另有 64 KiB NVS、8 KiB OTA 元数据、4 KiB PHY 和尾部 512 KiB 预留。第二应用槽预留给后续升级，当前没有自动 OTA。

## 到货验证

1. 核对 PCB 型号、触摸排线和 UART 丝印。先运行出厂示例并确认屏幕和触摸可用，保留官方恢复固件。
2. 使用可传输数据的 USB 线和供电充足的端口。初测核对背光、红绿蓝色序、文字、四角点按、滑动和多触点取消。
3. 检查主屏熄灭、亮起、锁屏、解锁、断线重连及插拔冷启动。验证关背光不使串口掉线，旧触摸不会提交。
4. 连续切换首页和详情，观察撕裂、漂移、花屏、触摸卡顿与内存余量。记录样本与失败次数后再确定渲染及通信性能。
