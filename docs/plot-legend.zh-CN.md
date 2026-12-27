# 两路采样，为什么只画了一条线？

[English](embedded-debugging-en/32-plot-legend.md) · [回放五行](https://qccom-lab.violetgoldfinch1.chatgpt.site/legend#rx-5-5-auto) · [下载日志、会话与检查脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/legend.zip)

先点图例里的 **y**，再隐藏 **x**。你会看到一条数值为 61 的水平线。即使把两条线都隐藏，只要这五组采样仍在窗口里，导出的 [CSV](embedded-debugging-en/samples/plot-legend/rx-5s.csv) 仍有 10 行数据，先列 x，再列 y。

## 找到唯一一次变化

[五行模拟日志](embedded-debugging-en/samples/plot-legend/all-rx.log)取自[第 257 次重试](retry-backoff.zh-CN.md)前后的两组间隔。为便于回放，时间戳相隔一秒。第 3 行的 x 降到 60，下一行又回到 61。只读图例末值会错过这次变化。

1. 新开空白离线会话，关闭自动应答、脚本和写盘。按 Ctrl+Shift+W 打开波形图，自定义正则留空，选 30 秒窗口。
2. 用「回放日志文件」以 1× 回放 `all-rx.log`，结束后及时冻结。普通「打开日志文件」只供查看。窗口较窄时，从图例的「+N」找 y。
3. 在「保存波形 → 导出 CSV」中另存快照。每次换样本都从空白会话开始。关闭再打开波形图会保留历史。

| 单独回放 | 默认显示 | 窗口覆盖五行时的数据行数 |
| --- | --- | ---: |
| 全部 RX | x | 10 |
| 第 3 行改为 [RB](embedded-debugging-en/samples/plot-legend/middle-rb.log) | x | 10 |
| 第 3 行改为 [TX](https://qccom-lab.violetgoldfinch1.chatgpt.site/legend#tx-5-5-auto) 或 [##](embedded-debugging-en/samples/plot-legend/middle-system.log) | 无 | 8 |

[回放](https://github.com/zenghi/Qccom/blob/02e87067975140f20ba6ebea4402a400ff90b004/src/app/logx.rs#L808-L823)只把 RX 和 RB 交给波形提取器。跳过第 3 行，两路就都恒为 61。换个实验，先回放[官网示例](https://www.zenghi.com/qccom-guides/lab/serial-plot/#example)的四组读数，再接上这五行。[只看最后五组](https://qccom-lab.violetgoldfinch1.chatgpt.site/legend#prior-9-4-auto)时，CSV 和全 RX 样本逐字节相同，但 y 早先变过，仍会自动显示。这里特意让两种练习复用通道名。

## 用固定会话排除操作时差

在「采集分析 → 文件」取消「按时间段载入」，用「打开采集」分别载入 [RX 会话](embedded-debugging-en/samples/plot-legend/rx-5s.qcap)和 [TX 会话](embedded-debugging-en/samples/plot-legend/tx-5s.qcap)，各自导出 CSV。先核对 10 行和 8 行。再选 3 至 4 秒并重新打开两份文件，此时都只剩[四行](embedded-debugging-en/samples/plot-legend/rx-1s.csv)。唯一的差异在第 2 秒，已经移出窗口。这里比较点值，采集分析面板有独立的显示设置。

[快照](https://github.com/zenghi/Qccom/blob/02e87067975140f20ba6ebea4402a400ff90b004/src/app/plot.rs#L83-L100)以窗口左端为时间零点。[晚冻结 125 毫秒](https://qccom-lab.violetgoldfinch1.chatgpt.site/legend#rx-5-1-auto-125)，一秒窗口就只含第 4 秒的两个点，时间列均为 0.875。桌面回放按实际处理时刻采样，临界点可能不同。

核对了默认分支 `02e8706` 与 v3.6.0 预发布版的源码。v1.9.7 可练习回放和图例，导出请用网页。解压后可用 Python 3.8+ 运行 `python3 check.py --check`。已独立编译并验证相关 Rust 函数，未运行 Windows 或 Linux 完整客户端。
