# 合并两个 BIN 时，为什么提示重叠 2 字节，换序却只变了 1 字节？

[English](embedded-debugging-en/46-firmware-overlay.md) · [逐地址实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay#one) · [四个练习文件与核对脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay.zip)

**重叠提示统计两个输入共同占用的地址。** 同一个地址取列表里靠后的值。只有两份输入在该地址写入不同的值，交换顺序才会改变结果。

| 地址 | 0x1000 | 0x1001 | 0x1002 | 0x1003 | 0x1004 | 0x1005 |
| --- | --- | --- | --- | --- | --- | --- |
| A.bin | 10 | 20 | 30 | **40** | — | — |
| B.bin | — | — | 30 | **41** | 50 | 60 |
| 先 A 后 B | 10 | 20 | 30 | **41** | 50 | 60 |
| 先 B 后 A | 10 | 20 | 30 | **40** | 50 | 60 |

横线表示没有数据。两行都占用 `0x1002` 和 `0x1003`。前一个位置始终是 `30`，后一个位置才随顺序改变。

## 在 QCCOM 输出区复核

练习只用四字节合成文件，无需接板或保存输出，切勿烧录。也可以直接在[网页](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay#one)改动 B 的四个字节。

1. 按 `Ctrl+Shift+B`，进入「固件和芯片 → 固件转换 / 合并」。用「添加文件…」先加 A.bin，再加 B.bin，勾选两行。
2. 在「放到地址」分别输入 `0x1000` 和 `0x1002`。保留 `0x` 前缀，单写 `1000` 会按十进制读取。两格都留空则都从零开始，重叠 4 字节。
3. 在「输出」中选 BIN。「只取范围」与「按地址拆分」留空，「末尾对齐」选「不对齐」，关闭「填充空隙」。核对「地址分布」下的重叠提示和输出区的 CRC32。范围 `1000–1006` 不含右端，共 6 字节。
4. 点击第二行移除按钮左边的「和上一个交换顺序」。地址随文件一起移动。CRC32 从 `05AFAF66` 变成 `046DC551`。两次都提示重叠 2 字节。取消勾选 B 后只剩 A 的 4 字节，提示消失。

把 B 换成下表的另一份样本，每次只勾选 A 和一份 B，地址保持不变。若在外部改写了同一文件，点击「重新读取文件」。

| 第二份样本 | 内容 | 换序后改变的地址 | 先 A 后 B 的 CRC32 | 先 B 后 A 的 CRC32 |
| --- | --- | --- | --- | --- |
| [B-same.bin](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay#same) | 30 40 50 60 | 无 | 046DC551 | 046DC551 |
| [B.bin](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay#one) | 30 41 50 60 | 0x1003 | 05AFAF66 | 046DC551 |
| [B-both.bin](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay#both) | 31 41 50 60 | 0x1002、0x1003 | BD13C803 | 046DC551 |

## CRC32 相同，地址也相同吗？

换回原始 B.bin。先放到 [0x1004](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay#adjacent)，再移到 [0x1005](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay#gap)。两次都没有重叠。前者合成一段，后者在 `0x1004` 留下空隙。关闭填充时，输出区按地址顺序计算各段数据，地址本身不参与计算。两次都是 8 字节、`FCD7AB60`。

**另存为连续 BIN 时，空隙仍会补齐。** 在后一种情况下，[打开填充并设为 FF](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay#ff)，让输出区也计入这个字节。结果为 `10 20 30 40 FF 30 41 50 60`，共 9 字节，CRC32 为 `A89A7F61`。对照真实文件时，先核对段地址、填充值与长度。

## 不接设备也能复算

把 [compare_overlay.py](embedded-debugging-en/samples/firmware-overlay/compare_overlay.py) 和 [cases.tsv](embedded-debugging-en/samples/firmware-overlay/cases.tsv) 放在同一目录，在该目录用 Python 3.8 或以上版本运行。仅用标准库。Windows 可把 `python3` 换成 `py -3`。

```sh
python3 compare_overlay.py --check
python3 compare_overlay.py --b "31 40 50 60"
python3 compare_overlay.py --offset 5 --fill FF
```

第一条核对 14 条参考记录。第二条只改变 `0x1002`。第三条把 B 放到 A 起点后 5 字节。给第一条追加 `--samples fresh` 可在新目录生成 A.bin 和 B.bin，目录已存在时会停止。

验证范围包括合并与 BIN 输出函数的内存结果，以及中英文面板的无窗口测试。未运行 Windows 或 Linux 发布包，也未验证硬件。

[地址解析](../src/toolbox/fw.rs#L88-L110) · [输出与补齐](../src/toolbox/fw.rs#L245-L273) · [输入列表](../src/app/toolbox3.rs#L291-L395) · [官网的文件偏移示例](https://www.zenghi.com/qccom-guides/engineering/hex-compare/#start) · [BIN 对齐](bin-alignment.zh-CN.md)
