# QCCOM 日志看起来一样，为什么一行有 18 字节，另一行只有 9 字节？

[English](embedded-debugging-en/36-ansi-tabs.md) · [切换 ANSI 颜色](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi#color-text-on-ok) · [下载四份日志与离线计数脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi.zip)

如果串口日志中的列看起来对齐，表格软件却无法按 Tab 分列，先看**原件的 HEX 视图**。在这组 UTF-8 样本中，一个 Tab 是 `09`，四个空格是 `20 20 20 20`。QCCOM 在文本视图里把两者都显示为四个空格。已经保存的文本副本无法区分它们。

打开 [source.log](embedded-debugging-en/samples/ansi-tabs/source.log) 时请使用原始文件或上面的压缩包。网页复制可能改变空白或控制字符。三条 RX 都显示为 `OK`、四个空格和 `中文`。以下长度只计算正文，不计日期、时间、方向和文件行尾。

| 时间末尾 | 原始正文构成 | 原始字节数 | 文本副本字节数 |
| --- | --- | ---: | ---: |
| .000 | 绿色指令、OK、颜色复位、Tab、中文 | 18 | 12 |
| .100 | OK、Tab、中文 | 9 | 12 |
| .200 | OK、四个空格、中文 | 12 | 12 |

## 先看颜色，再检查字节

1. 打开空白离线调试页，关闭脚本、自动应答和录制，清空查找与其他筛选。在完整工作台的「更多 → 显示」中选 UTF-8、文本，关闭「级别着色」。按 Ctrl+O「打开日志文件」读入 `source.log` 一次。只看三条 RX，跳过 `##` 打开提示。
2. 切换「ANSI 颜色」。第一行的 `OK` 可以变绿。[关闭颜色](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi#color-text-off-ok)后，颜色指令仍会被解析。若搜过 `OK`，先清空查找或改搜 `中文`，因为搜索高亮会盖住绿色。
3. 切到 HEX 看第一行。`1B 5B 33 32 6D` 指定绿色，`4F 4B` 是 OK，`1B 5B 30 6D` 复位，`09` 是 Tab。最后六个字节 `E4 B8 AD E6 96 87` 对应[官网示例里的中文](https://www.zenghi.com/qccom-guides/serial/sscom/#example)。写成文本时，去掉两段合计 9 字节的指令，Tab 从 1 字节变成 4 字节，所以 `18 − 9 + 3 = 12`。
4. 按 Ctrl+F 搜 `OK`，开启「只看匹配」，确认只剩三条 RX。分别从原件切到文本、HEX、混合视图，按 Ctrl+S **另存到不同的新文件**。切换 ANSI 开关重复，比较相同视图的文件。三组结果均不随颜色开关变化。

## 重读副本，定位那一行

在新的空白调试页打开一份副本，切回文本，分别查找下表的字符串。表中按 RX 的时间末尾标记命中行。这里搜的都是带空格的可打印字符。原件即使切到 HEX，[查找仍检查解码后的正文](log-views.zh-CN.md)。

| 搜索词 | 原件和[文本副本](embedded-debugging-en/samples/ansi-tabs/text.log) | [HEX 副本](embedded-debugging-en/samples/ansi-tabs/hex.log)和[混合副本](embedded-debugging-en/samples/ansi-tabs/mixed.log) |
| --- | --- | --- |
| [`1B 5B`](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi#color-hex-on-sgr) | 无 | .000 |
| [`09`](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi#color-hex-on-byte) | 无 | .000、.100 |
| [`4B 09`](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi#tab-hex-on-tab) | 无 | .100 |
| [`20 20 20 20`](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi#spaces-hex-on-space) | 无 | .200 |

第一行也有 Tab，为什么 `4B 09` 只找到第二行？第一行的 K 和 Tab 中间还有四字节复位指令。用 `09` 搜索其他日志时要核对上下文，正文里本来就可能含有数字 09。

## 离线计数

在解压目录用 Python 3.8 或更高版本运行[脚本](embedded-debugging-en/samples/ansi-tabs/inspect_rows.py)。第二条命令应得到 [counts.csv](embedded-debugging-en/samples/ansi-tabs/counts.csv)。第三条会得到三个 12，`esc` 和 `tab` 都是 0。

~~~sh
python3 inspect_rows.py --check
python3 inspect_rows.py --count source.log
python3 inspect_rows.py --count text.log
~~~

脚本按文件中实际存储的字节计数。HEX 副本第一行的正文长 53 字节，含 36 个数字或字母和 17 个空格。打印出来的 `1B` 占两个字符。`esc` 只数实际的 `0x1B` 字节。脚本只读本地文件，不输出消息正文。限示例格式的带完整日期、毫秒时间戳、UTF-8 无 BOM 的 RX、TX、RB 记录，跳过 `##`，每行含行尾最多 1 MiB。输入错误时丢弃部分输出。

使用合成日志，在 Linux 上隔离测试了 v1.9.7、v3.6.0 和下列提交的日志函数。未实测完整客户端、设备或原始二进制抓包。

[解析](https://github.com/zenghi/Qccom/blob/787fb9eedd4e837695667140aca9ea72ce6290a8/src/logbuf.rs#L640-L757) · [ANSI 与查找高亮](https://github.com/zenghi/Qccom/blob/787fb9eedd4e837695667140aca9ea72ce6290a8/src/app.rs#L2049-L2099) · [写入格式](https://github.com/zenghi/Qccom/blob/787fb9eedd4e837695667140aca9ea72ce6290a8/src/logbuf.rs#L131-L168)
