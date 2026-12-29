# Simple Say Type 0.4.0-alpha.4 (Windows, CPU)

## Low-memory mode (experimental, off by default)

Turn it on under General and start the app again. Recording, the overlay and text insertion then run without the browser component, which is loaded only while Settings is open. Dictate and Voice Edit work the same way. Turning it off brings back the usual recorder with its settings unchanged.

If a saved setting needs the usual recorder, the app keeps using it and says why under General: history, keeping recordings, context-aware writing, muting other sounds while recording, the translate and ask shortcuts, or speech recognition that does not run on this PC.

What looks different: simpler animations, a caption area that is always three lines high, long results cut off with "…" on the result card (Copy still copies all of it), and no tip about holding the key.

## Speech model unloads after 10 minutes without use

It loads again when you start the next dictation, while you are already speaking. That takes about half a second. Change it under General: keep loaded, 10, 30 or 60 minutes. A choice you saved earlier is kept.

## Less memory after a dictation

The speech engine kept 180 to 240 MB of working memory after a recording shorter than 6 seconds. It now frees it every time, in both modes.

## Measurements

Private memory of the app and its browser processes, one sample each, on one PC with a recorded clip instead of a microphone:

| | 0.4.0-alpha.3 | Usual mode now | Low-memory mode |
|---|---:|---:|---:|
| Waiting, model loaded, before first use | 476 MiB | 479 MiB | 250 MiB |
| While recording | 710 MiB | 715 MiB | 448 MiB |
| 30 seconds after a short dictation | 709 MiB | 512 MiB | 256 MiB |
| Waiting, model unloaded | 268 MiB | 266 MiB | 11 MiB |

- Text: the same in both modes on the 36 clips compared.
- Time from stopping to the text in the window: no meaningful difference between the modes (median difference 9 ms on those clips).

The 0.4.0-alpha.3 column was measured with a test build of its recorder just before the memory change. Not measured: a real microphone and other PCs.
