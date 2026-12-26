# Why does swapping Modbus TCP words change only one temperature reading?

[简体中文](../modbus-float.zh-CN.md) · [Download the samples](https://qccom-lab.violetgoldfinch1.chatgpt.site/modbus-float.zip)

Two simulated temperature channels are exactly 5 °C apart. [Read four registers in ABCD order](https://qccom-lab.violetgoldfinch1.chatgpt.site/float-en#0-4-abcd), then [switch to CDAB](https://qccom-lab.violetgoldfinch1.chatgpt.site/float-en#0-4-cdab). Watch the second channel. The first gives the same answer either way.

| Channel | Register offsets | Raw words in reply order | ABCD (°C) | CDAB (°C) |
| --- | --- | --- | ---: | ---: |
| 1 | 0 and 1 | `41C8 41C8` | 25.03212 | 25.03212 |
| 2 | 2 and 3 | `41C8 41F0` | 25.032196 | 30.03212 |

Each IEEE 754 single-precision float occupies two 16-bit registers. This simulator puts the low word first. CDAB swaps the words while preserving the bytes inside each word. Channel 1 has identical words. Channel 2 gives us a useful check because only CDAB restores the known 5 °C difference.

![Four holding registers grouped into two temperature readings](samples/modbus-float/float-pairs.svg)

## Check the sample locally

Save [word_order.py](samples/modbus-float/word_order.py) and run it from its directory with Python 3.9 or later. The self-test checks all ten valid read ranges in memory and prints the three possible two-word pairs. It opens no socket.

```sh
python3 word_order.py --check
```

## Read once in QCCOM

For the desktop exercise, start the read-only simulator and keep the terminal open.

```sh
python3 word_order.py
```

1. In QCCOM, select **TCP → Client**. Set **Host** to `127.0.0.1` and **Port** to `15020`. If that port is busy, start the script with `python3 word_order.py --port 0` and use the port it prints. Click **Connect**.
2. On the log toolbar, open **⋯ → Modbus master…** and turn **Poll** off. Set **Slave** to `1`, **Function** to **03 Read holding registers**, **Start address** to `0000` and **Count** to `4`. The address field supplies the `0x` prefix. Count is in registers, so two floats need four.
3. Choose **Display → HEX** and click **Send** once. Leave the address unchanged until **Read OK** appears and the success count increases. A timeout can leave earlier values visible. Compare the four words with the [recorded request and response](samples/modbus-float/frames.txt). The first two bytes are a transaction ID and can change between requests.
4. Change **Display** to **FLOAT**. Turn **Word swap CDAB** off, then on. QCCOM reuses the same reply. **Raw** keeps the original order while **Value** reflects the switch.

## Test the register boundaries

Keep CDAB on. Each change to the address or count needs a new **Send** and a successful reply.

- [Start 0000, count 3](https://qccom-lab.violetgoldfinch1.chatgpt.site/float-en#0-3-cdab). Channel 2 has only one word left. QCCOM shows `41C8` under Raw and a dash under Value.
- [Start 0001, count 2](https://qccom-lab.violetgoldfinch1.chatgpt.site/float-en#1-2-cdab). Offset 1 supplies the second half of channel 1. Offset 2 supplies the first half of channel 2. Together they decode to **25.03212 °C** in either order. Neither channel starts here.
- [Start 0002, count 2](https://qccom-lab.violetgoldfinch1.chatgpt.site/float-en#2-2-cdab). The complete second channel reads **30.03212 °C**.

Disconnect to stop the single-client simulator. For a real device, confirm the first register, data type and word order in its register map. See the [QCCOM addressing guide](https://www.zenghi.com/qccom-guides/network/en/modbus/) for converting labels such as 40010 to protocol offsets.

The example uses synthetic data and QCCOM’s display logic from [v1.9.7](https://github.com/zenghi/Qccom/blob/bee8f86a5242a844a7f24499effbebb0876124b0/src/app/dbgtools.rs#L334-L454) and [3.2.0 source revision be9992c](https://github.com/zenghi/Qccom/blob/be9992cb6564bcaddde295ad7d8fec94c72830f5/src/app/dbgtools.rs#L372-L492). Tests covered loopback TCP and isolated source functions. No physical device or installed QCCOM build was tested.
