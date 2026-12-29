# Cloud speech recognition: Groq Whisper, 2026-12-29

Question: should dictation send audio to Groq instead of recognising it on the PC? **Not on these results.**

`groq.py` sends public or synthetic benchmark clips one at a time and records text and wait; `score.py` scores them with
the metric of `benchmarks/asr/score.py` next to the Wave 3 local results. Prompt as in `asr_groq.rs`, language detected.

| Error % (clips) | SenseVoice | Fun-ASR Nano | Parakeet EN | Whisper v3 turbo | Whisper v3 |
|---|--:|--:|--:|--:|--:|
| English, read, conversation, terms (37) | 14.7 | 10.6 | 12.1 | 13.2 | 13.9 |
| Chinese with English words (28) | 11.6 | 6.8 | - | 14.6 | 16.3 |
| All (65) | 13.3 | 9.0 | - | 13.8 | 14.9 |
| Technical terms right, of 36 | 19 | 31 | English only | 33 | 31 |

- The 95% intervals of SenseVoice and Whisper overlap in every row.
- English conversation (15 clips) without the bilingual prompt and with `language=en`: turbo 26.4 -> 21.6, v3 29.1 -> 20.3
  (SenseVoice 17.6). Much of what is left is Whisper dropping repeats or correcting grammar, and mistakes in the reference.
- In mixed speech Whisper sometimes translates or invents: "play basketball" became "为啥玩游戏", "history老师" "历史学生".
- Upload to answer, kept-open connection, 59 clips: turbo 757 / 1394 ms, v3 600 / 1176 ms (p50 / p95). Clips of
  40-44 s took 2.2-3.8 s and of 101 s 5.0-20.4 s. Free plan, one evening, one location in Europe.
- Free plan limits seen in the answers: 100 requests a day per model and account, also for the polish model.

Not covered: pure Chinese, a real microphone, the paid plan, the user's own voice.

## Ten models through OpenRouter, same evening

`openrouter.py`, 50 clips per model: 48 scored short clips and two of about 40 s for speed. The total price was about $0.13.
Error % with English / mixed / all 48; wait in ms for clips under 20 s without retries (p50 / p95); the two 40 s clips; price from
the answers.

| Model | English | Mixed | All (95%) | Terms of 36 | Wait | 40 s clips | $/h |
|---|--:|--:|--:|--:|--:|--:|--:|
| qwen-audio-3.1-asr-flash | 6.9 | 4.5 | 5.8 (2.9-8.9) | 34 | 1232 / 2387 | 4.9, 4.5 s | 0.011 |
| mai-transcribe-2.5 | 8.5 | 4.9 | 6.8 (4.0-9.9) | 35 | 995 / 1648 | 3.8, 5.7 s | 0.107 |
| scribe-v3 | 8.5 | 5.2 | 7.0 (4.1-10.3) | 34 | 972 / - | 3.2, 3.1 s | 0.200 |
| voxtral-mini-transcribe-3-1 | 8.3 | 5.5 | 7.0 (4.4-9.8) | 33 | 720 / 1260 | 2.2, 2.2 s | 0.195 |
| gpt-transcribe | 9.1 | 6.5 | 7.9 (5.2-11.0) | 33 | 926 / 1178 | 4.4, 4.1 s | 0.289 |
| cohere transcribe-2 | 9.1 | 7.1 | 8.2 (5.4-11.2) | 33 | 946 / 1274 | 3.4, 6.2 s | 0.090 |
| grok-stt-2.0 | 9.6 | 7.1 | 8.5 (5.6-11.8) | 34 | 1113 / 2251 | 5.1, 11.9 s | 0.100 |
| gemini-3.5-transcribe | 8.5 | 10.0 | 9.2 (5.9-12.8) | 34 | 984 / 1469 | 2.3, 2.3 s | 0.288 |
| whisper-large-v3-turbo | 19.8 | 13.3 | 16.8 (10.9-23.5) | 34 | 1325 / 3644 | 9.3, 5.7 s | 0.026 |
| nemotron-3.5-transcribe | 11.0 | 35.6 | 22.3 (13.4-32.8) | 32 | 769 / 1242 | 2.5, 3.0 s | 0.077 |
| SenseVoice, on the PC | 13.2 | 10.7 | 12.1 (9.0-15.4) | 19 | | | |
| Fun-ASR Nano, on the PC | 8.8 | 6.8 | 7.9 (5.2-10.8) | 31 | | | |

The first eight overlap: 48 clips do not separate them. These waits include OpenRouter (Whisper turbo took 757 ms straight from
Groq). Two models ran at a time. Whisper returned nothing for one clip.

## Qwen Audio 3.1, audio sent while speaking

`qwen_stream.py`, the same 50 clips at speaking speed, QwenCloud Singapore from Europe, four at a time, one evening. `ms` runs
from the last audio frame to the end of the answer; the app's 150 ms tail and the insertion come on top. One run each.

| Model | English | Mixed | All (95%) | Terms of 36 | Wait p50 / p95 / max | 40 s clips | $/h |
|---|--:|--:|--:|--:|--:|--:|--:|
| 3.1-asr-flash-streaming | 7.2 | 3.9 | 5.7 (3.1-8.4) | 35 | 548 / 872 / 1031 | 290, 271 | 0.046 |
| 3.1-asr-flash-message | 7.2 | 4.9 | 6.1 (3.1-9.3) | 34 | 443 / 779 / 845 | 239, 209 | 0.039 |
| the same, `disfluency_removal_enabled` | 9.6 | 9.4 | 9.5 (5.8-13.6) | 34 | 490 / 774 / 800 | 202, 246 | 0.039 |

- The last row's extra "errors" include fillers and repeats it removes on purpose; the references keep them.
- **Do not set `vad_model: near_meeting_16k`.** It lost most of the text of 3 of 8 read clips and all of a fourth; with the
  default the same clips came back whole.
- Opening the connection took about 1.1 s; the audio of that second was kept and sent, and no text was lost.
- Frankfurt answers in about 100 ms (Singapore 200) but has no speech model ("Model not exist"). `qwen3.8-flash` polished four
  short texts there in 862 ms (p50 of 11).
