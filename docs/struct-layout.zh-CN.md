# C 结构体只有 7 字节的字段，为什么 sizeof 是 12？

[English](embedded-debugging-en/18-struct-layout.md) · [逐字节查看](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout#A-natural-le) · [离线练习](https://qccom-lab.violetgoldfinch1.chatgpt.site/struct-layout.zip)

设备发来的 ADC 值应该是 **1234**。同一份小端数据，QCCOM 却能读出 **13398**。先找到解析器取走的两个字节，再决定要改对齐方式还是字节序。

## 在 QCCOM 里找到 ADC

打开 **工具箱 → 数据和协议 → 结构体解析**。将「结构体定义」中的内容**全部替换**为下方代码。内置示例带有 `packed` 属性，保留它会影响结果。

```c
typedef struct {
    uint8_t tag;
    uint32_t ticks;
    uint16_t adc;
} Sample;
```

1. 选择 `Sample`、小端，关闭「全部按 packed」。在「数据（HEX）」粘贴样本 A。下文偏移都从 0 开始。

   ```text
   01 00 00 00 78 56 34 12 D2 04 00 00
   ```

2. 在 [A 的自然布局](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout#A-natural-le)中，`adc` 占偏移 8、9。输入为 `D2 04`，整数 HEX 列显示按小端解释后的 `0x04D2`，值为 1234。
3. 只打开[全部按 packed](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout#A-packed-le)。偏移变成 5、6，读到原来属于 `ticks` 的 `56 34`，得到 `0x3456`，即 13398。界面提示「数据多 5 字节」。此时换成[样本 C](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout#C-packed-le) 的 `01 78 56 34 12 D2 04`，读数回到 1234。
4. 恢复 A、关闭「全部按 packed」，只切换为[大端](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout#A-natural-be)。位置仍是 8、9，数值变为 `0xD204`，即 53764。

## 五个填充字节在哪？

| 本例布局 | tag / ticks / adc 偏移 | sizeof | 小端下读出 1、305419896、1234 的完整样本 |
| --- | --- | ---: | --- |
| 自然对齐 | 0 / 4 / 8 | 12 | A、B |
| 最大对齐 2 | 0 / 2 / 6 | 8 | [D](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout#D-pack2-le) |
| 全部按 packed | 0 / 1 / 5 | 7 | C |

本例自然对齐时，`tag` 后留出偏移 1–3，令 `ticks` 从 4 开始。最后一个字段在偏移 9 结束，末尾再留出 10、11，使数组下一项也从 4 的倍数开始。[样本 B](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout#B-natural-le)只改了这五个字节，三个字段仍相同。要复现 D，关闭「全部按 packed」，在定义前、后各加一行 `#pragma pack(push, 2)` 和 `#pragma pack(pop)`。

## 同样少了两个字节，哪条记录读错了？

保留原始 `Sample` 定义，去掉对齐指令，关闭「全部按 packed」，设为小端。在定义末尾加上下一行，选择 `Pair`，在 `items` 下找到第二项 `[1]`，若已折叠则展开。

```c
typedef struct { Sample items[2]; } Pair;
```

将下面两行作为一段连续数据粘贴。第二项的 `tag`、`ticks`、`adc` 分别从偏移 12、16、20 读取。每次从完整样本重新开始。

```text
01 00 00 00 78 56 34 12 D2 04 00 00
02 00 00 00 DD CC BB AA BC 0A 00 00
```

| 改动 | 字节数 | 第二项 tag | 第二项 ticks | 第二项 adc |
| --- | ---: | ---: | --- | ---: |
| 保留全部 | 24 | 2 | `0xAABBCCDD` | 2748 |
| 删除第二行末尾的两个 00 | 22 | 2 | `0xAABBCCDD` | 2748 |
| 删除第一行末尾的两个 00 | 22 | 0 | `0x0ABCAABB` | 0 |
| 删除第一行末尾的两个 00，补到第二行末尾 | 24 | 0 | `0x0ABCAABB` | 0 |

四次第一项的 ADC 都是 1234。去掉第一项尾部填充后，第二项的 `tag` 字节 `02` 提前到了偏移 10，解析器仍从 12 开始读。只在整段末尾补零无法修复中间的错位。[对照第二项](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout#pair)

实际布局取决于目标 ABI、编译器和[对齐设置](https://gcc.gnu.org/onlinedocs/gcc/Structure-Layout-Pragmas.html)。用目标工具链核对 `sizeof` 和 `offsetof`。示例刻意指定填充值，真实内存中的填充可能不确定。协议若规定七字节，发送端应按规定宽度和字节序逐字段编码。

## 离线复测

在[样本目录](embedded-debugging-en/samples/layout/)运行以下命令。Python 3.9 或更高版本只用标准库。C 探针只显示当前编译环境的布局。

```sh
python3 layout.py > single.csv
python3 pair.py --inputs > pair-inputs.csv
python3 pair.py > pair-values.csv
gcc -std=c11 -Wall -Wextra layout_probe.c -o layout_probe
./layout_probe
```

将第一份输出与 [36 行参考表](embedded-debugging-en/samples/layout/expected.csv)对照，字段值空白表示字节不足。两份数组表按行对应，各含 116 个样本，本文的四行是自然对齐、小端下的 `prefix-24`、`prefix-22`、`omit-first-tail` 和 `zeros-at-end`。

已在 Linux x86-64 上用 GCC 验证三种布局，并分别编译 [v1.9.7 解析模块](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/structp.rs)和 [master 源码快照](https://github.com/zenghi/Qccom/blob/b32970c0b2619ab3a37e61b3333ac23203ddd45c/src/toolbox/structp.rs#L843-L918)核对合成数据。未连接设备或启动完整客户端。

[官网教程 · 插入字节后核对原始偏移](https://www.zenghi.com/qccom-guides/engineering/hex-compare/) · [Modbus 寄存器字序](modbus-float.zh-CN.md)
