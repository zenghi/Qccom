# Modbus TCP 读两路温度，为什么切换字序只改变一路？

[English](embedded-debugging-en/13-modbus-float.md) · [下载本机模拟从站、报文和示意图](https://qccom-lab.violetgoldfinch1.chatgpt.site/modbus-float.zip)

假设两路温度相差 5 °C，读回的两个数却都接近 25 °C。打开[四个寄存器的初始读数](https://qccom-lab.violetgoldfinch1.chatgpt.site/float#0-4-abcd)，再[开启字交换 CDAB](https://qccom-lab.violetgoldfinch1.chatgpt.site/float#0-4-cdab)。观察数值变化时，留意 RX 报文是否跟着变了。

| 通道 | 寄存器偏移 | 接收顺序 | 关闭字交换（°C） | 开启 CDAB（°C） |
| --- | --- | --- | ---: | ---: |
| T1 | 0、1 | `41C8 41C8` | 25.03212 | 25.03212 |
| T2 | 2、3 | `41C8 41F0` | 25.032196 | 30.03212 |

本例的每个温度都是 IEEE 754 单精度浮点数，占两个 16 位寄存器，低字在前。CDAB 将两个字调换位置，字内的字节顺序不变。T1 的两个字恰好相同，无法用它判断字序。T2 的高字 `41F0` 放到前面后，才还原出已知的 5 °C 温差。

![四个寄存器按两种字序解释，底部展示跨通道的错读](embedded-debugging-en/samples/modbus-float/float-pairs.svg)

## 先用 Python 自检

保存 [word_order.py](embedded-debugging-en/samples/modbus-float/word_order.py)，在文件所在目录用 Python 3.9 或更高版本运行。自检只用标准库，在内存中核对 10 种有效读取范围，并列出三组可能的相邻字对，不打开端口。

```sh
python3 word_order.py --check
```

## 用 QCCOM 读取一次

运行以下命令启动只读模拟从站，保持终端开启。

```sh
python3 word_order.py
```

1. 在 QCCOM 中选择 **TCP → 客户端**，连接 `127.0.0.1`，端口 `15020`。如端口已占用，可用 `python3 word_order.py --port 0` 启动，按终端打印的端口连接。
2. 在日志工具栏打开 **⋯ → Modbus 主站**，关闭**轮询**。从站填 `1`，功能选 **03 读保持寄存器**。起始地址框自带 `0x`，填 `0000`。数量填十进制 `4`，它表示寄存器个数。
3. 显示选 **HEX**，点一次**发送**。等待“读取成功”且成功计数增加后，再对照[报文记录](embedded-debugging-en/samples/modbus-float/frames.txt)中的第一组响应。等待时不要改地址。超时后界面可能仍保留上次读数。不同请求的前两个字节是事务号，可以不同。
4. 显示选 **FLOAT**，先关闭再开启**字交换 CDAB**。两次使用同一份接收数据，无需重发。“原始值”保持收到的顺序，“数值”按所选字序显示。

## 再检查配对边界

保持 CDAB 开启。每次改地址或数量后，都要重新发送并等待读取成功。

- [从 0000 读 3 个字](https://qccom-lab.violetgoldfinch1.chatgpt.site/float#0-3-cdab)。T2 只剩一个字，末行原始值为 `41C8`，数值显示 `—`。
- [从 0001 读 2 个字](https://qccom-lab.violetgoldfinch1.chatgpt.site/float#1-2-cdab)。第一个字来自 T1 的后半段，第二个字来自 T2 的前半段。两种字序都算出 **25.03212**，这个数却不代表任何一路温度。
- [从 0002 读 2 个字](https://qccom-lab.violetgoldfinch1.chatgpt.site/float#2-2-cdab)。读到完整的 T2，结果为 **30.03212 °C**。

断开连接即可停止模拟从站。它只在本机接受一个客户端。实际设备的通道边界、数据类型和字序以厂商寄存器表为准。手册若使用 40010 这样的编号，可先按[官网地址换算指南](https://www.zenghi.com/qccom-guides/network/modbus/)核对协议偏移。

练习使用合成数据，核对了 [v1.9.7](https://github.com/zenghi/Qccom/blob/bee8f86a5242a844a7f24499effbebb0876124b0/src/app/dbgtools.rs#L334-L454) 和 [3.2.0 源码快照](https://github.com/zenghi/Qccom/blob/be9992cb6564bcaddde295ad7d8fec94c72830f5/src/app/dbgtools.rs#L372-L492)的相关逻辑。测试覆盖本机回环与源码节选，未验证桌面安装包或实际 PLC。
