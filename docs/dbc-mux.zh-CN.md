# CAN 事件在增加，温度为什么没更新？

[English](embedded-debugging-en/50-dbc-mux.md) · [回放 10 帧](https://qccom-lab.violetgoldfinch1.chatgpt.site/dbc#inlet) · [下载离线实验包](https://qccom-lab.violetgoldfinch1.chatgpt.site/dbc.zip)

打开[第 3 帧](https://qccom-lab.violetgoldfinch1.chatgpt.site/dbc#mode3)。此时已经过了 300 ms，入口仍显示 12.250 °C，出口仍显示 44.125 °C。看两个数下方的时间，读数分别来自 100 ms 和 200 ms。这一帧只产生了 `321.Mode`，两个温度通道都没有新增样点。

## 先看首字节，再算温度

[示例 DBC](embedded-debugging-en/samples/dbc-mux/temperatures.dbc) 定义了虚构温度站。`BO_ 801` 中的 801 是十进制，对应标准帧 ID `0x321`。首个数据字节 `Mode` 是选择器。`m1` 和 `m2` 复用余下两个字节，分别定义了自己的字节序。两者都把无符号原始值除以 8，再减 20，得到摄氏温度。

| 帧序号 | 数据字节 | 选择结果 | 本帧新增的温度 |
| --- | --- | --- | --- |
| 1 | `01 02 01` | `m1`，入口，小端，`0x0102` = 258 | `321.Inlet` 12.250 °C |
| 2 | `02 02 01` | `m2`，出口，大端，`0x0201` = 513 | `321.Outlet` 44.125 °C |
| 3 | `03 02 01` | Mode 为 3，未定义 `m3` | 无 |
| 4 | `01 02` | Mode 为 1，读不满 16 位 | 无 |
| 9 | `01 A0 00` | 入口，`0x00A0` = 160 | `321.Inlet` 0.000 °C |
| 10 | `02 00 A0` | 出口，`0x00A0` = 160 | `321.Outlet` 0.000 °C |

前两帧的末尾都是 `02 01`。入口信号从位 8 开始，第二个字节的最低位是起点，`02` 是低字节。出口信号从位 15 开始，第二个字节的最高位是起点，`02` 是高字节。只改选择器就会改变温度通道和数值。

[第 5 至 8 帧](embedded-debugging-en/samples/dbc-mux/sequence.tsv) 依次为同号扩展帧、远程帧、标准 ID `0x322` 和空数据帧。它们都有事件记录，均未产生新的 Mode 或温度样点。若不清楚记录中的长度字段，先看 [SLCAN 的 DLC](slcan-dlc.zh-CN.md)。

## 10 帧该除以几？

切到[第 10 帧](https://qccom-lab.violetgoldfinch1.chatgpt.site/dbc#zero2)，展开均值对照。`new_*` 列中的 `-` 要跳过，`0.000` 要计入。`last_*` 用于查看最近读数，不能当作新的测量结果重复计数。

- 入口有两个样点。`(12.250 + 0) ÷ 2 = 6.125 °C`。
- 出口也有两个样点。`(44.125 + 0) ÷ 2 = 22.0625 °C`。
- 如果将各自缺失的八条读数全部补零，再除以 10，就会得到 1.225 °C 和 4.4125 °C。本例的两个算术均值都会低估 80%。这里没有按时间加权。

## 离线复算

解压实验包后，在包含 [check_dbc.py](embedded-debugging-en/samples/dbc-mux/check_dbc.py) 的目录运行。使用 Python 3.9+ 标准库，Windows 可将 `python3` 换成 `py -3`。

```sh
python3 check_dbc.py --check
python3 check_dbc.py --replay
python3 check_dbc.py --payload "01 02"
python3 check_dbc.py --payload "01 A0 00"
```

校验应显示 `114 single records and 10 replay steps OK`。后两条命令分别只输出 Mode、输出 Mode 和零度入口读数。`--payload` 接受 0 至 3 个数据字节，不含帧头。脚本按本例的固定规则复算 [114 条参考记录](embedded-debugging-en/samples/dbc-mux/results.tsv)，修改 DBC 文件不会改变脚本的规则。

## 在 QCCOM 里对照

1. 在调试页日志工具栏打开「更多 → 采集分析 · VOFA+ / CAN → [文件 → 载入 DBC](../src/app/lab/ui.rs#L34-L67)」。选择 `temperatures.dbc`，预期显示 `DBC · 1 IDs`。
2. 载入后会[启用 SLCAN](../src/app/lab.rs#L437-L440)。观察内置 CAN 工具的后续记录。[采集循环](../src/app/lab.rs#L533-L575)记录收发事件，跳过远程帧的信号解码。重载定义不会重算已处理的帧。普通串口日志和两份 TSV 都不能直接代替 CAN 跟踪队列。
3. 核对[帧类型、ID 和分支](../src/capture/dbc.rs#L111-L133)，再看[各通道的样点](../src/capture.rs#L227-L243)。进一步了解[官网的采集与回放](https://www.zenghi.com/qccom-guides/lab/qrec/#start)。

验证范围为 `master` 的 `174d59a` 源码及其离线采集片段。[v3.6.0 预发布版](https://github.com/zenghi/Qccom/releases/tag/v3.6.0) 的相关源码一致，[v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) 无此 DBC 入口。未运行 Windows 或 Linux 桌面程序，未连接设备或发送真实帧。
