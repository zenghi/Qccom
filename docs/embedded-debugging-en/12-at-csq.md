# Why can an AT+CSQ reply pass offline while QCCOM still waits?

[简体中文](../at-csq.zh-CN.md) · [Download the examples](https://qccom-lab.violetgoldfinch1.chatgpt.site/at-csq.zip)

Open [sample A at 16 bytes](https://qccom-lab.violetgoldfinch1.chatgpt.site/csq-en#A-pair-16). The reply ends in `OK\r`. Both expected lines already match offline. Advance to 17 bytes. The final LF (`0A`) completes the `OK` line, so the simulated device check can now finish.

[Sample D](https://qccom-lab.violetgoldfinch1.chatgpt.site/csq-en#D-pair) has a different problem. An earlier `OK` closes the reply before the signal reading arrives. A later reading and a second `OK` satisfy the offline check. The device check stops matching at the first complete `OK`.

![How the first complete OK sets the reply boundary](samples/csq/first-ok.svg)

## Try the offline check in QCCOM

These controls follow [QCCOM 3.2.0 source revision be9992c](https://github.com/zenghi/Qccom/blob/be9992cb6564bcaddde295ad7d8fec94c72830f5/docs/USER_GUIDE.md?plain=1#L165-L171). If your build lacks **Retest**, use the Python example below. Both routes work without a serial port, model or API key.

1. Open **AI → Retest** directly. In a narrow window, look under **More**. In **Offline retest**, choose **28 B sample** to restore the standalone template. Leave MQTT disabled.
2. Click **Run offline checks**. The built-in sample includes the command echo. Expect **Passed**, `RX 28 B` and `RX @ [9]`. Offsets count bytes from zero.
3. Keep **Match lines** selected. In the RX sample box, select **HEX**. From [csq.hex.txt](samples/csq/csq.hex.txt), copy only the hex byte pairs after one row’s letter. Omit the A–F label. Replace the entire sample with those bytes. **Raw file** reads binary bytes directly, so opening the labeled text file there would include its labels and spaces.
4. Run the default rule `+CSQ: *` once. It accepts any nonempty suffix after the space. Then replace the assertion with these two lines and run again.

```text
+CSQ: 27,99
OK
```

For the full sample A, expect `RX @ [0, 13]`. For D, expect `RX @ [4, 17]`. Stop at the offline result. **Device replay** is a separate operation that can write to hardware.

## Compare all six samples

The **live** columns simulate one poll of a single query after a confirmed write, before timeout, with MQTT checks disabled. Each byte count starts a fresh comparison. The exercise sends nothing.

| Sample | Received bytes | Offline default | Offline two lines | Live default | Live two lines |
|---|---|---|---|---|---|
| A | 17, complete reply | [0] | [0, 13] | [0] | [0, 13] |
| B | 17, `OK` first | [4] | miss2 | miss1 | miss1 |
| C | 15, ends in bare `OK` | [0] | [0, 13] | wait | wait |
| D | 21, `OK` before and after the reading | [4] | [4, 17] | miss1 | miss1 |
| E | 17, value is `17,99` | [0] | miss1 | [0] | miss1 |
| F | 20, ends in `ERROR` | device_error | device_error | device_error | device_error |

Brackets show successful match offsets. `miss1` and `miss2` identify the first unmet assertion. `wait` means the poll still needs a complete `OK` line. A device error takes priority over a matching reading.

## Reproduce the table

Save [check_csq.py](samples/csq/check_csq.py) beside [csq.hex.txt](samples/csq/csq.hex.txt). Run from that directory with Python 3.8 or later.

```sh
python3 check_csq.py
python3 check_csq.py A --bytes 16
python3 check_csq.py D
```

The script models these six ASCII samples and two line rules. QCCOM matches whole lines in order and permits intervening lines. **Exact HEX** compares the entire RX buffer, including echo and line endings. The first-`OK` boundary applies to live line matching. Use these examples to check parsing only. They cannot establish device health or signal quality.

[QCCOM line and error checks](https://github.com/zenghi/Qccom/blob/be9992cb6564bcaddde295ad7d8fec94c72830f5/src/app/studio/retest.rs#L108-L161) · [Reply boundary](https://github.com/zenghi/Qccom/blob/be9992cb6564bcaddde295ad7d8fec94c72830f5/src/app/studio/retest.rs#L399-L424) · [Polling logic](https://github.com/zenghi/Qccom/blob/be9992cb6564bcaddde295ad7d8fec94c72830f5/src/app/studio/retest.rs#L675-L697) · [QCCOM guide to HEX and text](https://www.zenghi.com/qccom-guides/serial/en/xcom/)
