# 转储从 0x25 变成 0xA5，为什么没有字段变化行？

[English](embedded-debugging-en/43-svd-fields.md) · [逐位对比](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd#25-A5) · [下载示例、256 个字节的对照表和脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd.zip)

**先看原始值，再看 SVD 覆盖了哪些位。** 本例中 `0x25` 和 `0xA5` 只差第 7 位。QCCOM 的「转储对比」会显示寄存器值变化。下面的字段列表只列值发生变化的具名字段，所以这里没有字段行。

## 在 QCCOM 里复现

[lab.svd](embedded-debugging-en/samples/svd-fields/lab.svd) 描述虚构的 8 位寄存器 `LAB->CTRL`，地址为 `0x00001004`。全程离线，无需接板。先记下已有 SVD 路径。手动路径[优先于工程自动选择](https://github.com/zenghi/Qccom/blob/642c8fdebe47e1627888b0eff4fd5c1e147d0323/src/app/toolbox4.rs#L202-L222)，练习结束后恢复原路径，原先为空就清空。

1. 按默认快捷键 `Ctrl+Shift+B`，在「固件和芯片」下打开「SVD 寄存器」。加载解压后的 `lab.svd`，展开 LAB，选中 CTRL，点「复位值」。应显示 `0xA5`，右侧十进制为 165。
2. 点击位图中的第 7 位，值变为 `0x25`，即 37。对照字段表，GAIN 仍为 2，MODE 仍为 2（Stream），EN 仍为 1。
3. 按 `Ctrl+Shift+P`，搜索「寄存器面板（SVD）」，打开「转储对比」。A 侧粘贴 `LAB->CTRL = 0x25`，B 侧粘贴 `0x00001004: 0xA5`。每侧只放一行。保持 A 不动，按下表修改 B 的值。

| B 侧的值 | 与 0x25 异或 | 改变的位 | 寄存器值下方的字段变化 |
| --- | --- | --- | --- |
| [0xA5](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd#25-A5) | 0x80 | 7 | 无 |
| [0xAD](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd#25-AD) | 0x88 | 7、3 | 无 |
| [0x23](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd#25-23) | 0x06 | 2、1 | MODE 从 2 变为 1 |
| [0xA3](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd#25-A3) | 0x86 | 7、2、1 | MODE 从 2 变为 1 |

## 从原始值还原差异

最低位编号为 0。GAIN 占第 6 至 4 位，MODE 占第 2 至 1 位，EN 占第 0 位。三者合起来覆盖 `0x77`，其余两位的掩码是 `0x88`。两位各有两种取值，所以同一组字段可以对应四个原始字节。试着在练习页找出 `0x25`、`0x2D`、`0xA5` 和 `0xAD`。

保存日志时保留原始字节和使用的 SVD 版本。未命名只说明这份文件没有定义相应字段。判断真实芯片上这些位的用途时，请核对对应型号的参考手册。

**输入时保留十六进制前缀。** 在工具箱的「值」中填 `25`，移开焦点后是 `0x19`。先填 `0x25`，再全选并一次粘贴 `A5`，右侧仍为 37，失焦后恢复 `0x25`。粘贴 `0xA5` 才得到 165。这个例子只用 `0x00` 至 `0xFF`。

## 只改 MODE

运行 [compare_ctrl.py](embedded-debugging-en/samples/svd-fields/compare_ctrl.py)，使用 Python 3.8 或更高版本，无需安装依赖。脚本只处理本例的固定位布局。第二条命令把两边的 MODE 都设成 Single，结果为 `0x23` 和 `0xA3`，第 7 位的差异仍在。

```sh
python3 compare_ctrl.py 0x25 0xA5
python3 compare_ctrl.py 0x25 0xA5 --mode 1
```

[转储对比](https://github.com/zenghi/Qccom/blob/642c8fdebe47e1627888b0eff4fd5c1e147d0323/src/codeview/regs.rs#L405-L460)和[字段运算](https://github.com/zenghi/Qccom/blob/642c8fdebe47e1627888b0eff4fd5c1e147d0323/src/toolbox/svd.rs#L22-L39)已核对 [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) 与 [v3.6.0 预发布版](https://github.com/zenghi/Qccom/releases/tag/v3.6.0) 源码。界面实测覆盖无窗口 egui 的寄存器详情和转储对比，未操作桌面安装包或硬件。查到原始值后，可继续练习[从日志定位源码](https://www.zenghi.com/qccom-guides/engineering/zed/#start)。
