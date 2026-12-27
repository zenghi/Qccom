# Why does QCCOM export the same 17 bytes with a zero S7 entry address?

[简体中文](../srec-split.zh-CN.md) · English

Place a split just past the final byte and QCCOM writes one S-Record file. Its first four lines match the original, but the last line changes. **To keep the entry address in this example, clear Split at and use Save… in a new folder.**

[Compare a split after the last byte](https://qccom-lab.violetgoldfinch1.chatgpt.site/srec-en#cut-17) · [Isolate the last byte](https://qccom-lab.violetgoldfinch1.chatgpt.site/srec-en#cut-16) · [Offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/srec.zip)

## Reproduce it in empty folders

1. Download the raw [sample.srec](samples/srec/sample.srec) and keep its name. The 17 data bytes run from hexadecimal `00` to `10`. This is a synthetic text fixture. **Do not flash it.**
2. Press `Ctrl+Shift+B`. Under **Firmware & chips**, open **Firmware convert / merge**. Select **Add files…** and add only this sample. Leave **Address offset** blank or enter `0`.
3. Under **Output**, select **S-Record**. Enable **Fill gaps** with `FF`, clear both **Range only** fields and set **Pad end to** to **None**.
4. Clear **Split at** and choose **Save…**. Then try each of the three split values below with **Split and save to folder…**. Use a separate empty folder for each run and keep the suggested names to avoid overwriting the source or another result.

| Split at | Output files | Data per file | S7 address |
| --- | --- | --- | --- |
| Empty | `sample.srec` | 17 bytes | `08001004` |
| `0x08001011` | `sample_00000000.srec` | 17 bytes | `00000000` |
| `0x08001010` | `sample_00000000.srec` and `sample_08001010.srec` | 16 bytes and 1 byte | `00000000` in both |
| `08001010` | `sample_007A15F2.srec` | 17 bytes | `00000000` |

## Which address should you read?

- **Read S7 for the entry address.** A normal save passes the original entry to the writer. The last line reads `S70508001004DE`. With a valid split, QCCOM passes no entry for each part, so the writer uses zero and emits `S70500000000FA`. This also applies if only one interval contains data.
- **Read S3 for the data address.** The first S3 starts at `08001000`. The last byte, `10`, sits at `08001010`. A byte at the split goes into the second file. S5 counts S3 records. The source has two, and isolating the last byte leaves one per file.
- **Read the filename suffix for the interval’s lower bound.** The first interval starts at zero, so `sample_00000000.srec` can still hold data starting at `08001000`. [Omit 0x](https://qccom-lab.violetgoldfinch1.chatgpt.site/srec-en#bare) and the digits `08001010` parse as decimal `8001010`, or `0x007A15F2`. This falls before the data, leaving the first interval empty.

The output panel shows `17 B` and CRC32 `2C183A19` in all four cases. Both describe the data before splitting. Open the file and check S7 to verify the entry address.

## Check your own exports

Keep [check_srec.py](samples/srec/check_srec.py), [results.tsv](samples/srec/results.tsv) and the original `sample.srec` together. Use Python 3.9 or later. On Windows you can use `py -3` in place of `python3`.

```sh
python3 check_srec.py --check
python3 check_srec.py --mode cut-16 --folder out16
```

The first command checks the sample and all 36 reference rows across 20 settings. In the second command, replace `out16` with the folder for `0x08001010`. The script reads the expected files and checks line lengths, checksums, S3 data and addresses, S5 counts and S7 addresses. It ignores other files. In `cut-N`, N is the decimal byte offset from `0x08001000`, from 0 through 17. Use `save` for an empty field and `bare` for the digits-only example. The checker is specific to this fixture.

Tests ran the QCCOM merge, post-processing and export functions. Headless egui tests simulated clicks and keystrokes in both languages. The panel read and wrote real files with paths supplied by substitute file dialogs. No desktop package or hardware was used.

[Number parsing](../../src/toolbox/fw.rs#L87-L110) · [Save paths](../../src/app/toolbox3.rs#L461-L499) · [S-Record writer and split](../../src/toolbox/fw.rs#L314-L358) · [BIN overlays](46-firmware-overlay.md) · [Official guides](https://www.zenghi.com/qccom-guides/en/)
