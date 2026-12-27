# Why does a new MQTT subscriber see online after I received offline?

[简体中文](../mqtt-will.zh-CN.md) · English

A device retains `online` and then drops off the network. Subscriber A sees `offline`. A colleague subscribes to the same topic a few seconds later and sees `online`. **A received a live update. The broker still had the earlier value on file for B.**

[Replay the drop](https://qccom-lab.violetgoldfinch1.chatgpt.site/will-en#eof-1-0) · [Change only Will Retain](https://qccom-lab.violetgoldfinch1.chatgpt.site/will-en#eof-1-1) · [Try a planned shutdown](https://qccom-lab.violetgoldfinch1.chatgpt.site/will-en#explicit-1-0) · [Offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/will.zip)

## Which Retain box should I use?

- **Unexpected loss.** Before connecting, open **Server → Advanced → Last Will**. Enter the topic and `offline`. Enable **Retain** next to the will QoS. Once connected, the registered will is locked. The broker publishes it when it detects the lost connection.
- **Planned shutdown.** Open the `QoS 0` menu in the **Publish** bar. Enable **Retain** there, look for `QoS 0 · R` and publish `offline`. Wait for A to receive it, then click **Disconnect**. Receiving DISCONNECT cancels the will. Clearing the publish checkbox has no effect on an already stored value.

These steps follow `master` at `20db279`. The [v1.9.7 client configuration](https://github.com/zenghi/Qccom/blob/v1.9.7/src/net.rs#L32-L45) lacks will settings. Use the replay or the offline kit with that version.

## Run a local comparison

Start the [loopback-only test broker](02-mqtt-local-debug.md). Begin each run with an empty retained store, for example by restarting the nonpersistent test instance. Clean Session leaves retained messages intact. Use three distinct client IDs under **Toolbox → Communication → MQTT**. Use `127.0.0.1:18883`, MQTT 3.1.1, QoS 0 and `lab/node/status` throughout.

1. Connect A and subscribe. Wait for the **Subscribed** confirmation.
2. Configure the device will before connecting. Publish the single line `online` with Retain enabled in the Publish bar. Leave HEX and timed sending off. Wait until A sees it.
3. Try two clean exits first. Disconnect directly in one run. In the next, publish a retained `offline` first. Each time, wait for the broker to process the exit before connecting and subscribing a fresh B. A TX log entry indicates queuing. QoS 0 has no PUBACK.
4. Use the replay for unexpected loss. The fixture shuts down the device’s TCP write side without DISCONNECT. Clicking **Disconnect** attempts to send `E0 00` and tests the clean path.

| Device exit | Will Retain | A after online | Broker stores | B on subscribe |
| --- | --- | --- | --- | --- |
| Disconnect directly | On | No message | online | online |
| TCP close | Off | offline | online | online |
| TCP close | On | offline | offline | offline |
| Send offline without Retain, disconnect | Off | offline | online | online |
| Retain offline, disconnect | Off | offline | offline | offline |
| Zero-byte will, TCP close | On | Empty message | None | No message |

**The subscriber packets in rows two and four are identical.** Open **Inspect packets** in the replay. In row two the device sends no `offline` and ends with `TCP_EOF`. In row four it sends a PUBLISH starting with hex `30`, followed by `E0 00`. In this QoS 0 example a live delivery starts with `30` and a replay starts with `31`. QCCOM’s receive pane shows the topic and payload without the RETAIN bit.

To set a [zero-byte will](https://qccom-lab.violetgoldfinch1.chatgpt.site/will-en#eof_empty-1-1), enable Last Will, enter the topic and leave Content empty. With Will Retain on, loss of the connection clears the old value. A gets a 19-byte PUBLISH with zero payload bytes. B gets no replay. Leaving the regular text publish box blank skips sending altogether.

## Check all 24 traces offline

Save [check_will.py](samples/will/check_will.py), [results.tsv](samples/will/results.tsv) and [frames.tsv](samples/will/frames.tsv) together or extract the kit. Use Python 3.9 or later. On Windows, `py -3` also works.

```sh
python3 check_will.py --check
python3 check_will.py --case eof-1-0 --hex
python3 check_will.py --case explicit_live-1-0 --hex
```

The case ID gives the exit mode, initial Retain and Will Retain. A `1` means enabled. Expect `PASS 24 MQTT QoS 0 traces` followed by the default result. Both selected cases show `live=offline:30 stored=online late=online:31`. The checker reads only these short fixture packets. A dash marks an absent record.

The [QCCOM broker](../../src/toolbox/broker.rs#L75-L109) ran on loopback. Separate tests drove the [MQTT panel](../../src/app/mqtt_ui.rs#L391-L443) and [client](../../src/net.rs#L573-L603) in a minimal harness across 34 Chinese and English sessions. These tests exclude packaged applications and real network failure detection times.

[Official MQTT guide](https://www.zenghi.com/qccom-guides/network/en/mqtt/) · [Diagnose duplicate deliveries](19-mqtt-routing.md)
