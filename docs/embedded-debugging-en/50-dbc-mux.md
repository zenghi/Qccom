# Why did the CAN event count rise while both temperatures stayed the same?

[简体中文](../dbc-mux.zh-CN.md) · [Replay ten frames](https://qccom-lab.violetgoldfinch1.chatgpt.site/dbc-en#inlet) · [Download the offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/dbc.zip)

Open [frame 3](https://qccom-lab.violetgoldfinch1.chatgpt.site/dbc-en#mode3). At 300 ms, Inlet still shows 12.250 °C and Outlet shows 44.125 °C. Look at the time below each value. Those readings arrived at 100 ms and 200 ms. Frame 3 added only a `321.Mode` sample.

## Check the first byte before converting the word

The [example DBC](samples/dbc-mux/temperatures.dbc) describes a fictional temperature station. The decimal ID in `BO_ 801` corresponds to standard ID `0x321`. The first data byte, `Mode`, selects one of two signals. Both use the same remaining bytes. Each specifies its own byte order. Divide the unsigned word by eight and subtract 20 to get degrees Celsius.

| Frame | Data | Selected branch | New temperature |
| --- | --- | --- | --- |
| 1 | `01 02 01` | `m1`, little-endian, `0x0102` = 258 | `321.Inlet` 12.250 °C |
| 2 | `02 02 01` | `m2`, big-endian, `0x0201` = 513 | `321.Outlet` 44.125 °C |
| 3 | `03 02 01` | Mode 3 has no `m3` branch | None |
| 4 | `01 02` | Mode 1, one byte short of a full word | None |
| 9 | `01 A0 00` | Inlet, `0x00A0` = 160 | `321.Inlet` 0.000 °C |
| 10 | `02 00 A0` | Outlet, `0x00A0` = 160 | `321.Outlet` 0.000 °C |

Frames 1 and 2 both end in `02 01`. Inlet starts at bit 8, the least significant bit of the second byte. Here `02` is the low byte. Outlet starts at bit 15, the most significant bit of that same byte. Here `02` is the high byte. Changing the selector changes both the channel and the value.

[Frames 5–8](samples/dbc-mux/sequence.tsv) use an extended frame with the same numeric ID, a remote frame, standard ID `0x322` and an empty payload. All four produce events. None adds a Mode or temperature sample. See [SLCAN and DLC](45-slcan-dlc.md) for the length field.

## Which number should you divide by?

Select [frame 10](https://qccom-lab.violetgoldfinch1.chatgpt.site/dbc-en#zero2) and expand the comparison of sample means. In each `new_*` column, skip `-` and keep `0.000`. The `last_*` columns show the latest readings. Counting them again would duplicate older samples.

- Inlet has two samples. `(12.250 + 0) ÷ 2 = 6.125 °C`.
- Outlet also has two samples. `(44.125 + 0) ÷ 2 = 22.0625 °C`.
- Filling each channel’s eight gaps with zeros and dividing by ten gives 1.225 °C and 4.4125 °C. In this sequence both results are 80% too low. The example uses arithmetic means without time weighting.

## Reproduce the result offline

Extract the kit, then run these commands next to [check_dbc.py](samples/dbc-mux/check_dbc.py). Use Python 3.9+ with the standard library. On Windows try `py -3` in place of `python3`.

```sh
python3 check_dbc.py --check
python3 check_dbc.py --replay
python3 check_dbc.py --payload "01 02"
python3 check_dbc.py --payload "01 A0 00"
```

Expect `114 single records and 10 replay steps OK`. The short payload returns Mode alone. The final one returns Mode and a zero Inlet reading. Pass only 0–3 data bytes to `--payload`. The Python model checks [114 reference records](samples/dbc-mux/results.tsv) using fixed rules. Editing the DBC file will not change those rules.

## Follow the data in QCCOM

1. In the Debug log toolbar, open More → Acquisition · VOFA+ / CAN → [File → Load DBC](../../src/app/lab/ui.rs#L34-L67). Choose `temperatures.dbc` and look for `DBC · 1 IDs`.
2. Loading the definition [enables SLCAN](../../src/app/lab.rs#L437-L440). Look for new records in the built-in CAN tool. The [capture loop](../../src/app/lab.rs#L533-L575) records RX and TX events and skips signal decoding for remote frames. Reloading the definition leaves processed frames alone. Serial log text and the two TSV files cannot substitute for the CAN trace queue.
3. Check the [frame type, ID and selector](../../src/capture/dbc.rs#L111-L133), then the [per-channel samples](../../src/capture.rs#L227-L243). For further reading, see the [QCCOM capture and replay guide](https://www.zenghi.com/qccom-guides/lab/en/qrec/#start).

We checked the decoder and capture excerpts offline at `master` commit `174d59a`. The [v3.6.0 prerelease](https://github.com/zenghi/Qccom/releases/tag/v3.6.0) has matching source for these features. [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) lacks this DBC loader. We did not run either desktop build, connect an adapter or transmit frames.
