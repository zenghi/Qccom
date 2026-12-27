# 同一串 `81 18 2A`，为什么既能读成数组，又能读成映射？

[English](embedded-debugging-en/20-binary-format.md) · [离线对照脚本](embedded-debugging-en/samples/formats/compare.py) · [参考输出](embedded-debugging-en/samples/formats/expected.txt)

设备协议说字段 24 的值是 42，QCCOM 却显示数组 `[42]`。先保留原始字节，手动换一次格式。**这三字节恰好能被两种格式完整解析。** 判断发送端用的是哪一种，还要核对协议或编码代码。

## 用偏移看懂中间的 18

1. 打开 **工具箱 → 数据和协议 → CBOR / MsgPack / Protobuf**，关闭 **Base64**，粘贴 `81 18 2A`。如果要对照 Base64，开启后把输入替换为 `gRgq`。
2. 选 **自动识别**。本例会显示 CBOR。若看不到子项，点根行展开。
3. 在 **CBOR** 和 **MessagePack** 之间切换。观察值 42 所在行的「键」和「偏移」。偏移从零开始，写作「起点+字节数」。

![CBOR 用 18 2A 表示 42。MessagePack 把 18 当成整数键 24，只用 2A 表示 42。](embedded-debugging-en/samples/formats/byte-map.svg)

| 手选格式 | 根节点 | 子项的键 | 类型 | 偏移 | 值 |
| --- | --- | --- | --- | --- | --- |
| CBOR | `array(1)` | `[0]` | `uint` | `1+2` | 42 |
| MessagePack | `map(1)` | `24` | `uint` | `2+1` | 42 |

CBOR 的 `18` 指示下一个字节给出无符号整数。MessagePack 的 `18` 本身就是十进制 24。两种读法的根节点都占 `0+3`。QCCOM [自动识别](https://github.com/zenghi/Qccom/blob/v3.6.0/src/toolbox/decode.rs#L467-L484)先试 CBOR，得到一个有子项的根节点就返回。因此，即使发送端发的是映射，此例也会优先显示数组。

## 复制为 JSON 时，两个键怎么只剩一个？

保持 **MessagePack**，关闭 **Base64**。先分别粘贴前两行，再试含有两个键的第三行。每次点 **复制为 JSON**，与树形结果对照。表中省略了 JSON 的换行和缩进。

| HEX | 树中显示的键和值 | 复制出的 JSON |
| --- | --- | --- |
| `81 18 2A` | 整数键 `24` → 42 | `{"24":42}` |
| `81 A2 32 34 2A` | 文本键 `"24"` → 42 | `{"24":42}` |
| `82 18 2A A2 32 34 2B` | `map(2)`，`24` → 42 和 `"24"` → 43 | `{"24":43}` |

第三行中，`18` 是整数键，`A2 32 34` 是两个字符组成的文本键。QCCOM [导出 JSON](https://github.com/zenghi/Qccom/blob/v3.6.0/src/toolbox/decode.rs#L496-L534)时，两者都变成字符串 `"24"`，后写入的 43 覆盖了 42。排查字段缺失时，**先比较树里的条目数和 JSON 的键数，并保留原始 HEX**。只看导出结果无法还原这两个键。

## 两个对照实验

- 粘贴 `81 18 FF`。手选 CBOR 得 `[255]`，手选 MessagePack 得 `{24: -1}`。同样的尾字节，连正负号都可能不同。
- 粘贴 `81 18 CC 80`。手选 CBOR 会看到两个根节点 `[204]` 和 `[]`。MessagePack 得到一个映射 `{24: 128}`。这次自动识别会选 MessagePack。上面的映射用整数键记法表示。

## 离线复算

将 [compare.py](embedded-debugging-en/samples/formats/compare.py) 保存到单独的目录。在 Python 3.12 虚拟环境中安装依赖后，脚本可断网运行，仅处理内置样本。

```sh
python -m pip install cbor2==6.3.0 msgpack==1.2.4
python compare.py
```

依次取 `n = 0…255`，用这两个库分别编码 CBOR 数组 `[n]` 和 MessagePack 映射 `{24: n}`。其中 **104 组**字节完全相同，范围是 24 到 127。这个范围只描述这两种编码器的默认输出。比如 23 的 CBOR 默认写作 `81 17`，解码器也接受较长的 `81 18 17`。[参考输出](embedded-debugging-en/samples/formats/expected.txt)的 `CBOR items` 外层列表收集所有根节点，所以 `[[42]]` 表示一个根节点 `[42]`。

已用合成数据运行 QCCOM 的解码和 JSON 导出函数。[v1.9.7](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/decode.rs)、[v3.6.0 预发布版](https://github.com/zenghi/Qccom/blob/v3.6.0/src/toolbox/decode.rs)和 [master 快照](https://github.com/zenghi/Qccom/blob/c9847dec2e17965ce4442416eb936607689150d0/src/toolbox/decode.rs)的解码模块内容一致。操作步骤依据[界面源码](https://github.com/zenghi/Qccom/blob/c9847dec2e17965ce4442416eb936607689150d0/src/app/toolbox5.rs#L302-L395)。未启动桌面程序或连接设备。

[官网 HEX 收发教程](https://www.zenghi.com/qccom-guides/serial/xcom/) · [按 C 结构体解析数据](struct-layout.zh-CN.md) · [QCCOM Lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/)
