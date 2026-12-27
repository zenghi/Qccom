# 新增 1 KiB 数组，为什么 QCCOM 导出的 CSV 写着 2048？

[English](embedded-debugging-en/24-firmware-size.md) · [五份 GNU ld 映射文件](embedded-debugging-en/samples/size) · [官网固件分析教程](https://www.zenghi.com/qccom-guides/engineering/firmware/)

给固件加一块 1024 字节的可写缓冲区，初值只有第一个字节为 1。QCCOM 的「体积对比」里，`buffer` 行的「新」是 1024，复制到 CSV 后，最后一列却是 2048。**判断 Flash 还够不够，看 ROM Δ。判断静态 RAM 增加了多少，看 RAM Δ。** CSV 的 `delta` 把这两个变化加在一起。

## 用两份文件复现

1. 分别打开 [base.map](embedded-debugging-en/samples/size/base.map) 和 [seed.map](embedded-debugging-en/samples/size/seed.map)，用 GitHub 的 **Download raw file** 保存原文件。直接用这两份文本即可，无须安装编译器或连接开发板。
2. 打开 **工具箱 → 固件和芯片 → 体积对比**。「旧版本」选 `base.map`，「新版本」选 `seed.map`。两张卡片的增量均为 **+1024 B**。如果重新编译后沿用原路径，点「重新读取文件」。
3. 在「符号」页找到 `buffer`，点「复制为 CSV」。在「文件」页可以查看 `sample.o` 的汇总。注意，复制会导出当前页的全部变化行，即使名字筛选框隐藏了部分行。

```csv
name,file,kind,old_rom,old_ram,new_rom,new_ram,delta
buffer,sample.o,V,0,0,1024,1024,2048
```

`seed.map` 里，`.data` 在 RAM 的起点是 `0x20000000`，在 Flash 的加载地址是 `0x08000010`。前 16 字节是 `config`。各加 `0x10` 后，就能找到 `buffer` 的运行地址和初值存放地址。

![同一个 buffer，Flash 初值从 0x08000020 开始，RAM 空间从 0x20000010 开始，各占 1024 字节。](embedded-debugging-en/samples/size/seed.svg)

本例的链接布局把整个数组的初值放在 Flash，另在 RAM 预留可写空间。典型的启动代码会把这段初值复制到 RAM。[表格的旧值和新值](https://github.com/zenghi/Qccom/blob/630cc3ca1da3a6bc9c5e2ff448cedfa9e29ff081/src/app/toolbox3.rs#L861-L865)分别取该行当时 ROM、RAM 用量的较大值。[CSV 的变化量](https://github.com/zenghi/Qccom/blob/630cc3ca1da3a6bc9c5e2ff448cedfa9e29ff081/src/toolbox/sizediff.rs#L215-L225)则是两项增量之和。

## 保持数组大小不变，换一下存放位置

固定旧版本为 `base.map`。基线的 ROM、RAM 各占 32 字节。下表的 ROM Δ、RAM Δ 取自总量卡片的增量，最后一列取自 `buffer` 符号行。单位均为字节。

| 新版本 | 数组在本例中的位置 | ROM Δ | RAM Δ | CSV delta |
| --- | --- | ---: | ---: | ---: |
| [zero.map](embedded-debugging-en/samples/size/zero.map) | 全零可写数组，`.bss` | 0 | +1024 | 1024 |
| [seed.map](embedded-debugging-en/samples/size/seed.map) | 首字节为 1，可写，`.data` | +1024 | +1024 | 2048 |
| [table.map](embedded-debugging-en/samples/size/table.map) | 同样初值，只读，`.rodata` | +1024 | 0 | 1024 |
| [pad.map](embedded-debugging-en/samples/size/pad.map) | 可写，`.data`，按 32 字节对齐 | +1040 | +1040 | 2048 |

**把旧版本换成 `zero.map`，新版本选 `table.map`。** ROM 增加 1024，RAM 减少 1024，CSV 的 `delta` 恰好为 0。QCCOM 仍会列出这一行，因为两项用量都变了。只有程序确实不再修改数组时，才适合改成只读。

**再比较 `seed.map` 和 `pad.map`。** 两张卡片各增加 16 B，符号表却没有变化行。查看 `pad.map` 中紧挨着 `.data.buffer` 的内容。

```text
 *fill*         0x20000010       0x10
 .data.buffer   0x20000020      0x400 sample.o
```

数组从 `0x20000010` 移到了下一个 32 字节边界。中间填了 16 字节，数组本身仍是 `0x400` 字节。QCCOM 用[输出段计算总量，用输入段归属符号和文件](https://github.com/zenghi/Qccom/blob/630cc3ca1da3a6bc9c5e2ff448cedfa9e29ff081/src/toolbox/sizediff.rs#L28-L53)。这段填充计入总量，没有归到 `buffer` 名下。两项总量都从 1056 B 变成 1072 B，[格式化后](https://github.com/zenghi/Qccom/blob/630cc3ca1da3a6bc9c5e2ff448cedfa9e29ff081/src/app.rs#L7884-L7890)都显示为 `1.0 KB`，可直接看旁边的字节增量。

## 只改编译选项会怎样？

把 [sample.c](embedded-debugging-en/samples/size/sample.c)、[layout.ld](embedded-debugging-en/samples/size/layout.ld) 和 [rebuild.sh](embedded-debugging-en/samples/size/rebuild.sh) 放在同一目录。在支持 `-m32` 和 `elf_i386` 的 Linux x86-64 环境中运行 `sh rebuild.sh`。脚本在新目录中生成映射文件、ELF 和原始字节文件。这些是纯数据样本，没有启动代码，请勿烧录或执行。

- 同一份全零数组，加上 GCC 的 `-fno-zero-initialized-in-bss` 后得到 `forced.map`。与 `zero.map` 对比，ROM 增加 1024 B，RAM 不变。
- 对比 `seed.map` 和 `forced.map`，两项用量都不变。但两个 BIN 文件在偏移 `0x20` 处分别是 `01` 和 `00`。排查内容变化时，还可以用[地址与字节对照实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex#AD)区分内容和加载位置。

在 Linux x86-64 上使用 GCC 14.2、GNU ld 2.44 和 QCCOM 的 Rust 解析及对比函数，交叉检查了五份主样本的 25 对有序组合，每对分别使用 MAP 和 ELF。两种格式总量一致，按目标文件汇总请用 MAP。未运行桌面客户端或连接硬件。实际工程的段布局、启动方式和编译选项可能不同，先检查本次链接生成的文件。

继续练习：[符号消失后，数组还占 RAM 吗？](firmware-symbols.zh-CN.md) 对比两份相同的 CSV，再用六份 MAP 找出两个互相抵消的数组。
