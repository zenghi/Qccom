# Why does QCCOM flag two CSV rows when no readings changed?

[简体中文](../csv-keys.zh-CN.md) · [Switch the key column](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys-en#bus) · [Download three CSV files and a Python checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys.zip)

T1 reads 100 mV in both files. Why does its row show `+100`? Look at the sensor paired with T1 on the right. Both files put the bus name first, and two sensors on the same bus traded places.

These four fictional readings use three columns for bus, sensor ID and millivolts. You can compare the files without a board.

## Swap two rows, then switch the key

1. Press `Ctrl+Shift+M` to open **Compare**. Select [before.csv](samples/csv-keys/before.csv) on the left and [reordered.csv](samples/csv-keys/reordered.csv) on the right. Choose **Table**.
2. Leave **Key column** at `bus`, **Differences only** on and **Sort by change** off. The first I2C1 row on the left is T1. The first on the right is T2. Duplicate keys match in order of occurrence, giving `200 − 100 = +100` for the first pair and `100 − 200 = −100` for the second.
3. Switch the key to [sensor](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys-en#sensor). QCCOM now says **Both tables are identical**. [Turn off Differences only](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys-en#all) to inspect all four pairs.
4. Keep the same left file and put [changed.csv](samples/csv-keys/changed.csv) on the right. This time T2 also went from 200 to 201. Try [bus](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys-en#plus) and then [sensor](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys-en#fixed).

| Right file | Key | Different rows | Visible row deltas | Top total |
| --- | --- | ---: | --- | --- |
| Swap only | bus | 2 | +100, −100 | Hidden |
| Swap only | sensor | 0 | None | Hidden |
| Swap and add 1 mV to T2 | bus | 2 | +101, −100 | Δ mV +1 |
| Swap and add 1 mV to T2 | sensor | 1 | +1 | Δ mV +1 |

**The same total can hide a pairing error.** When each reading appears in exactly one pair, the sum of the deltas always equals the right total minus the left total. Here, each `sensor` ID occurs once per file and identifies the same sensor across both files. If your log samples the same device repeatedly, distinguish the samples by time or sequence number too.

There are 24 ways to order the four rows. With readings unchanged and `bus` as the key, 12 orders flag two rows, six flag four and six flag none. With `sensor` as the key, all 24 orders give zero differences.

## Check the copied CSV

Choose **Copy differences (CSV)** in the final case. The header and the single changed record should look like this.

```csv
status,bus (L),bus (R),sensor (L),sensor (R),mV (L),mV (R)
changed,I2C1,I2C1,T2,T2,200,201
```

Turning off **Differences only** restores unchanged rows on screen. The copy still contains only the differences and their original left and right values. It omits the Δ column. If all rows match, the copy contains just the header.

- **The same ID appears under Left only and Right only.** Check for spaces at the edges of the key. A trailing space after `T2` on one side is enough to split the pair.
- **Different row, blank delta.** With `sensor` as the key, change `200` to `0200`. The cell text changes but the numeric difference is zero. QCCOM leaves zero row deltas blank and hides a zero total.
- **The reading itself is the key.** Select `mV` in QCCOM with `changed.csv` on the right. The counts become **Different 0**, **Left only 1** and **Right only 1**. Keys 200 and 201 no longer match.

## Reproduce the comparison offline

Extract the download and run these commands from its folder with Python 3.8 or later. On Windows, substitute `py -3` for `python3`.

```sh
python3 check_keys.py --check
python3 check_keys.py --key bus
python3 check_keys.py --key sensor
python3 check_keys.py --right changed.csv --key sensor --diff
```

The [standard-library checker](samples/csv-keys/check_keys.py) verifies [240 cases](samples/csv-keys/results.tsv) covering 24 permutations, five sets of readings and two keys. It accepts UTF-8 comma-separated files with the exact header `bus,sensor,mV` and integer readings. Each key must occur equally often on both sides. The checker rejects unequal counts.

The checks covered [duplicate keys](../../src/compare/table.rs#L174-L214), [deltas and sorting](../../src/compareview/table.rs#L72-L93) and [CSV output](../../src/compareview/table.rs#L273-L302) using source extracts and a headless panel in English and Chinese. The full release binaries were not run. For a line-by-line comparison of configuration files, see the [configuration example on zenghi.com](https://www.zenghi.com/qccom-guides/engineering/en/compare/#example).
