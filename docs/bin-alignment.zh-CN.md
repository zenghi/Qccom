# BIN 差异报告两边都写 0x16，为什么左文件找不到 55？

[English](embedded-debugging-en/41-bin-alignment.md) · [逐格查看原始下标](https://qccom-lab.violetgoldfinch1.chatgpt.site/align#16-on-ab) · [下载三份 BIN、四份差异列表和核对脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/align.zip)

**查文件下标时，先关闭「自动对齐」。** 这组样例中，左文件的 `55` 在 `0x15`，右文件的 `D5` 在 `0x16`。开启对齐后，差异列表可能把这一对都列在 `0x16`。看左侧这一行开头有没有 `--`，就能解释这一格的差别。

## 只移动插入点

三个文件都是合成的比较数据，无需烧录。A 是 [baseline.bin](embedded-debugging-en/samples/bin-alignment/baseline.bin)，内容从 `40` 连续到 `5F`，共 32 字节。先把 A 的 `55` 换成 `D5`，再在前面插入一个 `E1`，得到 B。文件名里的插入下标是十进制，从 0 起算。

1. 在 QCCOM 按默认快捷键 `Ctrl+Shift+M` 进入「比较」。如果已有比较标签，点加号打开「新的比较」。
2. 左侧选 A，右侧先选 [insert-15.bin](embedded-debugging-en/samples/bin-alignment/insert-15.bin)，点「十六进制」。分别关闭和开启「自动对齐」，记下不同字节数。开启时点「复制差异列表」。
3. 保持左侧不变，另开一组比较，右侧换成 [insert-16.bin](embedded-debugging-en/samples/bin-alignment/insert-16.bin)。对照 `55 → D5` 所在的报告行。

| 插入下标 | 关闭对齐时的不同字节数 | 开启对齐时的不同字节数 | 对齐报告左地址 → 右地址 |
| --- | ---: | ---: | --- |
| [15，第一行末尾](https://qccom-lab.violetgoldfinch1.chatgpt.site/align#15-on-ab) | 18 | 2 | `0x15 → 0x16` |
| [16，第二行开头](https://qccom-lab.violetgoldfinch1.chatgpt.site/align#16-on-ab) | 17 | 2 | `0x16 → 0x16` |

## 跟着第二行数一遍

每行 16 格。插在 16 时，第二行左侧先留一格，让右侧的 `E1` 与空位配对。`--` 不占原文件的字节。

```text
显示列     0  1  2  3  4  5  6  7
A         -- 50 51 52 53 54 55 56
B         E1 50 51 52 53 54 D5 56
```

[行基址](https://github.com/zenghi/Qccom/blob/150ae175f25f59b0e4791345c3a09da043b2d61b/src/compare/hexcmp.rs#L145-L157)取这一侧本行第一个实际字节的下标。[报告](https://github.com/zenghi/Qccom/blob/150ae175f25f59b0e4791345c3a09da043b2d61b/src/compare/hexcmp.rs#L198-L233)把显示列号加到基址上。此处左侧基址为 `0x10`，加 6 得 `0x16`。原文件中 `55` 前面只有五个本行字节，所以真实下标是 `0x10 + 5 = 0x15`。插在 15 时，空位留在上一行，第二行左侧基址为 `0x0F`，加 6 正好是 `0x15`。

[关闭对齐](https://qccom-lab.violetgoldfinch1.chatgpt.site/align#16-off-ab)，分别核对 A 的 `53 54 55 56 57` 和 B 的 `53 54 D5 56 57`。若现场数据中出现多次相同片段，就向两端延长，直至能确认对应位置。不要把所有报告地址统一减 1。这里讨论原始 BIN，Intel HEX 和 SREC 使用[按地址比较](https://github.com/zenghi/Qccom/blob/150ae175f25f59b0e4791345c3a09da043b2d61b/src/compare/hexcmp.rs#L41-L65)。

## 核对复制和导出的结果

[复制差异列表](https://github.com/zenghi/Qccom/blob/150ae175f25f59b0e4791345c3a09da043b2d61b/src/compareview/hex.rs#L76-L95)得到报告正文。用下载按钮「导出差异列表」时，文件开头还包含左右两侧的本机路径。对外分享前先检查这两行和数据内容。

在解压目录运行以下命令（Python 3.8+）。第二条可换成自己保存的 TXT。[核对脚本](embedded-debugging-en/samples/bin-alignment/check_alignment.py)只识别本实验的 20 个插入位置、两种对齐设置和两个左右方向。它在本地读取报告，跳过两行路径。

```sh
python3 check_alignment.py
python3 check_alignment.py 16-on-ab.txt
```

[官网单字节插入练习](https://www.zenghi.com/qccom-guides/engineering/hex-compare/#start)可先用来熟悉对齐。已核对 [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7)、[v3.6.0 预发布版](https://github.com/zenghi/Qccom/releases/tag/v3.6.0)和上述提交的比较逻辑。无窗口 egui 测试使用临时保存路径，未操作系统文件对话框或剪贴板。
