# Protobuf 里的两个 105 为什么变成了 `"ii"`？

[English](embedded-debugging-en/21-protobuf-len.md) · [示例定义](embedded-debugging-en/samples/protobuf/readings.proto) · [复算脚本](embedded-debugging-en/samples/protobuf/check.py) · [参考输出](embedded-debugging-en/samples/protobuf/expected.txt)

假设设备连续上报了两个读数 105。换了一版固件，QCCOM 复制出的 JSON 却从 `[105,105]` 变成了 `"ii"`。先对照两帧的 HEX。**在这个例子里，读数没变，发送端只改了同一字段的打包方式。** 不需要串口或开发板就能复现。

## 在两条报文里找字段 9

打开 **工具箱 → 数据和协议 → CBOR / MsgPack / Protobuf**。关闭 **Base64**，手选 **Protobuf**。依次粘贴两行 HEX，每次完整替换输入。展开字段 1，点 **复制为 JSON**。下表省略了空白。

| HEX | 字段 1 下的内容 | 复制出的 JSON |
| --- | --- | --- |
| `0A 04 48 69 48 69` | 两个字段 9，都是 `varint`，偏移 `2+2` 和 `4+2` | `{"1":{"9":[105,105]}}` |
| `0A 04 4A 02 69 69` | 一个字段 9，显示 `string`，偏移 `2+4` | `{"1":{"9":"ii"}}` |

![两条报文都从 0A 04 开始。第一条用两对 48 69，第二条用 4A 02 加两个 69。](embedded-debugging-en/samples/protobuf/packing.svg)

两条报文的 `0A` 都表示字段 1 使用线类型 2（LEN），`04` 表示接下来有 4 字节。偏移从零开始，`2+4` 表示从第 2 号字节开始占 4 字节，**包含标签和长度**。

- **分开写**。每个 `48` 都是字段 9 的 varint 标签。`69` 是十进制 105。值栏里的 `zigzag -53` 是另一种整数解释。本例声明为 `uint32`，所以读 105。
- **打包写**。`4A` 是字段 9 的 LEN 标签，`02` 是长度。`69 69` 既能表示两个打包的 105，也恰好是可打印文本 `ii`。没有字段定义时，QCCOM 在这里显示文本。

标签的低 3 位是线类型。把 `0x48` 和 `0x4A` 分别右移 3 位，字段号都是 9。

对照 [Protobuf 打包规则](https://protobuf.dev/programming-guides/encoding/#repeated)和示例里的 `NestedView`、`PackedRecordView`。内层字段 9 都声明为 `repeated uint32`，打包选项一个为 `false`，一个为 `true`。两种声明都能从这两条报文读出 `[105, 105]`。

## 明明是文本，为什么也能显示两个字段？

按顺序再试三行。每次先看字段 1 的类型，再看原始字节。

| HEX | 把正文当作 UTF-8 | QCCOM 的判断 |
| --- | --- | --- |
| `0A 02 48 69` | `Hi` | `string`。正文也能解析成一个子字段。 |
| `0A 04 48 69 48 69` | `HiHi` | `message`。正文能完整解析成两个子字段。 |
| `0A 05 48 69 48 69 21` | `HiHi!` | `string`。若把末尾的 `21` 当成标签，后面还缺 8 字节。 |

对于这些可打印的多字节正文，[解码器](https://github.com/zenghi/Qccom/blob/9f9afa303e28e48abf25f1f6c420da3e64172374/src/toolbox/decode.rs#L435-L457)只在嵌套解析能读完整段且得到多个直接子项时优先显示消息。即便手选了 Protobuf，字段 1 的实际声明仍需从发送端确认。

用 [readings.proto](embedded-debugging-en/samples/protobuf/readings.proto) 的四种外层定义分别编码，下面四行都得到同样的六字节 `0A 04 48 69 48 69`。

| 选择的消息 | 字段 1 的声明 | 按声明读取 |
| --- | --- | --- |
| `TextView` | `string` | `"HiHi"` |
| `BytesView` | `bytes` | `48 69 48 69`（HEX） |
| `NestedView` | 嵌套消息 | 字段 9 为 `[105, 105]` |
| `PackedView` | 打包的 `repeated uint32` | `[72, 105, 72, 105]` |

排查真实设备时，保留原始 HEX，核对发送端的消息名、字段号和类型，再用对应版本的 `.proto` 解码。QCCOM 的[诊断 JSON](https://github.com/zenghi/Qccom/blob/9f9afa303e28e48abf25f1f6c420da3e64172374/src/toolbox/decode.rs#L496-L534)使用字段号作键。[ProtoJSON](https://protobuf.dev/programming-guides/json/#format) 默认使用字段名转换后的键，例如 `NestedView` 的结果为 `{"record":{"reading":[105,105]}}`。

## 离线复算

把 [readings.proto](embedded-debugging-en/samples/protobuf/readings.proto) 和 [check.py](embedded-debugging-en/samples/protobuf/check.py) 放在同一空目录。在该目录用 Python 3.12 虚拟环境运行以下命令。安装依赖后可以断网。第二步生成本地文件 `readings_pb2.py`。

```sh
python -m pip install grpcio-tools==1.86.1 protobuf==7.37.1
python -m grpc_tools.protoc -I. --python_out=. readings.proto
python check.py
python check.py --copies 64
```

默认展示 `Hi` 和 `HiHi`，可对照[参考输出](embedded-debugging-en/samples/protobuf/expected.txt)。每次都会检查重复 1 至 64 次的全部样本。选 64 次时，正文正好 128 字节，长度从一个字节扩展为 `80 01`。把输出中第一行 HEX 的字节粘回 QCCOM（略去 HEX 标签），首个子项就从偏移 2 移到 3。

在 Linux 上用合成输入实测了 QCCOM 的解码与 JSON 导出函数，并用编译出的 Python 消息类交叉核对。[v1.9.7](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/decode.rs) 和 [v3.6.0 预发布版](https://github.com/zenghi/Qccom/blob/v3.6.0/src/toolbox/decode.rs)的解码模块与上述源码相同。步骤依据[界面代码](https://github.com/zenghi/Qccom/blob/9f9afa303e28e48abf25f1f6c420da3e64172374/src/app/toolbox5.rs#L302-L395)，未启动桌面程序或连接硬件。

[官网 HEX 收发教程](https://www.zenghi.com/qccom-guides/serial/xcom/) · [CBOR 与 MessagePack 交互对照](https://qccom-lab.violetgoldfinch1.chatgpt.site/formats#byte-2A)
