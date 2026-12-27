# QCCOM 两个 HEX 输入框都读出两个字节，为什么内容不同？

[English](embedded-debugging-en/38-hex-padding.md) · [试试 12 3](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding#right) · [下载 16 例和离线脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding.zip)

把 `12 3` 粘贴到「数据转换」，HEX 输出是 `01 23`。粘贴到「校验计算」，参与计算的是 `12 03`。**先根据原始日志或协议确认每个字节，再将每个字节写满两位。** 只知道长度是 2，无法判断原意。

![12 3 的两种分组。数据转换在整串开头补零，校验计算在第二组开头补零。](embedded-debugging-en/samples/hex-padding/grouping.svg)

## 在工具箱里复现

无需连接设备或发送报文。先在两个工具里分别选 HEX，再点进输入框，按 Ctrl+A 全选并粘贴。这里测试的是手动输入。[右击日志打开工具时的自动识别](converter-input.zh-CN.md)是另一条操作路径。

1. 在「数据转换」中粘贴 `12 3`。它先移除分隔符，得到 `123`。总位数是奇数，在整串开头补一个零，按两位分为 `01 23`。
2. 在「校验计算」中开启 HEX，粘贴 `12 3`。它逐组解析，单独的 `3` 占一个字节。检查字节数为 2，CRC-16/MODBUS 一行显示 `0x114D`，小端字节为 `4D 11`。
3. 在同一个校验框里依次输入 `12 03` 和 `01 23`。前者仍是 `0x114D`，后者是 `0xF941`。这两个例子的校验值能区分输入，其他数据仍须逐字节核对。

表中「校验输入」是程序实际参与运算的字节。桌面校验工具可直接核对字节数和校验值。

| 手动输入 | 数据转换 | 校验输入 | CRC-16/MODBUS |
| --- | --- | --- | --- |
| `1 2` | `12` | `01 02` | `E181` |
| `01 02` | `01 02` | `01 02` | `E181` |
| `1 23` | `01 23` | `01 23` | `F941` |
| `12 3` | `01 23` | `12 03` | `114D` |
| `1 02 3` | `10 23` | `01 02 03` | `6161` |
| `ABC` | `0A BC` | 格式错误 | — |

[试试只写一位](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding#short)。在校验计算里，超过两位的连续分组必须有偶数位。例如 `ABC` 报错。请先查原始记录，确认要表达 `0A BC` 还是 `AB 0C`。缺少分组依据时，补零位置不能靠猜。

## 校验值写成 CDC5，RTU 帧尾为什么是 C5 CD？

在[官网 CRC 试算框](https://www.zenghi.com/qccom-guides/engineering/crc/#labentry)粘贴 `01 03 00 00 00 0A`。官网要求完整字节对，请将短写改成已核实的两位写法。试算以下三种情况。

- [只算六字节](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding#request)得到 `0xCDC5`。Modbus RTU 帧尾先放低字节 `C5`，再放高字节 `CD`。
- [附加 C5 CD](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding#little) 后重算全部八字节，得到 `0x0000`。这是整帧复算结果，无需再追加两个零。
- [反序附加 CD C5](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding#big) 后重算，得到 `0x0606`。

此处只演示 Modbus RTU 的 CRC 帧尾。Modbus TCP 不附这两个字节。[浮点寄存器字序](modbus-float.zh-CN.md)涉及两个寄存器的排列，另行核对。

## 离线复算

在同一目录保存 [compare_hex.py](embedded-debugging-en/samples/hex-padding/compare_hex.py) 与 [cases.tsv](embedded-debugging-en/samples/hex-padding/cases.tsv)，或直接解压实验包。使用 Python 3.8 或更高版本的标准库。

```sh
python3 compare_hex.py --hex "12 3"
python3 compare_hex.py --check
```

把每个字节写成最短的大写十六进制形式，用一个普通空格分隔两个字节。穷举 65,536 种有序组合，256 种长度不同，3,840 种长度相同但内容不同。每个字节都写成两位后，全部一致。这个统计只覆盖上述写法。

脚本仅模拟常用 ASCII 写法，最多 64 个十六进制数字、32 组、255 个字符。测试使用 v1.9.7、v3.6.0 和 `6a172e3` 的隔离 Rust 代码。另用 `6a172e3` 的两处编辑框和无窗口 egui 粘贴事件复测。未运行完整桌面程序或连接设备。

[数据转换解析](https://github.com/zenghi/Qccom/blob/6a172e3e46d4ed1df0f901d19d0fcd74dba0ed0b/src/toolbox/conv.rs#L85-L100) · [校验输入解析](https://github.com/zenghi/Qccom/blob/6a172e3e46d4ed1df0f901d19d0fcd74dba0ed0b/src/app.rs#L7931-L7952) · [校验工具界面](https://github.com/zenghi/Qccom/blob/6a172e3e46d4ed1df0f901d19d0fcd74dba0ed0b/src/app/toolbox2.rs#L967-L1020)
