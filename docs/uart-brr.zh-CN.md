# STM32F1 串口设为 115200，为什么发出来只有 57600？

[English](embedded-debugging-en/22-uart-brr.md) · [离线计算脚本](embedded-debugging-en/samples/baud/baud.py) · [60 组对照数据](embedded-debugging-en/samples/baud/rates.csv)

把日志口从 USART1 换到 USART2 后，固件里的目标仍是 115200，电脑却要选 57600 才能读出启动信息。先查两项数据，**新串口的外设时钟是多少，初始化后 BRR 实际是多少**。在下面的例子里，时钟减半，分频寄存器保留了旧值。

## 在 QCCOM 里复算

以 STM32F103xB 的异步串口、16 倍采样为例。假设 PCLK2 为 72 MHz，PCLK1 为 36 MHz。[这版 STM32F1 HAL](https://github.com/STMicroelectronics/stm32f1xx-hal-driver/blob/a56ee24aeeff053494f33c4e8fc9598cf569f0d0/Src/stm32f1xx_hal_uart.c#L3774-L3795) 对 USART1 取 PCLK2，对 USART2 取 PCLK1。请按自己的时钟树取值，CPU 主频和定时器时钟都可能与这里不同。

1. 打开 **工具箱 → 计算 → 波特率计算**，在 **波特率** 填入 `115200`。
2. 在 **时钟** 输入 `72M`，再改为 `36M`。每次都读 **STM32 BRR (OVER16)** 一行。这个计算器不会读取或修改板上的寄存器。
3. 对照初始化后的 BRR 读数。下表最后一行假设旧值没有更新，需按实际时钟反算。

| 场景 | 外设时钟 | BRR | 推算波特率 | 相对 115200 的误差 |
| --- | ---: | --- | ---: | ---: |
| USART1，QCCOM 与 HAL 相同 | 72 MHz | `0x0271` (625) | 115200.0 | +0.00% |
| USART2，QCCOM 结果 | 36 MHz | `0x0139` (313) | 115016.0 | −0.16% |
| USART2，F1 HAL 结果 | 36 MHz | `0x0138` (312) | 115384.6 | +0.16% |
| USART2，沿用旧值 | 36 MHz | `0x0271` (625) | 57600.0 | −50.00% |

在这种采样模式下，按整个 BRR 的整数值计算，**波特率 = 外设时钟 Hz ÷ BRR**。读到 625 时，36,000,000 ÷ 625 正好是 57600。若读到 312 或 313，单靠这一档差异解释不了速率减半。继续核对实际时钟和启动阶段是否重新配置了串口。

## 为什么 312 和 313 都可能出现？

- [QCCOM 的计算](https://github.com/zenghi/Qccom/blob/481f5685324ad621415636a35d6e598e1f083213/src/toolbox/baud.rs#L13-L28)直接把 36,000,000 ÷ 115200 得到的 312.5 取整，正数恰好一半时向上取到 313。
- [F1 HAL 的宏](https://github.com/STMicroelectronics/stm32f1xx-hal-driver/blob/a56ee24aeeff053494f33c4e8fc9598cf569f0d0/Inc/stm32f1xx_hal_uart.h#L866-L874)先把 312.5 ÷ 16 得到的 19.53125 截到 19.53。再将小数部分乘 16，0.53 × 16 = 8.48，取整后为 8。合起来是 19 × 16 + 8 = 312。

**试着只改目标值。** 保持 36 MHz，在计算器里依次输入 `115148`、`115149`、`115200`、`115201`。QCCOM 依次给出 313、313、313、312，脚本里的 HAL 算法给出 313、312、312、312。在实测的 115100 到 115300 共 201 个整数目标中，只有 115149 到 115200（含两端）出现差异。

## 用 0x55 的边沿核对

![非反相 8N1 发送 0x55。从起始位下降沿到停止位开始的上升沿跨 9 位。36 MHz 下，BRR 为 313、312 和 625 时，分别用时 78.25、78.00 和 156.25 微秒。](embedded-debugging-en/samples/baud/uart-55.svg)

如有独立测试板，让板端 TX 发送单个字节 `0x55`，采用非反相 8N1、低位先发。示波器或逻辑分析仪上，从起始位下降沿量到停止位开始的上升沿，跨 **9 个位宽**，完整一帧是 10 位。用 9,000,000 除以这段时间的微秒数，即可估算波特率。

约 156 µs 和约 78 µs 很容易区分。两个相邻分频值却只差 0.25 µs，需要考虑采样分辨率和时钟误差。电脑端日志时间戳无法测量位宽。可参考[两次复位采集启动日志](https://www.zenghi.com/qccom-guides/serial/putty/)，先确认 HEX 字节是否稳定。若字节正确而中文仍显示异常，再做[编码对照](https://qccom-lab.violetgoldfinch1.chatgpt.site/#decode)。

## 离线复现

进入[样本目录](embedded-debugging-en/samples/baud/)，用 Python 3.8 或更新版本运行。前两项为整数 Hz 和目标波特率，可选的 `--brr` 接受十进制或带 `0x` 前缀的寄存器值。

```sh
python3 baud.py 36000000 115200 --brr 0x0271
python3 baud.py 36000000 115149
python3 baud.py > reproduced.csv
```

不带参数时输出 5 种时钟 × 12 种常用波特率。42 组 BRR 相同，4 组相差一档，14 组超出本例的 16 倍采样范围，标为 `NA`。例如时钟为 `8M`、波特率为 `921600` 时，QCCOM 不列出 OVER16 行，下方对应的快捷项显示横线。

已在 Linux 上运行 QCCOM 的 Rust 计算模块和上述 C 宏，未运行桌面界面或测量实物。图中均为理论时间。误差仅描述分频结果，实际通信还取决于两端时钟、帧格式和接收器容差。另见 [STM32F103xB 寄存器定义](https://github.com/STMicroelectronics/cmsis-device-f1/blob/c8e9a4a4f16b6d2cb2a2083cbe5161025280fb22/Include/stm32f103xb.h#L9463-L9514)和 [QCCOM 显示逻辑](https://github.com/zenghi/Qccom/blob/481f5685324ad621415636a35d6e598e1f083213/src/app/toolbox.rs#L898-L956)。
