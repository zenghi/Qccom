# 跨过午夜，回放等了 200 毫秒，为什么时间差显示 +0 ms？

[English](embedded-debugging-en/33-replay-clock.md) · [仅时分秒](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock#short-2-1) · [完整日期](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock#dated-2-1) · [下载八份日志和检查脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock.zip)

看到 **+0 ms** 时，先看原始日志里有没有日期。下面三行只保留了时分秒。若在同一天解析，QCCOM 会给它们填上同一个本地日期。第 2 行看起来比第 1 行早了将近一天。

~~~text
23:59:59.900  seq=000198
00:00:00.100  seq=000199
00:00:00.450  seq=000200
~~~

[日志时间差](https://github.com/zenghi/Qccom/blob/754bb36cb8222a2f6aae658b64cdc9c3500df2e9/src/app.rs#L1963-L1967)比较缓冲区里的相邻记录，显示时把负数归零。[回放](https://github.com/zenghi/Qccom/blob/754bb36cb8222a2f6aae658b64cdc9c3500df2e9/src/app/logx.rs#L427-L457)则从首个时间戳起算。第 2 行的偏移是 −86,399,800 毫秒，补一天后正好是 200 毫秒。

## 用两份文件查第 2 行

新开空白离线会话，关闭脚本、自动应答和录制。在侧边栏的「更多 → 显示」开启「时间差」，用「回放日志文件」分别按 1× 回放以下文件。第 1 行之前可能有系统消息，直接找到 `seq=000199`。普通「打开日志文件」只供查看。

| 样本 | 第 2 行时间差 | 第 3 行时间差 | 三行预定时刻（毫秒） |
| --- | ---: | ---: | --- |
| [只有时刻](embedded-debugging-en/samples/replay-clock/short.log) | +0 ms | +350 ms | 0、200、550 |
| [从 12 月 31 日到 1 月 1 日](embedded-debugging-en/samples/replay-clock/dated.log) | +200 ms | +350 ms | 0、200、550 |

把[播放速度改为 2×](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock#dated-2-2)，第 2 行的理论等待缩短到 100 毫秒，完整日期样本的时间差仍是 +200 ms。要保留现场时间，优先保存原始日志。复制时选整行并用「复制（含时间戳）」。如果原始日期已经丢失，复制操作无法找回真实日期。

## 回放好像停住了

**以下长延迟样本请用网页或离线脚本检查。** 假设第一行是同一天的 `14:00:00.000`。第二行改动 1 毫秒，结果可能相差近半天。

| 第 2 行 | 回退量 | 1× 下的预定等待 |
| --- | --- | ---: |
| [02:00:00.001](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock#less-2-1) | 少于 12 小时 | 0 ms |
| [02:00:00.000](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock#edge-2-1) | 正好 12 小时 | 0 ms |
| [01:59:59.999](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock#over-2-1) | 多出 1 毫秒 | 43,199,999 ms |

当前偏移比**上一条的预定时刻**早超过 12 小时，程序才加一次 24 小时。然后取调整后的偏移与上次预定时刻中较晚的值。完整日期也经过这条判断。[缺时间或乱序](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock#missing-6-1)时，先检查文件顺序。第 4 行没时间，第 5 行回退，两行都排在第 1 秒。第 6 行的原始时间差有 1,050 毫秒，排时却只前进 250 毫秒。

## 进度 75% 还要等多久？

给[官网接缝示例](https://www.zenghi.com/qccom-guides/serial/serial-log/#example)的四个序号配上模拟时间。三行在第 1 秒内到期，最后一行要到第 4 秒。[原样本](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock#rollback-3-1)处理了 114/152 字节，进度 75%。[只加长末行](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock#long-last-3-1)后变成 114/228 字节，进度 50%。两份文件都还剩 3 秒。以上按 LF 换行计算。

默认分支 `754bb36` 和 v3.6.0 预发布版[按字节计算](https://github.com/zenghi/Qccom/blob/754bb36cb8222a2f6aae658b64cdc9c3500df2e9/src/app/logx.rs#L314-L317)。稳定版 v1.9.7 [按行数计算](https://github.com/zenghi/Qccom/blob/bee8f86a5242a844a7f24499effbebb0876124b0/src/app/logx.rs#L157-L174)，两次都是 3/4。旧版回放不保留同样的源时间，请只对照排时和行数进度。

## 在本地查自己的日志

解压后用 Python 3.8+ 运行[脚本](embedded-debugging-en/samples/replay-clock/clock.py)。把文件名换成本地路径即可。输出只含行号、时间、累计字节和规则，不含正文。

~~~sh
python3 clock.py --check
python3 clock.py --log short.log
python3 clock.py --log over.log
~~~

对照[预期表](embedded-debugging-en/samples/replay-clock/expected.csv)的 `delta_ms`（显示前的非负毫秒值）、`at_ms`（预定时刻）和 `step_ms`（相邻排时间隔）。一份文件只用一种格式，保留三位毫秒。脚本假定固定时区，纯时刻在同一天解析。相邻时间缺失时留空。已用隔离编译的 Rust 函数和模拟时钟验证，未测试完整客户端、夏令时切换或设备。实际刷新时间可能有偏差。
