# 同样的四个字节，为什么 Intel HEX 比较有八处差异？

简体中文 · [English](embedded-debugging-en/10-intel-hex.md) · [打开地址对照实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex#AD) · [下载四份样本](https://qccom-lab.violetgoldfinch1.chatgpt.site/intel-hex-samples.zip)

两次构建导出的 BIN 逐字节相同，能说明写入位置也相同吗？打开 [A.hex](embedded-debugging-en/samples/ihex/A.hex) 和 [D.hex](embedded-debugging-en/samples/ihex/D.hex)。两份文件都存放 `DE AD BE EF`，但 D 把这四个字节放到了高出 64 KiB 的地址。**原位置有 4 个字节只在 A 出现，新位置又有 4 个字节只在 D 出现。**

![A 在 0x08000010 开始，D 在 0x08010010 开始。按地址有八处差异，各自导出 BIN 后按偏移比较为零。](embedded-debugging-en/samples/ihex/address-map.svg)

## 在 QCCOM 里复现

四份文件都是合成练习数据，仅供离线比较，请勿烧录。也可以直接点表中的组合，在浏览器里切换样本。

1. 解压样本，保留 `.hex` 扩展名。按默认快捷键 `Ctrl+Shift+M` 打开「比较」。在左、右两侧分别点「选择文件」，选 A 和 D。直接拖入两个文件可能自动开始比较。
2. 在「指定方式」下点「文本」。标签标记为 `T`，只有第一行不同。**先关闭这个比较标签**，再选同一对文件，点「十六进制」，确认标签标记为 `0x`。两条路径都相同时，原标签可能被复用。
3. 点「复制差异列表」。应看到两段，分别从 `0x08000010` 和 `0x08010010` 开始，每段长 4 字节。`--` 表示这一侧没有提供字节，和明确写入的 `FF` 有区别。两侧都没有数据的地址不计数。
4. 在代码页分别打开 A 和 D，点「导出为 BIN…」，另存为 `A.bin` 和 `D.bin`。比较这两个新文件，差异为 0。也可以[直接看 BIN 偏移](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex#AD-bin)。

## 再改一个条件

| 样本 | 变化 | HEX 不同地址数 | BIN 不同偏移数 |
| --- | --- | ---: | ---: |
| [A / B](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex#AB) | [B.hex](embedded-debugging-en/samples/ihex/B.hex) 将数据拆为两条记录，先写高偏移 | 0 | 0 |
| [A / C](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex#AC) | [C.hex](embedded-debugging-en/samples/ihex/C.hex) 在 `0x08000012` 把 `BE` 改为 `BF` | 1 | 1 |
| [A / D](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex#AD) | 数据整体上移 64 KiB | 8 | 0 |

读 A 的前两行就能算出地址。

```text
:020000040800F2
:04001000DEADBEEFB4
```

第一行的类型 `04` 将高 16 位设为 `0800`。第二行的类型 `00` 给出偏移 `0010`，因此首字节在 `0x08000000 + 0x0010 = 0x08000010`。D 把高 16 位改成 `0801`。B 的两条数据记录沿用同一个高地址，范围也没有重叠，所以交换顺序后每个地址上的值仍相同。C 的行尾校验和从 `B4` 变成 `B3`，它不占数据地址。

## 用在哪一步

核对链接地址时保留原始 HEX。QCCOM 导出 BIN 时从各自最低数据地址开始，内部空洞用 `FF` 填充。本例每份文件都只有一段连续数据。若只交付 BIN，另行记录加载基址。若 HEX 比较显示相同，仍要检查解析错误、记录校验和及执行入口。它们可以在数据映像不变时发生变化。

用 QCCOM [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) 和 [811a4b2](https://github.com/zenghi/Qccom/blob/811a4b23d660343d7e3127813516943a97c375de/src/compare/hexcmp.rs#L41-L88) 的解析、比较与导出逻辑核对了结果。操作路径按手册和源码核对，未做桌面界面或硬件测试。

[记录格式](https://manpages.debian.org/bookworm/srecord/srec_intel.5.en.html#Extended_Linear_Address_Record) · [比较手册](https://github.com/zenghi/Qccom/blob/v1.9.7/docs/USER_GUIDE.zh-CN.md?plain=1#L590) · [标签复用条件](https://github.com/zenghi/Qccom/blob/811a4b23d660343d7e3127813516943a97c375de/src/compareview.rs#L219-L239) · [官网案例：BIN 中间插入一个字节](https://www.zenghi.com/qccom-guides/engineering/hex-compare/)
