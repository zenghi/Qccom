# Why did two Protobuf readings of 105 turn into `"ii"`?

[简体中文](../protobuf-len.zh-CN.md) · [Schema](samples/protobuf/readings.proto) · [Verification script](samples/protobuf/check.py) · [Expected output](samples/protobuf/expected.txt)

Imagine a device reporting two readings of 105. After a firmware update, the JSON you copy from QCCOM shows `"ii"` where you used to see `[105,105]`. Compare the two captures in HEX. **In this example, the readings stayed the same. The sender changed how it packed one field.** You can reproduce this without a device.

## Locate field 9 in both messages

Open **Toolbox → Data & protocols → CBOR / MsgPack / Protobuf**, turn **Base64** off and select **Protobuf**. Paste each HEX sample separately, replacing the previous input. Expand field 1 and click **Copy as JSON**. The table omits JSON whitespace.

| HEX | Children of field 1 | Copied JSON |
| --- | --- | --- |
| `0A 04 48 69 48 69` | Field 9 twice, both `varint`, at `2+2` and `4+2` | `{"1":{"9":[105,105]}}` |
| `0A 04 4A 02 69 69` | Field 9 once, shown as `string` at `2+4` | `{"1":{"9":"ii"}}` |

![Both messages start with 0A 04. The first contains two 48 69 pairs. The second contains 4A 02 followed by two 69 values.](samples/protobuf/packing.svg)

In both samples, `0A` marks field 1 with wire type 2 (LEN). The next byte, `04`, says four bytes follow. Offsets are zero-based. The span `2+4` starts at offset 2 and covers four bytes, **including the tag and length**.

- **Unpacked.** Each `48` is a varint tag for field 9. Each `69` is decimal 105. The value column also suggests `zigzag -53`. Our field is a `uint32`, so we use 105.
- **Packed.** The tag `4A` marks field 9 as LEN. Its length is `02`. The bytes `69 69` hold two packed values of 105 and also spell `ii`. Without the schema, QCCOM displays text here.

The low three bits of a tag give the wire type. Shift either `0x48` or `0x4A` right by three bits and you get field number 9.

Compare the [Protobuf packing rules](https://protobuf.dev/programming-guides/encoding/#repeated) with `NestedView` and `PackedRecordView` in the sample schema. Both declare the inner field 9 as `repeated uint32`. They differ in its packing option. Both declarations read both messages as `[105, 105]`.

## How can plain text show up as two fields?

Try the following samples in order. Check the type shown for field 1 against the original bytes.

| HEX | Payload as UTF-8 | QCCOM result |
| --- | --- | --- |
| `0A 02 48 69` | `Hi` | `string`. The payload also parses as a single child field. |
| `0A 04 48 69 48 69` | `HiHi` | `message`. Two child fields consume the whole payload. |
| `0A 05 48 69 48 69 21` | `HiHi!` | `string`. Reading the final `21` as a tag would require eight more bytes. |

For these printable payloads of at least two bytes, the [decoder](https://github.com/zenghi/Qccom/blob/9f9afa303e28e48abf25f1f6c420da3e64172374/src/toolbox/decode.rs#L435-L457) favors a nested message only when the entire payload parses and yields more than one direct child. Even after you select Protobuf, the sender's declaration determines the type.

Encode the four outer messages below using [readings.proto](samples/protobuf/readings.proto). All four produce the same six bytes, `0A 04 48 69 48 69`.

| Message | Field 1 | Value under that declaration |
| --- | --- | --- |
| `TextView` | `string` | `"HiHi"` |
| `BytesView` | `bytes` | `48 69 48 69` (HEX) |
| `NestedView` | Embedded message | Field 9 contains `[105, 105]` |
| `PackedView` | Packed `repeated uint32` | `[72, 105, 72, 105]` |

When debugging a device, keep the original HEX. Check the sender's message name, field numbers and types, then decode with the matching `.proto`. QCCOM's [diagnostic JSON](https://github.com/zenghi/Qccom/blob/9f9afa303e28e48abf25f1f6c420da3e64172374/src/toolbox/decode.rs#L496-L534) uses field numbers as keys. [ProtoJSON](https://protobuf.dev/programming-guides/json/#format) derives keys from field names by default. For `NestedView`, it gives `{"record":{"reading":[105,105]}}`.

## Reproduce offline

Save [readings.proto](samples/protobuf/readings.proto) and [check.py](samples/protobuf/check.py) together in an empty directory. From that directory, run these commands in a Python 3.12 virtual environment. After installation the rest runs offline. The second command creates a local `readings_pb2.py` file.

```sh
python -m pip install grpcio-tools==1.86.1 protobuf==7.37.1
python -m grpc_tools.protoc -I. --python_out=. readings.proto
python check.py
python check.py --copies 64
```

The default display shows `Hi` and `HiHi`. Compare it with the [expected output](samples/protobuf/expected.txt). Each run checks all 64 repetition counts. At 64 copies, the payload reaches 128 bytes and the length expands to `80 01`. Paste the bytes from the first HEX line back into QCCOM, omitting the HEX label. The first child now starts at offset 3 instead of 2.

We ran QCCOM's decoder and JSON export functions on synthetic inputs on Linux and checked the readings with generated Python message classes. The decoder is identical in [v1.9.7](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/decode.rs), the [v3.6.0 prerelease](https://github.com/zenghi/Qccom/blob/v3.6.0/src/toolbox/decode.rs) and the linked source snapshot. Steps follow the [UI code](https://github.com/zenghi/Qccom/blob/9f9afa303e28e48abf25f1f6c420da3e64172374/src/app/toolbox5.rs#L302-L395). We did not launch the desktop app or connect hardware.

[Send and receive HEX on zenghi.com](https://www.zenghi.com/qccom-guides/serial/en/xcom/) · [Interactive CBOR and MessagePack comparison](https://qccom-lab.violetgoldfinch1.chatgpt.site/formats-en#byte-2A)
