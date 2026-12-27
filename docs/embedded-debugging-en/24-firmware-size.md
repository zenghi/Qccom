# Why does a 1 KiB array show up as 2048 in a QCCOM CSV?

[简体中文](../firmware-size.zh-CN.md) · [Five GNU ld maps](samples/size) · [Firmware analysis guide](https://www.zenghi.com/qccom-guides/engineering/en/firmware/)

Add a writable 1024-byte buffer with only its first byte initialized to 1. QCCOM shows 1024 in the **New** column for `buffer`, yet the last field of the copied CSV says 2048. **Check ROM Δ for Flash capacity and RAM Δ for static RAM use.** The CSV field `delta` adds those two changes together.

## Reproduce it with two files

1. Open [base.map](samples/size/base.map) and [seed.map](samples/size/seed.map). Use **Download raw file** on GitHub to save each one. These two text files are all you need. You can skip the compiler and the board.
2. In QCCOM, open **Toolbox → Firmware & chips → Size diff**. Select `base.map` for **Old build** and `seed.map` for **New build**. Both cards show **+1024 B**. If you rebuild at the same paths, click **Reload files**.
3. Look for `buffer` under **Symbol** and click **Copy as CSV**. Switch to **File** to see the totals for `sample.o`. The CSV includes every changed row on the active tab, even rows hidden by the name filter.

```csv
name,file,kind,old_rom,old_ram,new_rom,new_ram,delta
buffer,sample.o,V,0,0,1024,1024,2048
```

In `seed.map`, the runtime address of `.data` in RAM is `0x20000000`. Its load address in Flash is `0x08000010`. The first 16 bytes belong to `config`. Add `0x10` to each address to locate the writable buffer and its initial contents.

![The initial bytes for buffer start at 0x08000020 in Flash. The writable array starts at 0x20000010 in RAM. Each costs 1024 bytes.](samples/size/seed.svg)

This layout stores all 1024 initial bytes in Flash and reserves writable space in RAM. Startup code would typically copy those bytes into RAM. The [Old and New columns](https://github.com/zenghi/Qccom/blob/630cc3ca1da3a6bc9c5e2ff448cedfa9e29ff081/src/app/toolbox3.rs#L861-L865) each show the larger of the two memory costs for that row in that build. The [CSV delta](https://github.com/zenghi/Qccom/blob/630cc3ca1da3a6bc9c5e2ff448cedfa9e29ff081/src/toolbox/sizediff.rs#L215-L225) adds the changes in both costs.

## Keep the array size and change its placement

Use `base.map` as the old build. It uses 32 bytes of ROM and 32 bytes of RAM. The two middle numbers below are changes in the overall totals. The last number comes from the `buffer` symbol row. All values are in bytes.

| New build | Placement in this example | ROM Δ | RAM Δ | CSV delta |
| --- | --- | ---: | ---: | ---: |
| [zero.map](samples/size/zero.map) | Writable, all zeros, `.bss` | 0 | +1024 | 1024 |
| [seed.map](samples/size/seed.map) | Writable, first byte set to 1, `.data` | +1024 | +1024 | 2048 |
| [table.map](samples/size/table.map) | Read-only, same initial bytes, `.rodata` | +1024 | 0 | 1024 |
| [pad.map](samples/size/pad.map) | Writable, 32-byte alignment, `.data` | +1040 | +1040 | 2048 |

**Switch the old build to `zero.map` and the new build to `table.map`.** ROM grows by 1024 and RAM shrinks by 1024. The CSV delta is zero, yet the row is present because both costs changed. Only make the buffer read-only if the program never needs to modify it.

**Now compare `seed.map` with `pad.map`.** Both cards show +16 B and the symbol table has no changed rows. Look immediately above `.data.buffer` in `pad.map`.

```text
 *fill*         0x20000010       0x10
 .data.buffer   0x20000020      0x400 sample.o
```

The linker inserted 16 bytes to move the array from `0x20000010` to the next 32-byte boundary. The array still occupies `0x400` bytes. QCCOM uses [output sections for totals and input sections for attribution](https://github.com/zenghi/Qccom/blob/630cc3ca1da3a6bc9c5e2ff448cedfa9e29ff081/src/toolbox/sizediff.rs#L28-L53). The padding contributes to the totals without increasing the size of `buffer`. Both totals rise from 1056 to 1072 bytes. Both values [round to the same display](https://github.com/zenghi/Qccom/blob/630cc3ca1da3a6bc9c5e2ff448cedfa9e29ff081/src/app.rs#L7884-L7890) of `1.0 KB`, so check the byte deltas.

## Change only a compiler flag

Save [sample.c](samples/size/sample.c), [layout.ld](samples/size/layout.ld) and [rebuild.sh](samples/size/rebuild.sh) in one directory. On Linux x86-64 with GCC supporting `-m32` and GNU ld supporting `elf_i386`, run `sh rebuild.sh`. It creates maps, ELFs and raw images in a fresh subdirectory. The fixtures contain only data and have no startup code. Do not run or flash the images.

- With GCC's `-fno-zero-initialized-in-bss`, the same all-zero array produces `forced.map`. Compared with `zero.map`, ROM grows by 1024 bytes and RAM stays the same.
- Compare `seed.map` with `forced.map`. Both totals stay the same, but the BIN files differ at offset `0x20`. The first has `01` there and the second has `00`. Try the [address and byte comparison](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex-en#AD) to distinguish a content change from a move.

We checked all 25 ordered pairs of the five main builds using both MAP and ELF inputs on Linux x86-64 with GCC 14.2, GNU ld 2.44 and QCCOM's Rust parsing and comparison functions. The totals agreed across formats. Use MAP for object-file attribution. The checks did not involve the desktop client or a physical board. Check your own link output because section layout, startup behavior and build flags vary.

Next, [check whether a missing symbol freed RAM](25-firmware-symbols.md). Compare two identical CSV exports, then use six maps to find two changes that cancel.
