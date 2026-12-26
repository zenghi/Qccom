# 串口日志换卷后，怎样查出少了哪一个序号？

简体中文 · [English](embedded-debugging-en/06-serial-parts.md)

上一卷以 `seq=000199` 结束，下一卷从 `seq=000200` 开始。接缝连得上，可下一行却是 `seq=000202`。如果只对照两个文件的首尾，就会漏掉卷内的缺号。

这份练习沿用 [QCCOM 官网分卷指南](https://www.zenghi.com/qccom-guides/serial/serial-log/) 的连续计数器。假设一个设备在一次测试中从头到尾逐条加一。先用模拟数据试五种情况，再检查自己的测试录制。

## 不接开发板，先跑五组对照

打开 [check_parts.py](embedded-debugging-en/samples/serial/check_parts.py)，点击 **Download raw file**。在下载目录打开终端，使用 Python 3.8 或更新版本，只需标准库。Windows 运行 `py -3 check_parts.py --demo`，Linux 运行 `python3 check_parts.py --demo`。样本只在内存中生成。

每组的 A 卷都是 198、199。输出中 `boundary` 表示跨卷比较，`within` 表示卷内比较。`B:2` 指 B 卷的第 2 行。

| B 卷序号 | 检查结果 | 可以得出的结论 |
| --- | --- | --- |
| 200、201 | `OK` | 四条记录依次加一 |
| 201、202 | `GAP (1 skipped)` | 在两卷之间未见 200 |
| 199、200 | `REPEAT` | 相邻两条编号相同，需核对发送端是否重发 |
| 0、1 | `BACKWARD` | 编号变小，先查重启、计数器回绕和文件顺序 |
| 200、202 | `OK`，随后 `GAP (1 skipped)` | 缺号出现在 B 卷内部 |

最后一组应输出以下三行。第一行只说明接缝连续，末行汇总全部异常。

```text
boundary A:2 -> B:1  199 -> 200  OK
within B:1 -> B:2  200 -> 202  GAP (1 skipped)
RX records: 4 | discontinuities: 1
```

## 检查自己的分卷

1. 新建空目录。在 QCCOM 中选**文本**视图，在[设置里的日志选项](USER_GUIDE.zh-CN.md#串口录制与自动保存)设置分卷。快速试验可把分卷时长设为 1 分钟，大小设为 0，然后开始录制。让测试源每行只发 `seq=` 加 1 至 10 位十进制数字，以换行结束。时间戳和方向由 QCCOM 写入。让设备持续发送，等下一卷也有 RX 记录后再正常停止录制。
2. 确认各卷来自同一次测试，用实际文件名替换示例，按录制先后逐个传入路径。脚本只读本地文件，逐行扫描，不依赖屏幕上保留的行数。Windows 可将下方的 `python3` 换成 `py -3`。

```sh
python3 check_parts.py capture.log capture_002.log
```

一条符合约定的录制行如下。

```text
2026-11-18 12:00:00.100 RX seq=000199
```

脚本接受 LF 或 CRLF 行尾，跳过带标准前缀的 `TX`、`RB` 和 `##` 行。每卷至少需要一条 RX。遇到半行、超过 64 KiB 的行、其他 RX 正文或无法读取的文件，会报告 `INCOMPLETE`。请先保留原件，核对输入格式。脚本不会猜测如何拼接残行。

检查文件时，退出码 `0` 表示相邻编号都加一，`1` 表示发现异常，`2` 表示检查未完成。程序列出每个接缝和前十处卷内异常，汇总数包括其余异常。`--demo` 展示预设结果，正常演示完返回 `0`。

## 文件名跳号和记录缺号要分开查

以 `capture.log` 为首卷时，[这份 master 源码](https://github.com/zenghi/Qccom/blob/2ab0cfbbb09db0d772f9d9188ed238ae2b908f38/src/record.rs#L81-L119)会跳过已存在的 `capture_002.log`，尝试创建 `capture_003.log`。[v1.9.7 的换卷代码](https://github.com/zenghi/Qccom/blob/v1.9.7/src/app.rs#L1255-L1276)可能覆盖同名文件。因此每次都用空目录，避免把上次录制的文件混进来。

这里只能判断所给记录之间的序号变化。测试开头或末尾是否缺失，需要与发送端的起止编号和总数对照。若需区分设备重启与回绕，可额外记录启动标识和计数器位宽，分段核查。单凭缺号无法定位丢失环节。若设备使用可重复的请求编号，可另做[交错请求筛选练习](https://qccom-lab.violetgoldfinch1.chatgpt.site/#log)。
