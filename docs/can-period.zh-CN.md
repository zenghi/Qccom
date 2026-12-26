# CAN 最近两帧只隔 10 ms，为什么周期显示 16 ms？

[English](embedded-debugging-en/17-can-period.md) · [逐帧回放](https://qccom-lab.violetgoldfinch1.chatgpt.site/can#mixed-10) · [下载离线实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/can-period.zip)

在 QCCOM 的 **工具箱 → 通信调试 → CAN 调试** 里，切换「时间顺序」和「按 ID」可以看到同一批记录的两个侧面。「时间顺序」显示收发明细。「按 ID」里的**周期是同一组接收帧的平滑间隔**，较早的一次长间隔仍会影响读数。

## 先找出四条接收记录

用[十条模拟记录](embedded-debugging-en/samples/can/trace.csv)或打开[网页回放](https://qccom-lab.violetgoldfinch1.chatgpt.site/can#mixed-10)。找到标准帧 `123`，只读 RX。样本用毫秒标注主机记录时刻。桌面端「时间顺序」以秒显示，所以 `0.060` 对应这里的 60 ms。

| 样本序号 | 主机时刻 | 和上次同组 RX 的间隔 | 平滑值 | 周期栏 |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 0 ms | — | — | — |
| 3 | 10 ms | 10 ms | 10 ms | 10 ms |
| 7 | 60 ms | 50 ms | 18 ms | 18 ms |
| 10 | 70 ms | 10 ms | 16.4 ms | 16 ms |

![标准帧 123 最近三次接收间隔分别为 10、50、10 ms，平滑值为 10、18、16.4 ms](embedded-debugging-en/samples/can/period.svg)

第二次接收时，用第一个间隔初始化周期。从第三次接收开始，每次取 **上次平滑值 × 0.8 + 本次间隔 × 0.2**。

- [第 7 条](https://qccom-lab.violetgoldfinch1.chatgpt.site/can#mixed-7)的间隔是 60 − 10 = 50 ms。计算得 10 × 0.8 + 50 × 0.2 = 18 ms。
- [第 10 条](https://qccom-lab.violetgoldfinch1.chatgpt.site/can#mixed-10)的间隔是 70 − 60 = 10 ms。计算得 18 × 0.8 + 10 × 0.2 = 16.4 ms。周期栏只显示整毫秒，下一次计算仍用 16.4。

## 换个条件再看

**去掉发送记录。** 原样本共 RX 7、TX 3、ID 2。标准帧 `123` 和扩展帧 `00000123` 的数值相同，但格式不同，分开统计。前者接收 4 次，最新数据为 `13`，周期显示 16 ms。后者在 5、35、65 ms 收到，周期为 30 ms。标准帧 `456` 只有 TX，不会单独出现在汇总表。[只看接收样本](https://qccom-lab.violetgoldfinch1.chatgpt.site/can#rx-7)后，两个汇总行保持不变。

**继续每 10 ms 接收一条标准帧。** 从 80 ms 起追加 12 条。[第 21 条](https://qccom-lab.violetgoldfinch1.chatgpt.site/can#steady-21)时内部值约为 10.549756 ms，显示 11 ms。[第 22 条](https://qccom-lab.violetgoldfinch1.chatgpt.site/can#steady-22)时降至约 10.439805 ms，首次重新显示 10 ms。只有新的同组 RX 才会推动这个计算。

**区分空值和零。** 给同组的前三条 RX 指定 0、0、10 ms。第一条没有上一次记录，显示「—」。[第二条](https://qccom-lab.violetgoldfinch1.chatgpt.site/can#zero-2)已有一个真实的零间隔，显示 0 ms。第三条计算得 0 × 0.8 + 10 × 0.2 = 2 ms。这个例子使用人为指定的时刻。实测源码显示，0.49 ms 也会取整显示为 0 ms，因此不能根据读数断定两帧在同一时刻到达。

## 离线复算

把 [can_period.py](embedded-debugging-en/samples/can/can_period.py) 和 [trace.csv](embedded-debugging-en/samples/can/trace.csv) 保存在同一个目录，用 Python 3.9 或更高版本运行。无需适配器。CSV 由示例脚本读取，CAN 调试页没有导入这份练习表的入口。

```sh
python3 can_period.py
python3 can_period.py --case steady
python3 can_period.py --csv > my-steps.csv
```

[参考表](embedded-debugging-en/samples/can/steps.csv)包含四种场景的 42 个快照。每行表示处理完该条记录后的状态。`std_gap_ms` 是标准帧最近的接收间隔，`std_period_ms` 是平滑值（保留六位小数），`std_display_ms` 是界面读数。扩展帧用 `ext_` 前缀。累计次数为 0 表示这一组尚未出现。

## 怎样判断实际设备的周期？

两版都按主机处理接收帧的时刻计算间隔。串口缓存、适配器和系统调度可能改变帧到达应用的时间。若要确认设备的发送周期，请将对应帧与硬件时间戳或独立采集记录对齐。单看周期栏无法判断设备是否漏发。

验证使用 [v1.9.7 统计逻辑](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/slcan.rs#L132-L178)、[3.3.0 源码快照](https://github.com/zenghi/Qccom/blob/5cc05121d51437fb3254b04021c2bfa5f834ddac/src/toolbox/slcan.rs#L135-L184)、[数值显示](https://github.com/zenghi/Qccom/blob/5cc05121d51437fb3254b04021c2bfa5f834ddac/src/app/toolbox.rs#L1104-L1144)和模拟时刻。未连接总线、发送报文或运行完整桌面程序。

[官网串口波形与采样时间](https://www.zenghi.com/qccom-guides/lab/serial-plot/) · [区分半帧超时和校验失败](frame-gap.zh-CN.md)
