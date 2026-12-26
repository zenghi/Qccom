# Three MQTT subscriptions match. Why does QCCOM show →2?

[简体中文](../mqtt-routing.zh-CN.md) · [Interactive lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#overlap-1) · [Offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/mqtt-routing.zip)

This lab runs offline. If QCCOM’s built-in broker is already running, open **Toolbox → Servers & network → MQTT broker**. The left pane lists subscriptions per connection. Messages shows recent publications. When you see `lab/A/temp  q1  →2`, group the matching filters by client. **→2 means the broker put a message into two client send queues.** Check the receiving clients' logs to confirm arrival.

## Follow one publication

Open the [initial example](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#overlap-1). It models a non-retained publication to `lab/A/temp` at QoS 1. All four simulated queues are writable. No server is needed.

| Client | Subscription filters and granted QoS | Matches | Queue result |
| --- | --- | ---: | --- |
| A | `lab/#` at 0 and `lab/+/temp` at 1 | 2 | One copy at QoS 1 |
| B | `#` at 0 | 1 | One copy at QoS 0 |
| C | `$SYS/#` at 1 | 0 | No entry |
| D | `lab/+` at 1 | 0 | No entry |

![Two of the three matching subscriptions belong to A. A gets one queued copy at QoS 1 and B gets one at QoS 0.](samples/topics/overlap.svg)

For each connection, QCCOM's broker finds the highest QoS among matching subscriptions. It then takes the minimum of that value, the publication QoS and its own limit of 1. A gets one entry for two matches. B's QoS 0 entry also counts. Other brokers may handle overlapping subscriptions differently.

## Change one thing at a time

| Starting from the initial example | Matches | A | B | Messages |
| --- | ---: | --- | --- | --- |
| [Keep all subscriptions](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#overlap-1) | 3 | QoS 1 | QoS 0 | `q1 →2` |
| [Disable A's lab/+/temp](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#overlap-1-29) | 2 | QoS 0 | QoS 0 | `q1 →2` |
| [Disable B's #](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#overlap-1-27) | 2 | QoS 1 | — | `q1 →1` |
| [Publish at QoS 0](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#overlap-0) | 3 | QoS 0 | QoS 0 | `→2` |

The first two rows look identical in Messages, even though A's outbound QoS changes. The `q1` badge shows the publication QoS. At QoS 0 the badge disappears. The broker panel's **Publish** button always uses QoS 1. The lab models QoS 0 as a publication from a client.

## Which slash changes the match?

- Both [lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#root-1) and [lab/](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#slash-1) match `lab/#`. The trailing slash adds an empty level, so D's `lab/+` also matches the latter.
- Compare [lab/temp](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#two-1) with [lab//temp](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#empty-1). The empty level between slashes can satisfy `+`. A's `lab/+/temp` now matches and D's filter drops out.
- [$SYS/status](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#system-1) starts with `$`, so B's `#` skips it and C's `$SYS/#` matches. In [lab/$SYS/temp](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics-en#middle-1) the dollar sign is in a later level. A and B both match. These are synthetic topic names.

## Reproduce offline

Save [routes.py](samples/topics/routes.py) and [examples.csv](samples/topics/examples.csv) together. Use Python 3.9 or later with the standard library.

```sh
python3 routes.py > result.csv
python3 routes.py --mask 29 > without-second-filter.csv
python3 routes.py --all > all.csv
```

The first output matches the 20-row reference. In the first table, A’s `lab/#` and `lab/+/temp` have weights 1 and 2. The filters for B, C and D have weights 4, 8 and 16 respectively. Add the weights of enabled subscriptions to get the `mask`. All five give 31. Removing the second gives 29. The `hits` column counts matching subscriptions. In A–D, `0` means queued at QoS 0 and `-` means no entry. The `queued` column counts successful client queue writes.

We checked 10 topics × 2 publication QoS levels × 32 subscription combinations in memory against the matching and routing code from [v1.9.7](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/broker.rs#L74-L146) and [a master snapshot](https://github.com/zenghi/Qccom/blob/0a5f1ff84cdc22d584fb2be81d7c73373b497eca/src/toolbox/broker.rs#L74-L146). A separate test confirmed that a queue with a closed receiver does not count. UI descriptions follow the [Messages implementation](https://github.com/zenghi/Qccom/blob/0a5f1ff84cdc22d584fb2be81d7c73373b497eca/src/app/toolbox2.rs#L797-L845). We did not run the GUI or test network delivery, acknowledgments or retries. [Retained replay on subscription](https://github.com/zenghi/Qccom/blob/0a5f1ff84cdc22d584fb2be81d7c73373b497eca/src/toolbox/broker.rs#L330-L351) follows a separate path.

[MQTT walkthrough on zenghi.com](https://www.zenghi.com/qccom-guides/network/en/mqtt/) · [Diagnose stale retained messages](02-mqtt-local-debug.md)
