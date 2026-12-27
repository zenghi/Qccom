# 右击 QCCOM 日志里的 41，数据转换为什么得到 29？

[English](embedded-debugging-en/37-converter-input.md) · [换一个选区试试](https://qccom-lab.violetgoldfinch1.chatgpt.site/converter#a-hex-none) · [下载四条日志和离线校验脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/converter.zip)

字母 `A` 的原始字节是 `0x41`。在 HEX 视图中直接右击这一行，转换工具收到的是两个字符 `41`。它把这两个字符识别为十进制数 41，所以 HEX 结果为 `29`。**两边都是一个字节，只检查长度会漏掉这个差异。**

## 先取回整行原始字节

1. 在原始 RX 或 TX 行上右击，选「复制为 HEX」。这会复制该行的全部原始字节。若只要其中一段，请按字节对截取。系统行没有这一项。
2. 打开「工具箱」中的「数据转换」，先把输入类型切到 HEX，再点进输入框，按 Ctrl+A 全选并粘贴。只切换类型会保留已解析出的字节，本例仍显示 `29`。
3. 检查结果为 `41`、1 字节。若原文是字符 `4` 和 `1`，应该得到 `34 31`、2 字节。只有转换结果 `29` 时无法唯一推断原文。

## 一次只改选区

新开一个离线调试页，关闭脚本和自动应答，清除筛选，选 UTF-8。按 Ctrl+O 打开原始 [rows.log](embedded-debugging-en/samples/converter-input/rows.log)。四条 RX 是合成样本，全程无需发送。选 HEX 视图，每次先清除旧选区，按表操作后右击同一行，选「用工具打开」→「数据转换」。

下表用 `␠` 标出一个普通空格，`↵` 表示实际换行。它们只用来标明边界。

| 原文和操作 | 传给工具 | 自动类型 | 结果字节 |
| --- | --- | --- | --- |
| A，无选区或只拖两位 | `41` | 数字 | `29` |
| A，多拖末尾空格 | `41␠` | HEX | `41` |
| A，点行号 | `41␠↵` | HEX | `41` |
| Z，无选区 | `5A` | 文字 | `35 41` |
| Z，点行号 | `5A␠↵` | HEX | `5A` |
| OK，无选区 | `4F␠4B` | HEX | `4F 4B` |
| 字符 41，无选区 | `34␠31` | HEX | `34 31` |

在这些不带前缀的例子中，去掉空白后要剩下偶数个十六进制字符，同时原串中至少要有一个普通空格，才会走 HEX 分支。`OK` 的两个字节之间已经有空格。给 `5A` 只加换行会得到 `35 41 0A`。可以在[单字节实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/converter#byte-5A-lf)里切换尾缀。

**换行右击前检查选区。** 点 A 的行号，再右击 Z 打开转换，工具会优先使用选区，结果仍是 `41`。若只选了 A 末尾的空格，工具会改用右击行，得到 `35 41`。混合视图还可能把正文和右侧 HEX 一起传入。试试[选中整行字符 41](https://qccom-lab.violetgoldfinch1.chatgpt.site/converter#digits-mixed-row)，结果多出一个 `41`。

## 离线核对

把 [check.py](embedded-debugging-en/samples/converter-input/check.py)、[cases.tsv](embedded-debugging-en/samples/converter-input/cases.tsv) 和 rows.log 放在同一目录，或直接解压实验包。需要 Python 3.8 或更高版本，只用标准库。

```sh
python3 check.py --check
python3 check.py --byte 5A
```

脚本复算 48 组同一行的操作。表中 `drag` 表示仅拖正文（HEX 视图仅拖 HEX 数字），`hex-only` 表示只拖混合视图的 HEX 部分，`hex-space` 包含末尾一个空格。两列 JSON 中的 `\n` 表示换行。

直接传入 `00` 到 `FF` 的 256 种两位大写写法时，100 种按数字解析，156 种按文字解析。只有 `00` 至 `09` 碰巧与原字节相同。末尾加一个普通空格后，256 种都按 HEX 解析。这个统计只描述这些字符串。核对真实日志时请优先从原件复制。

本例在 v1.9.7、v3.6.0 和 `056a278` 的隔离 Rust 转换逻辑上复测。日志菜单和选区使用 `056a278` 的相关代码和无窗口 egui 指针事件验证。脚本只模拟上述样例。没有运行 Windows 或 Linux 完整安装包，也没有连接串口设备。

[整行复制与右键菜单](https://github.com/zenghi/Qccom/blob/056a2787c3f4f9c3085d9f1aa7eb324654afe411/src/app.rs#L4571-L4601) · [选区优先级](https://github.com/zenghi/Qccom/blob/056a2787c3f4f9c3085d9f1aa7eb324654afe411/src/app.rs#L4720-L4724) · [输入识别](https://github.com/zenghi/Qccom/blob/056a2787c3f4f9c3085d9f1aa7eb324654afe411/src/app/work.rs#L1610-L1641) · [切换类型](https://github.com/zenghi/Qccom/blob/056a2787c3f4f9c3085d9f1aa7eb324654afe411/src/app/toolbox.rs#L798-L809) · [官网发送前预览](https://www.zenghi.com/qccom-guides/serial/xcom/#labentry)
