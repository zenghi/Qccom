# HEX 里看到 4F 4B，为什么搜索跳到了另一行？

[English](embedded-debugging-en/35-log-views.md) · [切换视图试一试](https://qccom-lab.violetgoldfinch1.chatgpt.site/log-views#ok-hex-digits-digits) · [下载两份原件、四份副本和检查脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/log-views.zip)

想找设备返回的 `OK`，在 HEX 视图也可以直接搜 `OK`。QCCOM 在解码后的正文里查找。`4F 4B` 可能是两个字节的显示结果，也可能是设备发来的五个字符。拿这份 [trio.log](embedded-debugging-en/samples/log-views/trio.log) 比较一下。

| 时间末尾 | 原始 RX 正文 | HEX 视图显示 | 搜 `ok` | 搜 `4F 4B` |
| --- | --- | --- | --- | --- |
| .000 | `OK` | `4F 4B` | 命中 | — |
| .100 | `4F 4B` | `34 46 20 34 42` | — | 命中 |
| .200 | `OK!` | `4F 4B 21` | 命中 | — |

## 先搜原件，再打开副本

1. 在空白离线调试页关闭脚本、录制和自动应答。先选 UTF-8，开启行号，清除其他筛选。按 Ctrl+O「打开日志文件」读入 `trio.log` 一次。以下只看 RX，跳过 `##` 打开提示。
2. Ctrl+F 搜 `4f 4b`，打开「只看匹配」。在完整工作台的「更多 → 显示」依次选文本、HEX、混合。每次都只留下 .100。搜索忽略 ASCII 大小写，保留空格。搜 `4F4B` 没有命中。纯 HEX 里看不到文字高亮时，用时间戳确认所在行。
3. 改搜 `OK`，保留 .000 和 .200。选 HEX，点 .000 的行号，按住 Shift 点 .200 的行号。右键「复制（含时间戳）」，粘贴到新文件，另存为 UTF-8 无 BOM。回到原件，切到混合视图再做一次。保留原件。
4. 分别在空白页重读这两份副本并切到文本。重做下面两个搜索。每次先清空旧搜索。

| 两条 RX 的副本 | 第一条正文 | 搜 `OK` | 搜 `4F 4B` |
| --- | --- | ---: | ---: |
| [HEX](embedded-debugging-en/samples/log-views/trio-hex.log) | `4F 4B` | 0 | 2 |
| [混合](embedded-debugging-en/samples/log-views/trio-mixed.log) | `OK \| 4F 4B` | 2 | 2 |

[重读 HEX 副本](https://qccom-lab.violetgoldfinch1.chatgpt.site/log-views#ok-hex-word-word)时，五个字符就是正文。再切 HEX，首行显示 `34 46 20 34 42`，`20` 对应空格。原来的串口字节没有改变，打开的是另一份文件。

**为什么还搜到一行 OK？** 把同一份 HEX 副本命名为 `ok-hex.log` 再打开。文件名会出现在 `##` 提示里，也会被搜到。`trio-hex.log` 避开了这个干扰。要保留选中的 RX，用行号和「复制（含时间戳）」。混合视图的普通整行复制用空格分开两部分，[带时间戳的副本](https://qccom-lab.violetgoldfinch1.chatgpt.site/log-views#ok-mixed-word-pipe)会写入竖线。[保存日志](filtered-copy.zh-CN.md)会写出所有可见行，可能包含提示。

## 同一个词在中文样本中会命中哪行？

[官网示例](https://www.zenghi.com/qccom-guides/serial/sscom/#example)里的 `中文` 占 6 个 UTF-8 字节。第二条模拟 RX 直接写了 `E4 B8 AD E6 96 87`，连同五个空格共 17 个字节。打开[原件](embedded-debugging-en/samples/log-views/pair-zh.log)，**清空筛选再选两条 RX**，按上面的方法制作副本。搜 `E4 B8 AD` 时，原件命中第 2 条，[HEX 副本](embedded-debugging-en/samples/log-views/pair-zh-hex.log)命中第 1 条，[混合副本](embedded-debugging-en/samples/log-views/pair-zh-mixed.log)两条都命中。

[在网页上切换](https://qccom-lab.violetgoldfinch1.chatgpt.site/log-views#zh-hex-all-digits)，或把 HEX 副本每条记录的**正文**单独粘到[字节解码区](https://qccom-lab.violetgoldfinch1.chatgpt.site/#decode)。去掉日期、时间和 RX。看 UTF-8 一栏，两次应分别得到 `中文` 和字面文本 `E4 B8 AD E6 96 87`。

## 在本地检查

解压样本包，在目录内使用 Python 3.8 或更高版本运行 [views.py](embedded-debugging-en/samples/log-views/views.py)。第二条命令按给定视图核对原件和副本的时间戳、顺序、正文，再报告副本中的行号 `[1, 2]`。

~~~sh
python3 views.py --check
python3 views.py --view hex --filter ok --find "4F 4B" trio.log trio-hex.log
~~~

工具只读本地文件。限定与样本同格式的 UTF-8 可打印纯 RX 文本，每文件最多 4 MiB，每行最多 8192 个字符。不处理 ANSI 控制符、原始二进制抓包和系统行。验证范围为 Linux 上隔离运行的日志处理函数，覆盖 v1.9.7、v3.6.0 和下列提交。未运行完整客户端或连接设备。

[筛选](https://github.com/zenghi/Qccom/blob/c66cffa876672e740ef96575ab86236afb360cd7/src/app.rs#L1743-L1759) · [屏幕显示](https://github.com/zenghi/Qccom/blob/c66cffa876672e740ef96575ab86236afb360cd7/src/app.rs#L2023-L2033) · [写入格式](https://github.com/zenghi/Qccom/blob/c66cffa876672e740ef96575ab86236afb360cd7/src/logbuf.rs#L144-L168) · [重新读取](https://github.com/zenghi/Qccom/blob/c66cffa876672e740ef96575ab86236afb360cd7/src/app/logx.rs#L385-L408)
