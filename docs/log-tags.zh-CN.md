# QCCOM 的 timeout 标签显示 2，为什么日志里有 3 行？

[English](embedded-debugging-en/51-log-tags.md) · [从第 3 步开始回放](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags#3-timeout-show) · [下载样例和校验脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags.zip)

打开[第 4 步](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags#4-timeout-show)，取消「显示 TX」。画面从三行变成两行，`timeout` 标签仍为 2。标签只统计缓冲区内已完成且匹配的接收行。画面还可以显示未收完的匹配行和发送记录。

## 发送时为什么会加 1？

这里使用普通文本模式，无帧间隔分行、协议分帧、其他过滤或旧行淘汰。`\r` 是回车，`\n` 是换行。下表始终选中 `timeout`，显示 TX。

| 步骤 | 本次送入日志的片段 | 标签计数 | 可见行数 | 发生了什么 |
| --- | --- | ---: | ---: | --- |
| 1 | RX `TIMEOUT timeout port=2\n` | 1 | 1 | 同一行命中两次，只计一行 |
| 2 | RX `time` | 1 | 1 | 还没有完整的关键字 |
| 3 | RX `out port=1\r` | 1 | 2 | 与上一步拼成 `timeout`，单独的 CR 没结束这行 |
| 4 | TX `timeout port=2` | 2 | 3 | 加入 TX 记录前，上一条 RX 先完成 |

把第 4 步的 TX 文字换成 `ping`，标签仍然从 1 变到 2。原因在[记录发送](../src/app.rs#L1227-L1230)和[追加日志行](../src/logbuf.rs#L433-L442)的调用顺序。写入 TX 时先执行 `close_open()`。如果第 3 步末尾用 `\r\n`，第二条 RX 会提早在第 3 步计入。

再看[第 6 步](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags#6-timeout-show)。三条已完成的匹配 RX、一条未完成的匹配 RX 和一条 TX 合计五行。第 7 步只收到一个 LF，标签从 3 变成 4，可见行数仍为 5。第 8 步又出现一条 TX，这次没有待结束的 RX，标签保持 4。

## 只找端口 2，为什么出现了端口 20？

1. 在调试页右键已有日志标签，或用「更多 → 按级别筛选 → 自定义日志标签」打开编辑器。
2. 点「添加」，在「匹配」里选「关键字」，在匹配内容中输入 `timeout`。再为 `port=2` 建一个独立标签。勾选「显示」和「显示计数」，点「应用」。名称仅用作标签文字。
3. 切到[第 9 步的 port=2 视图](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags#9-port-hide)。`port=20 ready` 也含 `port=2`。本例字段用普通空格分隔，可再建一个「正则表达式」标签，输入 `(?i)(^| )port=2( |$)`。这样从 5 行缩小到 4 行。逗号或制表符分隔的日志需要改写边界。

[第 10 步](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags#10-all-hide)有七条已完成的 RX。两个普通关键字分别命中 4 行和 5 行，其中 3 行重叠，去重后是 `4 + 5 − 3 = 6` 行。`no timeout` 也会命中。要统计真实故障，还要判断每条消息的含义。

## 离线复算

解压后，在 [check_tags.py](embedded-debugging-en/samples/log-tags/check_tags.py) 所在目录运行。使用 Python 3.9+ 标准库，Windows 可用 `py -3` 替换 `python3`。

```sh
python3 check_tags.py --check
python3 check_tags.py --step 3
python3 check_tags.py --step 4
python3 check_tags.py --step 4 --hide-tx
python3 check_tags.py --step 9 --tag port --hide-tx
```

[十次输入](embedded-debugging-en/samples/log-tags/events.tsv)对应[60 个视图](embedded-debugging-en/samples/log-tags/views.tsv)。`visible_ids` 按未筛选日志从 1 编号，输入片段和日志行不是一一对应的。脚本只模拟本例短 ASCII 文本，无须连接设备。两份 TSV 用于离线对照，不能直接当作软件日志导入。

核验使用 `master` 提交 `ca1d0c0` 的[分行](../src/logbuf.rs#L368-L407)、[标签计数](../src/app/log_tags.rs#L119-L156)和[可见行](../src/app.rs#L1743-L1801)源码片段。[v3.6.0 预发布版](https://github.com/zenghi/Qccom/releases/tag/v3.6.0)含此自定义标签模块，[v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7)没有。未运行两平台桌面程序或实机串口。延伸阅读见[官网串口日志指南](https://www.zenghi.com/qccom-guides/serial/serial-log/#start)。
