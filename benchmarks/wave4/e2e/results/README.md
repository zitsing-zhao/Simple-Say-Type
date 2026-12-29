# Live results, 2026-12-29

Intel Core Ultra 9 185H, isolated E2E build, WAV microphone, local AI mock. `run1` stopped at trial 50 and
`parity1` at trial 73 because a person touched the PC; nothing was repeated silently.

- `run1.csv`: latency, 10 runs per mode and style, and the first failure cases. The target window answered
  messages slowly in this run, which adds about 60 ms from key to microphone in both modes. `cancel`
  failed in both modes for the same reason and passed in `rest1`.
- `rest1.csv`: the remaining cases and the resource samples. `edit` native is marked failed only because an
  EDIT control reports a replaced selection as two changes; the text hash is that of `hello EDITED again`.
  `edit` and `selection-moved` cannot run in classic mode here: it records Voice Edit through the browser,
  which the harness blocks. Both rules are now in the harness.
- `parity1.csv`: 36 of 40 clips in Raw, all texts identical. Native was faster from stop to text on 20 of
  36 clips, median difference -9 ms. The slow tail depends on where the stop falls in a caption pass.

- `last2.csv` (classic, then stopped by a touch) and `last3.csv` (native): the resource samples again and
  both Voice Edit cases, after `shrink_idle_session` ran after every dictation.

The resource samples in `rest1` were taken before that change. It frees 181 MiB after 0.9 s of audio and
243 MiB after 20 s, in 1 to 4 ms, with the same time for the next decode (62 ms).

| Private MiB, process tree | Classic, before | Classic, now | Native, now |
|---|---:|---:|---:|
| Idle, model loaded, before first use | 476 | 479 | 250 |
| Recording | 710 | 715 | 448 |
| 30 s after a dictation | 709 | 512 | 256 |
| Model unloaded | 268 | 266 | 11 |

One sample each. Model reload from the key press: 426 to 477 ms with a warm file cache. Reading the model
file without the cache takes 93 ms more. Not run: the last four parity clips (`long-mid`, `long`), a real
microphone, physical Esc and Ctrl, clicks on the result card.
