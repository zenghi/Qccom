# CAN 日志都以 1122 结尾，哪一条带有数据 11 22？

[English](embedded-debugging-en/45-slcan-dlc.md) · [逐行拆解](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan#data) · [下载八条原文、解析结果和 Python 脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan.zip)

**先看首字符和数据长度码（DLC）。** 下面三条串口记录的最后四个字符完全相同。只有第一条的数据区有两个字节。

```text
t12321122
t12301122
r12321122
```

## 沿着原文找边界

本例使用经典 CAN 的 SLCAN 文本。首字符小写时，接下来 3 位是十六进制 ID。大写时读 8 位。再读一位 DLC，本练习范围为 0 至 8。数据帧（`t`、`T`）每个字节占两个十六进制字符。远程帧（`r`、`R`）用 DLC 表示请求的数据长度，自身不带数据。

| 串口原文 | 类型和 DLC | QCCOM 数据列 | 数据区后剩余字符 |
| --- | --- | --- | --- |
| [t12321122](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan#data) | 数据帧，2 | `11 22` | 无 |
| [t12301122](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan#empty) | 数据帧，0 | 空白 | `1122` |
| [r12321122](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan#remote) | 远程帧，2 | `RTR` | `1122` |
| [t123211221A2B](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan#stamp) | 数据帧，2 | `11 22` | `1A2B` |

最后一条特意附加了四位模拟时间戳。把 DLC 从 2 改成 4，保留其他字符，重新得到的四个数据字节就是 `11 22 1A 2B`。QCCOM 读满所需数据后就忽略剩余字符，重新编码也不会带回它们。仅凭后缀长度无法认定时间戳，请核对适配器设置并保留原始串口行。

## 「按 ID」只剩 RTR，怎样找回之前的数据？

按默认快捷键 `Ctrl+Shift+B` 打开「工具箱 → 通信调试 → CAN 调试」。有接收记录时，切换到「时间顺序」找同一 ID 较早的行。没有适配器时，在网页中逐条选择[八条合成记录](embedded-debugging-en/samples/slcan-dlc/frames.txt)。行号来自样例文件。

1. 第 1、4 行都收到 `11 22`。第 5 行是同一标准 ID 的远程帧，所以「按 ID」的最新数据变为 `RTR`，次数为 5。
2. [第 6 行](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan#short)只有 `t1232`，声明两个数据字节却没有提供。它没有进入接收列表。第 5 行 `r1232` 则能正常解析。
3. 第 7 行的扩展 ID `00000123` 与标准 ID `123` 数值相等，单独分组。[到第 8 行](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan#ext-rtr)显示 `RX 7`、`TX 0`、`ID 2`。两组次数分别为 5 和 2，最新值均为 `RTR`。在「时间顺序」中，第 1、4、7 行仍有 `11 22`。

## 离线核对

解压后在样例目录运行 [split_frame.py](embedded-debugging-en/samples/slcan-dlc/split_frame.py)，需 Python 3.8 或更新版本。第一条命令自动核对[参考结果](embedded-debugging-en/samples/slcan-dlc/frames.tsv)。第二条只改 DLC。脚本对 ID、DLC 和字符范围的限制比原解析器严格。剩余字符只用于观察分界，不验证适配器协议。

```sh
python3 split_frame.py
python3 split_frame.py t123211221A2B t123411221A2B
```

已对照 [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) 与 [v3.6.0 预发布版](https://github.com/zenghi/Qccom/releases/tag/v3.6.0) 的[帧解析](https://github.com/zenghi/Qccom/blob/740f319fe92267e1281e7cef0217d128e2f582ee/src/toolbox/slcan.rs#L27-L86)和[列表显示](https://github.com/zenghi/Qccom/blob/740f319fe92267e1281e7cef0217d128e2f582ee/src/app/toolbox.rs#L1070-L1155)。实测用无窗口 egui 处理合成输入，没有连接总线或运行桌面安装包。「时间顺序」中的秒数使用本机计时。延伸阅读可看[字符与字节](https://www.zenghi.com/qccom-guides/serial/xcom/#start)与[按 ID 计算周期](can-period.zh-CN.md)。
