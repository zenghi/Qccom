# Can serial 17 and MQTT 27 both pass a QCCOM retest?

[简体中文](../mqtt-retest.zh-CN.md) · [Try the two readings](https://qccom-lab.violetgoldfinch1.chatgpt.site/retest-en#changed-prefix-equal) · [Download both templates and the Python example](https://qccom-lab.violetgoldfinch1.chatgpt.site/retest.zip)

Yes. The serial pattern `+CSQ: *` accepts a nonempty suffix. The MQTT check compares the supplied payload against an independent expectation, `{"csq":27}`. Neither check asks whether the two readings agree. [Switch to the fixed line](https://qccom-lab.violetgoldfinch1.chatgpt.site/retest-en#changed-strict-equal) to catch a change from 27 to 17 when the expected reply is known.

## Try both templates

Start in a fresh manual retest. This exercise needs no device, AI service or broker. The [v1.9.7 release](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) lacks this module in its source tree. Use the web exercise or the script below with that version.

1. In [v3.6.0](https://github.com/zenghi/Qccom/blob/de8721d6a72b2f88eaaaf0b79be8bdd64dfacfe0/docs/USER_GUIDE.md?plain=1#L322-L329), open the AI chat, choose **+**, **Local tools**, then **Retest**. In the [0bf59a7 guide](https://github.com/zenghi/Qccom/blob/0bf59a7d779f88e76e70acfa3882378cd6baf49d/docs/USER_GUIDE.md?plain=1#L180-L187), choose **AI → Retest**. Choose **28 B sample** first. This resets the test plan in manual mode. Keep the RX sample in HEX and the rule on **Match lines**.
2. Under **Test template**, select **Load template** and pick [prefix.json](samples/mqtt-retest/prefix.json). Under **Check MQTT message**, confirm Topic is `bench/01/csq` and **Expected message in full** is `{"csq":27}`. The templates store query and assertion settings. Supply the sample separately.
3. For the first four rows, put each payload in turn into **Actual offline MQTT message** without the code formatting. Use **Run offline checks** only. The offset in `RX @ [9]` is zero-based, so the matched line begins at the tenth byte.
4. In the HEX sample, find `3A 20 32 37 2C` and change just `32` to `31`. The reply now contains `17,99`. Restore the first MQTT payload and run the offline check.
5. Keep this edited sample. Load [fixed.json](samples/mqtt-retest/fixed.json), confirm the payload and repeat. The new rule requires the entire line `+CSQ: 27,99`. No device approval is needed.

| Template and serial value | Actual MQTT message | UTF-8 bytes | RX offsets | Result |
| --- | --- | ---: | --- | --- |
| Prefix · 27 | `{"csq":27}` | 10 | [9] | Passed |
| Prefix · 27 | `{"csq": 27}` | 11 | [9] | MQTT payload mismatch |
| Prefix · 27 | `{"csq":17}` | 10 | [9] | MQTT payload mismatch |
| Prefix · 27 | `{"csq":27.0}` | 12 | [9] | MQTT payload mismatch |
| Prefix · 17 | `{"csq":27}` | 10 | [9] | Passed |
| Fixed · 17 | `{"csq":27}` | 10 | None | Assertion 1 did not match. |
| Fixed · 17 | `{"csq": 27}` | 11 | None | Assertion 1 did not match. |

**What to check first.** A failed serial assertion returns before the MQTT check. When the serial line matched but MQTT failed, compare UTF-8 bytes. The second payload adds a space at offset 7. The third has the expected length but a different digit.

**To disable MQTT checks**, clear both Topic and Expected message in full. Leaving only one empty fails validation. The topic must be concrete. Subscription filters such as `bench/+/csq` or `bench/#` are invalid here. The offline sample has no independent topic input, so a different valid topic can yield the same result. An offline pass says nothing about message origin, a live subscription or device state.

## Read the offline report

Restore the original `32` byte and load the prefix template. [Add one space](https://qccom-lab.violetgoldfinch1.chatgpt.site/retest-en#normal-prefix-space) to the actual payload. At offset 7 the expected byte is `0x32` and the actual byte is `0x20`. With `{"csq":17}` the actual byte there is `0x31`. Compare the three lengths in the [official MQTT exercise](https://www.zenghi.com/qccom-guides/network/en/mqtt/#labentry).

Now leave the topic and expectation in place, clear only the actual message and rerun. In the [report preview](https://github.com/zenghi/Qccom/blob/0bf59a7d779f88e76e70acfa3882378cd6baf49d/src/app/studio/retest.rs#L922-L940), look for `mode = "offline"`. The first record still has `mqtt_observed = true` and `assertion_offsets = [9]`, even though `mqtt_utc_us` is null and the check fails. An empty manual sample counts as supplied. With matching text, `passed` becomes true while `query_passed` and `device_verified` remain false.

## Reproduce the 72 cases

Save [compare.py](samples/mqtt-retest/compare.py) beside [results.csv](samples/mqtt-retest/results.csv). Run with Python 3.8+ from that folder.

~~~sh
python3 compare.py --rx changed --pair equal
python3 compare.py --rx changed --rule strict --pair equal
python3 compare.py --pair space
python3 compare.py --check
~~~

The script models just the supplied cases. `rx_hit` counts bytes in the reply. `first_diff` counts bytes in the payload. Both start at zero. The table records payload differences for inspection even when a serial failure ends the [check](https://github.com/zenghi/Qccom/blob/0bf59a7d779f88e76e70acfa3882378cd6baf49d/src/app/studio/retest.rs#L399-L424) early. The [report fields](https://github.com/zenghi/Qccom/blob/0bf59a7d779f88e76e70acfa3882378cd6baf49d/src/app/studio/retest.rs#L246-L278) and the comparison rules were checked using isolated Rust functions on Linux. The desktop UI and live connections were outside this test.
