# How can `81 18 2A` be both an array and a map?

[简体中文](../binary-format.zh-CN.md) · [Offline comparison](samples/formats/compare.py) · [Expected output](samples/formats/expected.txt)

Your device protocol says field 24 holds 42. QCCOM shows `[42]`. Keep the original bytes and switch formats by hand. **Both decoders can consume all three bytes.** Check the protocol or the sender’s encoder to decide which reading to use.

## Follow the middle byte

1. Open **Toolbox → Data & protocols → CBOR / MsgPack / Protobuf**. Turn **Base64** off and paste `81 18 2A`. To try the same input in Base64, turn it on and replace the text with `gRgq`.
2. Choose **Auto-detect**. The result shows CBOR. Click the root row to expand it if the child is hidden.
3. Switch between **CBOR** and **MessagePack**. Find the row with value 42. Compare its key and offset. The offset reads as zero-based start + byte count.

![CBOR uses 18 2A for the value 42. MessagePack reads 18 as integer key 24 and uses only 2A for the value.](samples/formats/byte-map.svg)

| Format | Root | Child key | Type | Offset | Value |
| --- | --- | --- | --- | --- | --- |
| CBOR | `array(1)` | `[0]` | `uint` | `1+2` | 42 |
| MessagePack | `map(1)` | `24` | `uint` | `2+1` | 42 |

In CBOR, `18` says the next byte holds an unsigned integer. In MessagePack, `18` itself is decimal 24. Both roots span `0+3`. [Auto-detect](https://github.com/zenghi/Qccom/blob/v3.6.0/src/toolbox/decode.rs#L467-L484) tries CBOR first and accepts a single root with children. That makes the array appear even if the sender encoded a map.

## Why does one entry disappear on JSON export?

Select **MessagePack** and turn **Base64** off. Paste each row separately, starting with the two single-entry maps. Choose **Copy as JSON** and compare the output with the tree. The table omits JSON whitespace.

| HEX | Keys and values in the tree | Copied JSON |
| --- | --- | --- |
| `81 18 2A` | Integer key `24` → 42 | `{"24":42}` |
| `81 A2 32 34 2A` | Text key `"24"` → 42 | `{"24":42}` |
| `82 18 2A A2 32 34 2B` | `map(2)` with `24` → 42 and `"24"` → 43 | `{"24":43}` |

In the last row, `18` is an integer key and `A2 32 34` encodes a two-character string. QCCOM’s [JSON export](https://github.com/zenghi/Qccom/blob/v3.6.0/src/toolbox/decode.rs#L496-L534) turns both into the name `"24"`. The later value, 43, replaces 42. When a field seems to be missing, **count the entries in the tree, compare the JSON keys and keep the original HEX**. The exported object alone cannot recover the two original keys.

## Try two controls

- Paste `81 18 FF`. CBOR gives `[255]` and MessagePack gives `{24: -1}`. Even the sign can change.
- Paste `81 18 CC 80`. CBOR gives two roots, `[204]` and `[]`. MessagePack gives one map, `{24: 128}`. Auto-detect now chooses MessagePack. The maps here use integer-key notation.

## Reproduce offline

Save [compare.py](samples/formats/compare.py) in a separate directory. Install the dependencies in a Python 3.12 virtual environment. The script then runs offline on built-in examples.

```sh
python -m pip install cbor2==6.3.0 msgpack==1.2.4
python compare.py
```

For each integer `n` from 0 through 255, the script encodes a CBOR array `[n]` and a MessagePack map `{24: n}`. The encoders produce **104 identical pairs**, from 24 through 127 inclusive. This range describes the default output of these libraries. For example, the CBOR encoder uses `81 17` for `[23]`, while the decoder also accepts the longer `81 18 17`. In the [expected output](samples/formats/expected.txt), the outer list in `CBOR items` collects all roots, so `[[42]]` represents a single root `[42]`.

We ran QCCOM’s decoder and JSON export functions on synthetic inputs. The decoder file is identical in [v1.9.7](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/decode.rs), the [v3.6.0 prerelease](https://github.com/zenghi/Qccom/blob/v3.6.0/src/toolbox/decode.rs) and [this master snapshot](https://github.com/zenghi/Qccom/blob/c9847dec2e17965ce4442416eb936607689150d0/src/toolbox/decode.rs). Steps follow the [UI code](https://github.com/zenghi/Qccom/blob/c9847dec2e17965ce4442416eb936607689150d0/src/app/toolbox5.rs#L302-L395). We did not run the desktop app or connect a device.

[Send and receive HEX on zenghi.com](https://www.zenghi.com/qccom-guides/serial/en/xcom/) · [Read a C struct](18-struct-layout.md) · [QCCOM Lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/en)
