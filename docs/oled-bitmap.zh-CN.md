# OLED 取模，都是 18 字节，为什么亮点换了位置？

[English](embedded-debugging-en/40-oled-bitmap.md) · [点亮一个像素](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled#page-msb-dot) · [下载两张 PNG、32 组参考值与 C11 练习](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled.zip)

一张 9 × 10 的图，只有第二列第九行是黑点。QCCOM 的行列式和逐列式都导出 18 字节。只看预览和长度，很难发现其中的 `0x80` 从下标 10 移到了 3。

## 用一个点核对驱动的读数顺序

1. 解压样例包。按默认快捷键 `Ctrl+Shift+B` 打开工具箱，在「显示」组选择「字模 / 取模 → 图片取模」。点「选择…」打开 [dot.png](embedded-debugging-en/samples/oled-bitmap/dot.png)。
2. 关掉「保持比例」，设为 9 × 10、单色、阈值 128。关闭抖动和阴码，选高位在前。此时黑点输出 1。
3. 切换取模方式，核对下方 **C 数组**。左上角为 `(0, 0)`，黑点在 `(1, 8)`。下标从 0 起算。下表每组只有一个非零字节。

| 取模方式 | 总字节数 | 下标计算 | 非零字节 |
| --- | ---: | --- | --- |
| [行列式（OLED 页模式）](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled#page-msb-dot) | 18 | 页号 1 × 9 列 + 列号 1 = 10 | `[10] = 0x80` |
| [逐列式](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled#cols-msb-dot) | 18 | 列号 1 × 2 页 + 页号 1 = 3 | `[3] = 0x80` |
| 列行式 | 18 | 与逐列式相同 | `[3] = 0x80` |
| [逐行式](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled#rows-msb-dot) | 20 | 行号 8 × 每行 2 字节 + 0 = 16 | `[16] = 0x40` |

页模式先写完前 8 行的全部 9 列，再写剩下两行。逐列式先写完一列的上下两页，再换列。逐行式则每行单独补齐到两个字节。实际应按屏幕控制器和驱动使用的寻址方式选择。

**为什么不只测两个角？** [仅点亮左上和右下](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled#page-msb-corners)，行列式和逐列式输出相同。换成 [three.png](embedded-debugging-en/samples/oled-bitmap/three.png)，它多了 `(1, 8)`。此时[页模式](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled#page-msb-three)的非零下标为 0、10、17，逐列式为 0、3、17。用实验页分别下载两份原始 BIN，在[二进制对比](https://www.zenghi.com/qccom-guides/engineering/hex-compare/#start)里关闭「自动对齐」，检查原始偏移 `0x03` 和 `0x0A`。

## 预览相同，怎样区分位序和阴码？

回到单点、页模式、高位在前，每次只改一项。

- [改为低位在前](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled#page-lsb-dot)。下标仍为 10，`0x80` 变为 `0x01`。
- [高位在前，开启阴码](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled#page-msb-inv-dot)。`0x80` 变为 `0x7F`，其余 17 个 `0x00` 变为 `0xFF`。末页的补位也会反相。

[单色预览](https://github.com/zenghi/Qccom/blob/52bf4e8f602e5b831b89ef002572d48d154f6b0e/src/app/toolbox2.rs#L1521-L1538)显示取模前的点阵。[导出的注释](https://github.com/zenghi/Qccom/blob/52bf4e8f602e5b831b89ef002572d48d154f6b0e/src/app/toolbox2.rs#L1565-L1573)只写尺寸、取模方式和位序。分别用 `dot_normal` 和 `dot_inverted` 命名两个数组，可以避免混淆。

在解压目录运行 `python3 check_oled.py`（Python 3.8+），[脚本](embedded-debugging-en/samples/oled-bitmap/check_oled.py)会独立核对原图和 [32 组参考字节](embedded-debugging-en/samples/oled-bitmap/expected.tsv)。有 C11 编译器时，可另运行 `cc -std=c11 check.c -o check` 和 `./check` 验证两份头文件。

已从 PNG 解码核对到 C 数组生成。[编码逻辑](https://github.com/zenghi/Qccom/blob/52bf4e8f602e5b831b89ef002572d48d154f6b0e/src/toolbox/bitmap.rs#L42-L86)与 [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7)、[v3.6.0 预发布版](https://github.com/zenghi/Qccom/releases/tag/v3.6.0)一致。未运行桌面安装包或连接实体屏幕。
