# QCCOM 里，消失的 buffer 还占 RAM 吗？

[English](embedded-debugging-en/25-firmware-symbols.md) · [体积对比基础](firmware-size.zh-CN.md) · [官网 ELF 和 MAP 练习](https://www.zenghi.com/qccom-guides/engineering/firmware/#example)

两次体积对比，导出的 CSV 一模一样。连三份 BIN 都是相同的 32 个字节。一次确实省下了 1 KiB 静态 RAM，另一次连 1 字节也没省。

```csv
name,file,kind,old_rom,old_ram,new_rom,new_ram,delta
buffer,,V,0,1024,0,0,-1024
```

**先看 RAM 卡片的增量，再查符号表。** 上面这行只说明 QCCOM 在新版中没有找到与旧版匹配的 `buffer`。其中的 `new_ram=0` 也可能来自[缺失一侧的默认值](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/toolbox/sizediff.rs#L234-L249)。

![zero.elf 与 hidden.elf 各占 1056 字节 RAM，base.elf 只占 32 字节。后两份都没有 buffer 符号。](embedded-debugging-en/samples/size/symbols/ram.svg)

## 三次对比，分清符号和空间

打开 **工具箱 → 固件和芯片 → 体积对比**。清空名字筛选框，按下表选择旧版本和新版本。前两次各点一次「复制为 CSV」，都应得到上面的内容。本节所需的 ELF 用文末脚本生成。没有编译环境也可以直接做下一节的 MAP 练习。

| 旧版本 → 新版本 | RAM 用量（字节） | RAM Δ | 符号变化 | 新版做了什么 |
| --- | ---: | ---: | --- | --- |
| zero.elf → hidden.elf | 1056 → 1056 | 0 | buffer −1024 | 只移除 buffer 符号 |
| zero.elf → base.elf | 1056 → 32 | −1024 | buffer −1024 | 编译时不再定义数组 |
| hidden.elf → base.elf | 1056 → 32 | −1024 | 无变化行 | 两边都找不到 buffer |

三份 ELF 里都有 `.symtab`。QCCOM 从[静态符号表](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/binview/parse.rs#L194-L229)取名字，按[分配了空间的节](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/binview/parse.rs#L263-L275)计算总量。本例 RAM 用量为 `.data + .bss`。对照 [zero.map](embedded-debugging-en/samples/size/zero.map) 和 [base.map](embedded-debugging-en/samples/size/base.map)，两边 `.data` 都有 16 字节，`.bss` 却从 `0x410` 变为 `0x10`。这段全零数组要留出 RAM，但 `.bss` 是 `NOBITS`，不会给本例的 BIN 增加初值字节。

## 只用 MAP，找出两个互相抵消的数组

两个模块各有一块静态数组。接收区从 256 增到 512 字节，发送区从 768 减到 512 字节。三组构建的 RAM 都是 1056 字节。用 GitHub 的 **Download raw file** 保存每行的两份 MAP，依次比较。

| 旧版本 | 新版本 | 两个模块如何区分 | 符号变化行 | 文件变化行 |
| --- | --- | --- | ---: | ---: |
| [shared-old.map](embedded-debugging-en/samples/size/symbols/shared-old.map) | [shared-new.map](embedded-debugging-en/samples/size/symbols/shared-new.map) | 同名数组，目标文件只有目录不同 | 0 | 0 |
| [files-old.map](embedded-debugging-en/samples/size/symbols/files-old.map) | [files-new.map](embedded-debugging-en/samples/size/symbols/files-new.map) | 两个数组仍叫 page，目标文件叫 rx.o 和 tx.o | 2 | 2 |
| [symbols-old.map](embedded-debugging-en/samples/size/symbols/symbols-old.map) | [symbols-new.map](embedded-debugging-en/samples/size/symbols/symbols-new.map) | 目标文件仍叫 page.o，数组叫 rx_page 和 tx_page | 2 | 0 |

**只区分目录**

在原始 MAP 里搜索 `.bss.page`。旧版的 `a/page.o`、`b/page.o` 分别占 `0x100`、`0x300`，新版各占 `0x200`。QCCOM 会[去掉普通目标文件的目录](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/binview/parse.rs#L514-L522)，再[按输入段显示名和文件名汇总](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/toolbox/sizediff.rs#L29-L52)。两块数组都归入 `(page, page.o)`，合计始终为 1024。此时界面会隐藏「符号 / 文件」切换。

**改用不同的目标文件名**

在「符号」页点「复制为 CSV」。两行同名，顺序可能互换。按文件名辨认各自的增减。

```csv
name,file,kind,old_rom,old_ram,new_rom,new_ram,delta
page,rx.o,V,0,256,0,512,256
page,tx.o,V,0,768,0,512,-256
```

**改用不同的符号名**

切换「符号」和「文件」。两个名字各有变化，按 `page.o` 汇总后正好抵消。若改用对应的 ELF 比较，三组的符号变化行数依次为 0、0、2。这里的 [ELF 比较](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/toolbox/sizediff.rs#L56-L88)把文件名留空，第二组的两个 `page` 仍会合并。

## 在 Linux 上重建九份样本

把 [symbols.sh](embedded-debugging-en/samples/size/symbols.sh)、[sample.c](embedded-debugging-en/samples/size/sample.c) 和 [layout.ld](embedded-debugging-en/samples/size/layout.ld) 放在同一目录。需要支持 `-m32` 的 GCC 和支持 `elf_i386` 的 GNU Binutils。运行 `sh symbols.sh`，进入首行输出的新目录。这些样本只有数据，没有启动代码，请勿运行或烧录。

```sh
size zero.elf hidden.elf base.elf
LC_ALL=C readelf -Ws zero.elf hidden.elf base.elf | grep -E 'File:|Symbol table| buffer$'
cmp zero.bin hidden.bin
cmp zero.bin base.bin
```

`size` 的 `bss` 列依次为 1040、1040、16。脚本用 `objcopy --strip-symbol=buffer zero.elf hidden.elf` 生成副本，原文件保持不变。只有第一份的 `.symtab` 仍列出 `buffer`。两个 `cmp` 都成功且无输出。

排查自己的工程时，保留同一次链接生成的 MAP 和未裁剪的 ELF。先确认两版使用相同的符号保留选项，再核对原始 MAP 中的完整文件路径。若只有总量变化，也可以试试[只改对齐的例子](https://qccom-lab.violetgoldfinch1.chatgpt.site/size#seed-pad)。

在 Linux x86-64 上使用 GCC 14.2、GNU Binutils 2.44 和 QCCOM 的 Rust 读取与比较函数核对了 8 份 MAP 的 64 个有序组合及 9 份 ELF 的 81 个有序组合。CSV 按[导出逻辑](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/app/toolbox3.rs#L815-L824)生成。未运行桌面客户端或连接硬件。
