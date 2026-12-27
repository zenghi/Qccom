# Two Modbus reads return 1000. Which table did each come from?

[简体中文](../modbus-tables.zh-CN.md) · [Try holding register 9](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables-en#nine) · [Try input register 0](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables-en#input)

A colleague sends you two data bytes, `03 E8`, and calls the reading a temperature of 1000. As an unsigned big-endian integer, the value is indeed 1000. The bytes alone tell you nothing about the quantity, its unit or even the table it came from. A fresh QCCOM simulator gives you two ways to get that number.

## Look one cell to the right

Press `Ctrl+Shift+B` and choose **Communication → Modbus slave** in the toolbox. Leave the service stopped. Change **Start address** beside the table tabs. Leave **Slave ID** alone. It identifies the station. The numbers and ON/OFF buttons are editable, so use the linked exercises if the local data has already changed.

1. Select **Holding registers**, turn HEX off and set Start address to `9`. The first two values are `1000` and `0`.
2. Turn HEX on. The values become `03E8` and `0000`. The small address labels still show decimal `9` and `10`.
3. Switch to **Input registers** at the same start address. The first two values are now `03F1` and `0000`. Change Start address to `0` to see `03E8` and `03E9`. Turn HEX off to read `1000` and `1001`.

**The second value separates these two examples.** To identify a real reading, keep the request with its response. Each protocol data unit (PDU) below contains the function code and its data in hex. In the first two replies, the data starts with `03 E8` even though the requests use different functions and offsets.

| Table | Decimal offset | Count | Request PDU | Normal response PDU | Values |
| --- | ---: | ---: | --- | --- | --- |
| Holding registers | 9 | 2 | `03 00 09 00 02` | `03 04 03 E8 00 00` | 1000, 0 |
| Input registers | 0 | 2 | `04 00 00 00 02` | `04 04 03 E8 03 E9` | 1000, 1001 |
| Holding registers | 0 | 2 | `03 00 00 00 02` | `03 04 00 64 00 C8` | 100, 200 |
| Coils | 0 | 2 | `01 00 00 00 02` | `01 01 00` | OFF, OFF |
| Discrete inputs | 0 | 2 | `02 00 00 00 02` | `02 01 01` | ON, OFF |

The two `04` bytes in the second reply have different jobs. The first identifies the input register read. The second counts the four data bytes that follow. Each word arrives high byte first. A normal read response omits the starting offset. The grid start only controls the top left cell. [Move the grid](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables-en#moved) and the selected read offset stays put.

## Where does the extra 00 come from on bit nine?

Starting at discrete input 0, [read eight bits](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables-en#eight) for `02 01 01` or [nine bits](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables-en#bits) for `02 02 01 00`. Packing starts at the low bit of each data byte. The low bit of the final `00` records the ninth input as OFF. The other seven bits are padding. The two data bytes alone cannot tell you whether the request asked for nine or sixteen inputs.

## Why does the guide show 1111 and 2222?

The [website example](https://www.zenghi.com/qccom-guides/network/en/modbus/#example) assumes a manual that maps label 40001 to offset 0. The exercise sets holding registers 9 and 10 to decimal 1111 and 2222 first. With separate single-register reads, [40010](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables-en#guide9) returns `03 02 04 57` and [40011](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables-en#guide10) returns `03 02 08 AE`. A fresh simulator starts at 1000 and 0 in those cells. Check the address map, data type and scaling in your own device manual.

## Check the examples locally

[Download the exercise](https://qccom-lab.violetgoldfinch1.chatgpt.site/tables.zip) or save the [script](samples/modbus-tables/check_tables.py), [168 default cases](samples/modbus-tables/defaults.tsv) and [eight guide and comparison cases](samples/modbus-tables/guide.tsv) together. Run with Python 3.8 or later. On Windows, you can substitute `py -3` for `python3`.

```sh
python3 check_tables.py --check
python3 check_tables.py --start 9 --count 2
python3 check_tables.py --guide --start 9 --count 1
python3 check_tables.py --guide --start 10 --count 1
python3 check_tables.py --reply "02 02 01 00" --count 9
```

The last command prints `Discrete inputs 1 0 0 0 0 0 0 0 0`. The script handles successful reads of 1–16 items with functions 01–04. Supply the count from the request and exclude any station ID, TCP header or RTU checksum. It opens no port.

The examples were checked in memory against the [initial tables](../../src/toolbox/mbslave.rs#L16-L39) and [read handler](../../src/toolbox/mbslave.rs#L78-L120). The [grid controls](../../src/app/toolbox2.rs#L304-L360) were tested separately. The tests used neither the full desktop application nor hardware. If your manual defines a pair of words as a single float, continue with the [word order exercise](https://github.com/zenghi/Qccom/blob/master/docs/embedded-debugging-en/13-modbus-float.md).
