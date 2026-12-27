# 两次都读到 1000，怎么分辨是哪张 Modbus 表？

[English](embedded-debugging-en/48-modbus-tables.md) · [对照保持寄存器 9](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables#nine) · [对照输入寄存器 0](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables#input)

有人发来两个数据字节 `03 E8`，说温度读数是 1000。按无符号大端整数解出来确实是 1000，但凭这两个字节看不出测量对象、单位，甚至看不出读了哪张表。用 QCCOM 的全新模拟从站就能复现这个歧义。

## 先看相邻一格

按 `Ctrl+Shift+B`，在工具箱的「通信调试」中选择「Modbus 从站」。保持服务停止。只改表格旁的**起始地址**，别动上方表示站号的**从站地址**。表格里的数字和 ON/OFF 都可编辑。若已改过，直接用上方的离线练习对照。

1. 选「保持寄存器」，关闭 HEX，把起始地址设为 `9`。第一行开头是 `1000` 和 `0`。
2. 打开 HEX，这两格显示 `03E8` 和 `0000`。小字地址仍为十进制的 `9`、`10`。
3. 切到「输入寄存器」，先别挪起点。现在开头是 `03F1` 和 `0000`。再将起始地址设为 `0`，开头变成 `03E8` 和 `03E9`。关闭 HEX 就能看见 `1000` 和 `1001`。

**第二格可以区分这两个样例。** 要确认实际来源，请把请求和应答一起保留。以下十六进制串是协议数据单元（PDU），只含功能码及其数据。前两行的应答数据都以 `03 E8` 开头，功能码和请求偏移却不同。

| 表 | 十进制偏移 | 数量 | 请求 PDU | 正常应答 PDU | 解出的值 |
| --- | ---: | ---: | --- | --- | --- |
| 保持寄存器 | 9 | 2 | `03 00 09 00 02` | `03 04 03 E8 00 00` | 1000、0 |
| 输入寄存器 | 0 | 2 | `04 00 00 00 02` | `04 04 03 E8 03 E9` | 1000、1001 |
| 保持寄存器 | 0 | 2 | `03 00 00 00 02` | `03 04 00 64 00 C8` | 100、200 |
| 线圈 | 0 | 2 | `01 00 00 00 02` | `01 01 00` | OFF、OFF |
| 离散输入 | 0 | 2 | `02 00 00 00 02` | `02 01 01` | ON、OFF |

第二行应答的两个 `04` 含义不同。第一个选择输入寄存器，第二个说明后面还有四个数据字节。每个寄存器高字节在前。正常读应答里没有起始偏移。表格的起始地址只决定左上角显示哪一格，[移动表格](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables#moved)也不会改变已选的读取偏移。

## 读到第九位时，多出来的 00 是什么？

从离散输入偏移 0 开始，[读 8 位](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables#eight)得到 `02 01 01`，[读 9 位](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables#bits)得到 `02 02 01 00`。每个数据字节从最低位开始装。最后的 `00` 里有一位表示第九个输入为 OFF，其余七位补零。仅凭两个数据字节无法知道请求读了 9 位还是 16 位。

## 为什么官网里是 1111 和 2222？

[官网示例](https://www.zenghi.com/qccom-guides/network/modbus/#example)假定设备手册将 40001 映射到偏移 0，并事先在保持寄存器 9、10 填入十进制 1111、2222。分别读取一个寄存器，[40010](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables#guide9) 应答为 `03 02 04 57`，[40011](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables#guide10) 应答为 `03 02 08 AE`。原始模拟表这两格为 1000、0。换设备时请查它自己的地址表、类型和缩放规则。

## 本地复算

[下载练习包](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables.zip)，或将[脚本](embedded-debugging-en/samples/modbus-tables/check_tables.py)、[168 条初值记录](embedded-debugging-en/samples/modbus-tables/defaults.tsv)和[8 条官网对照及扩展示例](embedded-debugging-en/samples/modbus-tables/guide.tsv)放在同一目录。用 Python 3.8 以上版本运行，Windows 可将 `python3` 换成 `py -3`。

```sh
python3 check_tables.py --check
python3 check_tables.py --start 9 --count 2
python3 check_tables.py --guide --start 9 --count 1
python3 check_tables.py --guide --start 10 --count 1
python3 check_tables.py --reply "02 02 01 00" --count 9
```

最后一条应输出 `Discrete inputs 1 0 0 0 0 0 0 0 0`。脚本只处理功能码 01 至 04、每次 1 至 16 项的正常读应答。数量照原请求填写，去掉站号、TCP 报头和 RTU 校验。脚本不打开端口。

示例已用[初始表](../src/toolbox/mbslave.rs#L16-L39)和[读处理代码](../src/toolbox/mbslave.rs#L78-L120)在内存中核对，并单独复测了[表格控件](../src/app/toolbox2.rs#L304-L360)。未启动完整桌面程序或连接硬件。若设备手册明确把两个字组合成一个浮点数，接着看[字序对照](https://github.com/zenghi/Qccom/blob/master/docs/modbus-float.zh-CN.md)。
