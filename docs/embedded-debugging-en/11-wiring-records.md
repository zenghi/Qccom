# Why does an old connection survive a wiring change?

[简体中文](../wiring-records.zh-CN.md) · English · [Compare the logs online](https://qccom-lab.violetgoldfinch1.chatgpt.site/wiring-en#append) · [Bilingual samples and comparison script](https://qccom-lab.violetgoldfinch1.chatgpt.site/f1-wiring.zip)

You moved the board’s `U1.D1` wire to `T1.RXD` on the adapter, but the export still pairs `U1.D1` with `T1.TXD`. **From circuit appends new endpoint pairs and keeps existing rows. Done changes the checkmark. Every row goes into the export.** Before handing off a build, generate a fresh log from the current circuit and compare it with the old one.

![Simulation only. Move D1 from TXD to RXD and keep ground connected. Without probes, reusing the log gives three rows and a new log gives two.](samples/wiring/f1.svg)

## Compare three snapshots

F1 is the ID of a built-in fault example. **Keep this exercise in simulation. Never connect two physical TX outputs together.** Each number below links to the corresponding export.

| Circuit | Before the change | Reuse the old log | Start a new log |
| --- | ---: | ---: | ---: |
| [F1 in v1.9.7](https://github.com/zenghi/Qccom/blob/v1.9.7/assets/circuit/examples.txt#L741-L747), no probes | [2 rows](samples/wiring/en/before.md) | [3 rows](samples/wiring/en/append.md) | [2 rows](samples/wiring/en/fresh.md) |
| [F1 at revision 1c1a70e](https://github.com/zenghi/Qccom/blob/1c1a70e7398c0f1b333c9617a99d0d7b6201bc15/assets/circuit/examples.txt#L775-L782), both probes left in place | [4 rows](samples/wiring/en/probe-before.md) | [6 rows](samples/wiring/en/probe-append.md) | [4 rows](samples/wiring/en/probe-fresh.md) |

Switch from the [reused log with probes](https://qccom-lab.violetgoldfinch1.chatgpt.site/wiring-en#append-probes) to the [fresh one](https://qccom-lab.violetgoldfinch1.chatgpt.site/wiring-en#fresh-probes). Both contain `T1.TXD` because `CH1.TIP` is still connected to it. Only the old log pairs `U1.D1` with `T1.TXD` and `U1.D1` with `CH1.TIP`. A single electrical net can produce several rows. Compare both endpoints of each row. Searching for TXD alone can give a false alarm.

## Reproduce it in QCCOM

1. In **Toolbox**, find **Circuits & wiring**, open **Circuit simulation** and select **F1 · TX wired to TX** from **Examples**. If power is on, select **Power off**. Leave ground and any existing probes in place.
2. Open **Wiring log** on the top bar in v1.9.7. At revision 1c1a70e you can also use the **File** menu. Choose **New log**, enter an unused name and press Enter. Click **From circuit** twice. The second click adds zero rows. Choose **Export Markdown** and **save a copy as `before.md`**. Exporting the same log again uses the same path.
3. Return to the circuit and click the middle of the signal wire to select it. Drag only its adapter end from `T1.TXD` to `T1.RXD`. Check that `U1.D1` now goes only to RXD. If present, keep CH1 on TXD and CH2 on GND.
4. In the original log, choose **From circuit** again. Expect one new row without probes or two with both probes. Tick **Done** only for current connections. Export a copy as `append.md`. The unchecked old rows are still there.
5. Leave the circuit untouched. Create an empty log under another name, generate once and save its export as `fresh.md`. Review any manual entries, notes, photos and physical wiring before handoff. The new log does not inherit the old annotations.

## Find extra pairs offline

Extract the [sample archive](https://qccom-lab.violetgoldfinch1.chatgpt.site/f1-wiring.zip). From its root directory run the [read-only script](samples/wiring/compare_logs.py) with Python 3.8 or later.

```sh
python3 compare_logs.py en/append.md en/fresh.md
python3 compare_logs.py en/probe-append.md en/probe-fresh.md
```

Expect one and two pairs under `Old only` respectively, with zero under `Current only` both times. The script reports duplicates separately. It ignores endpoint order, wire colors, notes and checkmarks. It accepts two unedited local Chinese or English Markdown exports up to 4 MiB each. Probe changes and manual entries can also account for differences. Review them individually. The script leaves both files untouched and cannot verify continuity or voltage compatibility.

We checked the sample construction, wiring, log generation and export logic offline in both revisions. The UI steps come from the source and manual. We did not run the full desktop UI or connect hardware.

[Wiring log implementation](https://github.com/zenghi/Qccom/blob/1c1a70e7398c0f1b333c9617a99d0d7b6201bc15/src/circuitview/wiring.rs#L149-L231) · [Append rule](https://github.com/zenghi/Qccom/blob/1c1a70e7398c0f1b333c9617a99d0d7b6201bc15/src/circuitview/wiring.rs#L447-L457) · [QCCOM circuit guide](https://www.zenghi.com/qccom-guides/lab/en/circuit/)
