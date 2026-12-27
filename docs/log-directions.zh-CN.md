# 复制四行串口日志再打开，为什么 ADDR= 标签从 1 变成了 4？

[English](embedded-debugging-en/52-log-directions.md) · [逐行查看识别结果](https://qccom-lab.violetgoldfinch1.chatgpt.site/directions#dated-hit-show) · [六份样本与校验脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/directions.zip)

**想保留方向，请在行号区选择整行，右键选「复制（含时间戳）」。** 先确认需要的行都可见。整行普通复制只留下正文。重新打开时，没有方向标记的这四行都会被当成主口接收。

## 用两个小文件复现

1. 在空缓冲区用「打开日志文件」读取 [dated.log](embedded-debugging-en/samples/directions/dated.log)。使用 UTF-8 文本模式，开启发送回显，不启用定时回放。先关闭全部筛选。
2. 在行号区点第一条文件记录，按住 Shift 点第四条。跳过自动添加的打开提示。右键分别试「复制」和「复制（含时间戳）」。粘贴到两个新的 UTF-8 文件，保留空格，不加 BOM。Ctrl+C 受「复制时带时间戳」设置影响。
3. 分别从空缓冲区打开这两个文件，只选普通关键字标签 `ADDR=`。也可直接比较 [plain.log](embedded-debugging-en/samples/directions/plain.log) 与上面的原文件。打开后再切换发送回显，观察第三行。

以下四条合成记录正文相同。`RX` 为主口接收，`RB` 为副口接收，`TX` 为发送，`##` 为系统消息。

```text
2026-12-27 08:01:02.003 RX ADDR=abc
2026-12-27 08:01:02.003 RB ADDR=abc
2026-12-27 08:01:02.003 TX ADDR=abc
2026-12-27 08:01:02.003 ## ADDR=abc
```

| 打开前的文件来源 | 识别方向 | 标签值 | 显示 TX 时可见 | 隐藏 TX 时可见 |
| --- | --- | ---: | ---: | ---: |
| 保存这四行或整行含时间戳复制 | RX、RB、TX、## | 1 | 5 | 4 |
| [整行普通复制](https://qccom-lab.violetgoldfinch1.chatgpt.site/directions#plain-hit-hide) | 四行均为 RX | 4 | 5 | 5 |
| [按字选满，保留时间与方向](embedded-debugging-en/samples/directions/chars.log) | RX、RB、TX、## | 1 | 5 | 4 |
| [按字保留方向，关闭时间显示](embedded-debugging-en/samples/directions/marks.log) | RX、RB、TX、## | 1 | 5 | 4 |
| [手工去掉日期时间，仅留代码](embedded-debugging-en/samples/directions/codes.log) | 四行均为 RX | 4 | 5 | 5 |
| [手工把 › 换成 > 并补末尾 LF](embedded-debugging-en/samples/directions/ascii.log) | RX、RX、RX、## | 3 | 5 | 5 |

**标签只统计匹配的主口 RX。** 可见总数还含一条打开提示。试试[把四行正文都换成 idle](https://qccom-lab.violetgoldfinch1.chatgpt.site/directions#dated-idle-show)。标签为 0，屏幕上仍能看到副口、发送、原文件的系统行和打开提示。若在复制前就隐藏 TX，那一行会被跳过，之后无法从复制结果中恢复。

## 按字拖选时留意时间差

上表两种按字选区都从第一行首字符拖到最后一行末尾，右键选「复制（含时间戳）」，关闭时间差显示。函数返回的文字末尾没有 LF。用含时间的样本切换时间差显示，第三行会有下面的区别。这里四条记录同一时刻，所以差值为零。

```text
08:01:02.003  TX › ADDR=abc
08:01:02.003  +   0ms TX › ADDR=abc
```

读取器跳过时分秒毫秒和紧随的空格，再检查行首标记。第二行先遇到 `+`，后面的 `TX › ` 成为正文。这组四行的按字复制结果从 108 字节变成 140 字节，重开后标签从 1 变为 4。整行含时间戳复制仍写出 144 字节，方向保留。

## 离线核验

解压离线包后在 [check_directions.py](embedded-debugging-en/samples/directions/check_directions.py) 所在目录运行。使用 Python 3.9+ 标准库。脚本只处理这些固定格式，`--save` 拒绝覆盖已有文件。

```sh
python3 check_directions.py --check
python3 check_directions.py --mode plain --tx hide
python3 check_directions.py --mode dated --body idle --save idle.log
```

[24 个视图](embedded-debugging-en/samples/directions/results.tsv)覆盖六种格式、两种正文和发送回显开关。按顺序，A、B、T、S 对应 RX、RB、TX、##。`file_row_mask` 的四位只表示四条文件记录是否可见，1 为可见。时间差实验单独核对。

核对了 QCCOM `69647acc` 的[选区复制](../src/app.rs#L1850-L1918)、[保存格式](../src/logbuf.rs#L144-L168)、[文件解析](../src/app/logx.rs#L488-L535)、[关键字计数](../src/app/log_tags.rs#L139-L148)及[方向过滤](../src/app/log_tags.rs#L252-L263)。测试使用合成文件和源码片段，替代了界面排版，未运行完整 Windows 或 Linux 桌面程序，也未操作系统剪贴板或串口。

[官网串口日志指南](https://www.zenghi.com/qccom-guides/serial/serial-log/#start) · [配置日志标签](log-tags.zh-CN.md) · [对照实时接收和文件末行](https://qccom-lab.violetgoldfinch1.chatgpt.site/addr#lf-none)
