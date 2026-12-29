# Simple Say Type 0.4.0-alpha.3 (Windows, CPU)

## Lighter live captions on long dictations with SenseVoice

Once a recording reaches 12 seconds, SenseVoice live captions re-read less of the earlier audio: they cut at short pauses sooner, and a pause replaces the pieced-together caption with one whole reading without an extra pass first.

In a comparison on 40 clips of public and synthetic audio (CPU, 4 threads) against 0.4.0-alpha.2.1:

- CPU time per second of audio: 17.9% lower overall, 23.5% lower on the six clips of 30–120 seconds. The target for long clips was 30%, so it was not met.
- Time from the ASR finish request to the final recognition result, 95th percentile: 539 ms before, 376 ms now. This is not measured from the end of speech, and does not include pasting into a desktop app.
- Final text: the same on all 40 clips.
- Time to the first caption: essentially unchanged (median 554 ms before, 559 ms now).

These are measurements of the recognition engine alone, not of the desktop app or a real microphone, so they promise nothing about either. A simulated 30 ms microphone feed was checked on only two clips.

Everything else is as in 0.4.0-alpha.2.1. Other models, the default settings, microphone capture and AI polish are unchanged.
