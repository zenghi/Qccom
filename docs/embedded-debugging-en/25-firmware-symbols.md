# A symbol disappeared. Did the buffer leave RAM?

[简体中文](../firmware-symbols.zh-CN.md) · [Size diff basics](24-firmware-size.md) · [ELF and MAP walkthrough](https://www.zenghi.com/qccom-guides/engineering/en/firmware/#example)

Two QCCOM comparisons produce the same CSV. Even the three raw BIN images are identical, down to the last of their 32 bytes. One change saves 1 KiB of static RAM. The other saves nothing.

```csv
name,file,kind,old_rom,old_ram,new_rom,new_ram,delta
buffer,,V,0,1024,0,0,-1024
```

**Read the delta on the RAM card first. Then check the symbol table.** Here QCCOM could no longer match the old `buffer` to a symbol in the new ELF. The comparison [starts a missing side at zero](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/toolbox/sizediff.rs#L234-L249), which explains how `new_ram=0` can also occur when the storage is still there.

![zero.elf and hidden.elf use 1056 bytes of RAM each. Only base.elf drops to 32 bytes. Both hidden.elf and base.elf lack the buffer symbol.](samples/size/symbols/ram.svg)

## Separate a missing name from a smaller allocation

Open **Toolbox → Firmware & chips → Size diff**. Clear the name filter and select **Old build** and **New build** as shown below. Click **Copy as CSV** for each of the first two pairs. Both should give the CSV above. The script at the end generates the ELFs. To try this without a compiler, start with the MAP exercise in the next section.

| Old → new | RAM in bytes | RAM Δ | Symbol changes | What happened |
| --- | ---: | ---: | --- | --- |
| zero.elf → hidden.elf | 1056 → 1056 | 0 | buffer −1024 | Removed only the buffer symbol |
| zero.elf → base.elf | 1056 → 32 | −1024 | buffer −1024 | Built without the array |
| hidden.elf → base.elf | 1056 → 32 | −1024 | No rows | Neither side has a buffer symbol |

All three ELFs have a `.symtab`. QCCOM reads names from the [static symbol table](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/binview/parse.rs#L194-L229) and computes totals from [allocated sections](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/binview/parse.rs#L263-L275). For these builds RAM equals `.data + .bss`. Compare [zero.map](samples/size/zero.map) with [base.map](samples/size/base.map). Both have 16 bytes of `.data`, but `.bss` shrinks from `0x410` to `0x10`. This zero-initialized array needs RAM. Its `NOBITS` section contributes no initial bytes to the raw image.

## Find two changes that cancel using only MAP files

Two modules each have a static array. The receive buffer grows from 256 to 512 bytes. The transmit buffer shrinks from 768 to 512. RAM stays at 1056 bytes throughout. Use **Download raw file** on GitHub to save each pair of MAP files, then compare them in QCCOM.

| Old | New | What distinguishes the modules | Changed symbols | Changed files |
| --- | --- | --- | ---: | ---: |
| [shared-old.map](samples/size/symbols/shared-old.map) | [shared-new.map](samples/size/symbols/shared-new.map) | Same array name, different directories only | 0 | 0 |
| [files-old.map](samples/size/symbols/files-old.map) | [files-new.map](samples/size/symbols/files-new.map) | Both arrays called page, objects called rx.o and tx.o | 2 | 2 |
| [symbols-old.map](samples/size/symbols/symbols-old.map) | [symbols-new.map](samples/size/symbols/symbols-new.map) | Both objects called page.o, arrays called rx_page and tx_page | 2 | 0 |

**Different directories.** Search the raw maps for `.bss.page`. In the old build, `a/page.o` contributes `0x100` bytes and `b/page.o` contributes `0x300`. Each contributes `0x200` in the new build. QCCOM [drops the directories of ordinary objects](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/binview/parse.rs#L514-L522) and [groups by input section display name and object name](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/toolbox/sizediff.rs#L29-L52). Both arrays count toward `(page, page.o)`, which stays at 1024. The Symbol and File tabs are hidden for this pair.

**Different object names.** Click **Copy as CSV** under **Symbol**. The rows can appear in either order. Use the file column to tell them apart.

```csv
name,file,kind,old_rom,old_ram,new_rom,new_ram,delta
page,rx.o,V,0,256,0,512,256
page,tx.o,V,0,768,0,512,-256
```

**Different symbol names.** Switch between **Symbol** and **File**. Both arrays change, but their changes cancel under `page.o`. Compare the corresponding ELFs and the three pairs give 0, 0 and 2 changed symbols, respectively. The [ELF comparison](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/toolbox/sizediff.rs#L56-L88) leaves the file field blank, so both occurrences of `page` in the second pair still count as one.

## Rebuild all nine examples on Linux

Save [symbols.sh](samples/size/symbols.sh), [sample.c](samples/size/sample.c) and [layout.ld](samples/size/layout.ld) in one directory. Use GCC with `-m32` support and GNU Binutils with `elf_i386` support. Run `sh symbols.sh`, then enter the new directory printed on the first line. These are data-only fixtures without startup code. Do not execute or flash them.

```sh
size zero.elf hidden.elf base.elf
LC_ALL=C readelf -Ws zero.elf hidden.elf base.elf | grep -E 'File:|Symbol table| buffer$'
cmp zero.bin hidden.bin
cmp zero.bin base.bin
```

The `bss` column reads 1040, 1040 and 16. The script uses `objcopy --strip-symbol=buffer zero.elf hidden.elf` to make a separate copy. Only the first ELF still lists `buffer` in `.symtab`. Both `cmp` commands succeed silently.

For a real build, keep the MAP and the unstripped ELF from the same link. Check that both builds used the same symbol retention options. Then compare the full paths in the original maps. If only the totals changed, try the [alignment-only example](https://qccom-lab.violetgoldfinch1.chatgpt.site/size-en#seed-pad).

We checked all 64 ordered pairs of eight MAPs and all 81 ordered pairs of nine ELFs with QCCOM’s Rust loader and comparison functions on Linux x86-64 using GCC 14.2 and GNU Binutils 2.44. We generated the CSV using the [export logic](https://github.com/zenghi/Qccom/blob/4e6f0fa77ac52a78a9a4534574d3ef29200906c1/src/app/toolbox3.rs#L815-L824). The checks did not use the desktop client or a physical board.
