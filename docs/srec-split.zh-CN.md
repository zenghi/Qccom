# 同样是 17 字节，为什么 QCCOM 导出的 S7 入口变成了 0？

简体中文 · [English](embedded-debugging-en/54-srec-split.md)

把切点放在最后一个字节之后，QCCOM 只导出一份 S-Record 文件。打开它和原文件，前四行完全一样，最后一行却变了。**如果需要保留本例的入口地址，请清空「按地址拆分」，用「保存…」另存。**

[对比末字节之后的切点](https://qccom-lab.violetgoldfinch1.chatgpt.site/srec#cut-17) · [分出最后一个字节](https://qccom-lab.violetgoldfinch1.chatgpt.site/srec#cut-16) · [离线包](https://qccom-lab.violetgoldfinch1.chatgpt.site/srec.zip)

## 在空目录里复现

1. 下载 [sample.srec](embedded-debugging-en/samples/srec/sample.srec) 的原始文件，保留文件名。它仅含十六进制 `00` 到 `10` 这 17 个递增字节，供文本对照。**请勿烧录。**
2. 按 `Ctrl+Shift+B`，在「固件和芯片」里打开「固件转换 / 合并」。点「添加文件…」，只选这份样例。地址偏移留空或填 `0`。
3. 在「输出」里选 **S-Record**。开启「填充空隙」，填充字节 `FF`，「只取范围」两端留空，「末尾对齐」选「不对齐」。
4. 清空「按地址拆分」，点「保存…」。再依次输入下表中的三个切点，每次点「拆分保存到文件夹…」。每次都选不同的空目录，保留建议文件名，避免覆盖原件和同名结果。

| 按地址拆分 | 输出文件 | 每份数据 | S7 地址 |
| --- | --- | --- | --- |
| 留空 | `sample.srec` | 17 字节 | `08001004` |
| `0x08001011` | `sample_00000000.srec` | 17 字节 | `00000000` |
| `0x08001010` | `sample_00000000.srec`、`sample_08001010.srec` | 16 字节、1 字节 | 两份均为 `00000000` |
| `08001010` | `sample_007A15F2.srec` | 17 字节 | `00000000` |

## 三个地址分别看哪里？

- **入口地址看 S7。** 普通保存把原入口传给写出函数，末行为 `S70508001004DE`。解析出有效切点时，拆分分支给每份文件传入空入口，写出函数用零填入地址，末行为 `S70500000000FA`。即使仅剩一份非空输出，也会走这个分支。
- **数据地址看 S3。** 原文件首条 S3 的地址是 `08001000`。最后一个字节 `10` 位于 `08001010`，恰好在切点上时归后一份。S5 记录的是 S3 条数。原文件有两条 S3，分出末字节后每份各一条。
- **文件名后缀看分段下界。** 第一个区间从零算起，所以 `sample_00000000.srec` 里的数据仍可从 `08001000` 开始。[去掉 0x](https://qccom-lab.violetgoldfinch1.chatgpt.site/srec#bare) 后，纯数字 `08001010` 按十进制解析成 `8001010`，即 `0x007A15F2`。该切点早于整段数据，第一段为空。

在这些设置下，输出区都显示 `17 B` 和 CRC32 `2C183A19`。这两项描述拆分前的数据。要核对入口，请打开文件查看 S7。

## 核验自己的导出结果

把 [check_srec.py](embedded-debugging-en/samples/srec/check_srec.py)、[results.tsv](embedded-debugging-en/samples/srec/results.tsv) 与原始 `sample.srec` 放在同一目录，使用 Python 3.9 或更新版本。Windows 可把 `python3` 换成 `py -3`。

```sh
python3 check_srec.py --check
python3 check_srec.py --mode cut-16 --folder out16
```

第一条命令检查样例和 20 种设置的 36 行参考表。第二条把 `out16` 换成使用 `0x08001010` 时的输出目录。脚本只读预期文件，检查行长度、校验和、S3 数据及地址、S5 条数和 S7 地址，忽略其他文件。`cut-N` 中的 N 是相对 `0x08001000` 的十进制字节偏移，范围为 0 到 17。留空用 `save`，纯数字示例用 `bare`。脚本仅适用于这份样例。

用 QCCOM 的合并、后处理和写出函数复算，并在中英文无窗口 egui 面板中模拟点击和键盘输入。文件实际读写，系统对话框由测试程序提供路径。未运行完整桌面安装包或连接设备。

[切点进制](../src/toolbox/fw.rs#L87-L110) · [保存分支](../src/app/toolbox3.rs#L461-L499) · [S-Record 写出和分段](../src/toolbox/fw.rs#L314-L358) · [BIN 合并](firmware-overlay.zh-CN.md) · [官网指南](https://www.zenghi.com/qccom-guides/)
