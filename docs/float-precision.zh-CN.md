# 两次 float 都显示 1，设备回传的四个字节一样吗？

简体中文 · [English](embedded-debugging-en/56-float-precision.md)

不一定。大端数据 `3F 80 00 00` 和 `3F 80 00 01` 只差一位，在 QCCOM 的 `float` 行都显示 `1`。点击数值复制，两次得到的文本也都是 `1`。**要核对设备是否逐字节回显，保存顶部 HEX 行。要快速找出这一个位的变化，看同一列的 `u32`。**

[翻转最低位](https://qccom-lab.violetgoldfinch1.chatgpt.site/precision#be-3f800001) · [看显示值何时变化](https://qccom-lab.violetgoldfinch1.chatgpt.site/precision#be-3f800005) · [小端对照](https://qccom-lab.violetgoldfinch1.chatgpt.site/precision#le-3f800001) · [离线包](https://qccom-lab.violetgoldfinch1.chatgpt.site/precision.zip)

## 用两条记录复现

1. 打开「工具箱 → 计算 → 数据转换」。在「输入」选 **HEX**，全选替换成 `3F 80 00 00`。确认上方显示 **4 字节**。
2. 在「按数值解释（从第一个字节开始）」读右侧「大端」列。依次点击 `float` 和 `u32`，分别记下复制结果。
3. 全选替换为 `3F 80 00 01`，重复上一步。一次只放入一组。把两组拼成八字节时，`float` 和 `u32` 仍然只读开头四字节。
4. 如果设备使用小端，把第二组改成 `01 00 80 3F`，改看中间的「小端」列。两列同时显示。`u32` 直接把这四个字节解释为无符号整数，便于比较位模式。

| 输入 HEX（大端） | u32 | float 显示与复制 | 将显示文本按单精度重新编码（大端） |
| --- | ---: | ---: | --- |
| `3F 7F FF FF` | 1065353215 | 1 | `3F 80 00 00` |
| `3F 80 00 00` | 1065353216 | 1 | `3F 80 00 00` |
| `3F 80 00 01` | 1065353217 | 1 | `3F 80 00 00` |
| `3F 80 00 04` | 1065353220 | 1 | `3F 80 00 00` |
| `3F 80 00 05` | 1065353221 | 1.000001 | `3F 80 00 08` |

最后一行尤其容易漏掉。即使复制出来的数值已经有小数点，重新编码也可能改变字节。最后一列用单精度解析显示文本。在 QCCOM「数字」模式下，要用 `1.0` 才能看到 `1` 对应的单精度辅助行。

## 为什么恰好有 13 个？

`3F 80 00 01` 的精确值是 `1.00000011920928955078125`。在 1 附近，[显示函数](../src/toolbox/conv.rs#L224-L249)保留小数点后六位，再去掉末尾的零和小数点。比 1 小的相邻单精度数间隔是 2⁻²⁴，比 1 大的间隔是 2⁻²³。往下八个、往上四个，加上 1 本身，从 `3F 7F FF F8` 到 `3F 80 00 04` 共 13 种位模式显示为 `1`。其他区间的间隔会变化。

## 为什么输入 1.0，发送栏却是八字节？

切换到「数字」，每次全选再输入。观察[顶部 HEX、辅助行和下方数值表](../src/app/toolbox.rs#L827-L893)。

| 输入 | 顶部主 HEX 行，也是放入发送栏的内容 | 辅助行 float BE |
| --- | --- | --- |
| `1` | `01` | 无 |
| `1.0` | `00 00 00 00 00 00 F0 3F` | `3F 80 00 00` |
| `1e0` | `00 00 00 00 00 00 F0 3F` | 无 |
| `1.0000001` | `9B F2 D7 1A 00 00 F0 3F` | `3F 80 00 01` |

- `1` 走整数路径。`1.0` 和 `1e0` 的主数据是小端双精度。单精度辅助行还要求原文本有小数点且能直接解析为单精度数。
- 对 `1.0`，下方 `float` 行取主数据的前四个零字节，显示 `0`。`double` 行取全部八字节，小端列显示 `1`。
- 协议要求四字节时，复制对应的 `float BE` 或 `float LE`，切回 HEX，**全选替换并检查 4 字节**。仅切换模式会保留原来的八字节。点击「放到发送栏（HEX）」后先核对目标会话、HEX 模式和字节顺序。本实验无需实际发送。

## 离线复核

将 [check_float.py](embedded-debugging-en/samples/precision/check_float.py) 与 [rows.tsv](embedded-debugging-en/samples/precision/rows.tsv) 放在同一目录，用 Python 3.9 或更新版本运行。Windows 可将 `python3` 换成 `py -3`。

```sh
python3 check_float.py --check
python3 check_float.py --hex "3F 80 00 01"
python3 check_float.py --order LE --hex "01 00 80 3F"
```

`--check` 复核 34 种位模式的两种字节序，共 68 行。后两条命令均输出 `u32=1065353217 float=1` 和 `identical=false`。另有 [36 组输入模式记录](embedded-debugging-en/samples/precision/numbers.tsv)，`-` 表示未显示或不适用。建议用文本编辑器查看，避免丢失前导零。

按 `9f9d31b` 源码复测，使用原版转换函数与精简外壳中的中英文 egui 面板，检查复制指令、重新粘贴和发送栏文本。未运行发行安装包、系统剪贴板或物理串口。

[官网串口波形示例](https://www.zenghi.com/qccom-guides/lab/serial-plot/#example) · [从日志取回原始 HEX](converter-input.zh-CN.md) · [Modbus 寄存器字序](modbus-float.zh-CN.md)
