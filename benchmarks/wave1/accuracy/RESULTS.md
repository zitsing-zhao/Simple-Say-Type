# Wave 1 Offline Recognition Accuracy Comparison: ITN-on, ITN-off, and Two-Pass Latin Repair

Target: Simple Say Type Windows `0.4.0-alpha.1` (local SenseVoice Small Q8_0 offline evaluation only; no app runtime or `benchmarks/asr/*` changes).
Scoring primitives (`tokens`, `dist`, `rate`, `boot`, `repair`) are loaded directly from [`benchmarks/asr/score.py`](../../asr/score.py) via AST extraction so metrics cannot drift from [`benchmarks/asr/RESULTS.md`](../../asr/RESULTS.md).

## 1. Actual Measured Scores (Existing Local Benchmark Outputs, 136 Scored + 2 Bundled Clips)

All numbers in Section 1 are **actual offline scores** computed on existing local SenseVoice Small Q8_0 outputs (`abl-base.jsonl`, `abl-noitn.jsonl`, and `offline-sv.jsonl`).
- `abl-base` (`ITN-on`) and `abl-noitn` (`ITN-off`) decode the exact same whole-clip audio (+300 ms silence pad, 4 threads, auto language), making them an exact controlled pair.
- `offline-sv` runs the app's production `local_stream::Progress::finish` path (Silero VAD trim + 300 ms pad + `ITN-on`); no `ITN-off` run exists for `offline-sv`, so `offline-sv` is shown as a baseline reference (explaining the `11.1%` vs `9.6%` `read-en` difference in `benchmarks/asr/RESULTS.md`).
- `Guarded repair (post-hoc, same clips)` is a transcript-level reference guard evaluated offline on the same JSONL outputs (not wired into app runtime).

### Per-set token error % (lower is better; 95% bootstrap CI in `summary.json`)

| Set | Clips | Ref tokens | App VAD + ITN-on (`offline-sv`) | ITN-on (`abl-base`) | ITN-off (`abl-noitn`) | Two-pass repair (`close=0.0`) | Two-pass repair (`close=0.5`) | Guarded repair (post-hoc, same clips) |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| `read-en` | 30 | 602 | 11.1 | 9.6 | 10.1 | 9.8 | 9.8 | 9.8 |
| `read-zh` | 30 | 906 | 5.3 | 5.4 | 5.4 | 5.4 | 5.4 | 5.4 |
| `talk-zh` | 15 | 249 | 6.4 | 6.4 | 6.4 | 6.4 | 6.4 | 6.4 |
| `talk-mixed` | 30 | 472 | 11.4 | 11.4 | 9.3 | 9.3 | 9.3 | 9.3 |
| `talk-en` | 15 | 148 | 17.6 | 17.6 | 18.2 | 16.9 | 16.9 | 17.6 |
| `tech-en` | 8 | 98 | 18.4 | 18.4 | 16.3 | 16.3 | 16.3 | 14.3 |
| `tech-mixed` | 8 | 107 | 9.3 | 9.3 | 7.5 | 7.5 | 8.4 | 6.5 |
| **All 7 sets** | **136** | **2582** | **9.26** | **8.95** | **8.56** | **8.40** | **8.44** | **8.33** |
| Clips better / worse / same vs `ITN-on` | 136 | — | 2 / 9 / 125 | 0 / 0 / 136 | 21 / 12 / 103 | 19 / 6 / 111 | 18 / 6 / 112 | 19 / 4 / 113 |

Clips containing at least one Latin letter in `ITN-on`: **93/136** (68.4%).

### Mixed Chinese-English error and embedded Latin-word recall (`talk-mixed` + `tech-mixed`)

| Subset | Clips | Metric | ITN-on | ITN-off | Two-pass (`0.0`) | Two-pass (`0.5`) | Guarded candidate (post-hoc) |
|---|--:|---|--:|--:|--:|--:|--:|
| `talk-mixed` | 30 | Mixed token error % | 11.4 | 9.3 | 9.3 | 9.3 | 9.3 |
| `talk-mixed` | 30 | Embedded Latin words found (of 64) | 40 (62.5%) | 53 (82.8%) | 50 (78.1%) | 50 (78.1%) | 50 (78.1%) |
| `talk-mixed` | 30 | Non-Latin Chinese token error % | 8.33 | 8.58 | 8.33 | 8.33 | 8.33 |
| `tech-mixed` | 8 | Mixed token error % | 9.3 | 7.5 | 7.5 | 8.4 | 6.5 |
| `tech-mixed` | 8 | Embedded Latin words found (of 15) | 7 (46.7%) | 9 (60.0%) | 9 (60.0%) | 8 (53.3%) | 10 (66.7%) |
| `tech-mixed` | 8 | Non-Latin Chinese token error % | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 |
| `all-mixed` | 38 | Mixed token error % | 11.1 | 9.0 | 9.0 | 9.2 | 8.8 |
| `all-mixed` | 38 | Embedded Latin words found (of 79) | 47 (59.5%) | 62 (78.5%) | 59 (74.7%) | 58 (73.4%) | 60 (75.9%) |
| `all-mixed` | 38 | Non-Latin Chinese token error % | 6.80 | 7.00 | 6.80 | 6.80 | 6.80 |

Key mixed-language findings:
- `ITN-on` severely stutters or truncates embedded Latin words inside Chinese sentences (`parentsent`, `opport`, `baskeball`, `majorjor`, `depart`, `ttor`, `exchan`, `dlogg`, `typeypescript`, `ret`, `p request`).
- Two-pass repair (`close=0.0`) cuts mixed error from **11.4% to 9.3%** on `talk-mixed` and **9.3% to 7.5%** on `tech-mixed` (combined 38 mixed clips: **11.05% to 8.98%**), lifting embedded Latin recall from **47/79 (59.5%)** to **59/79 (74.7%)** while keeping non-Latin Chinese character error completely unchanged (**8.33%** on `talk-mixed`, **0.00%** on `tech-mixed`, vs `ITN-off`'s slight degradation to `8.58%` on `talk-mixed`).
- Boundary limitation: when `ITN-off` drops an adjacent Chinese particle (e.g. `majorr了` vs `major` in `talk-mixed/00229`, or `unity面` vs `university 里面` in `talk-mixed/00233`), `SequenceMatcher` merges the Latin word and Chinese character into one opcode and `repair()` skips it.

### Technical term hits (16 synthetic clips, 36 target terms: 21 `tech-en`, 15 `tech-mixed`)

`score.py` evaluates technical terms with squashed case-insensitive matching (`re.sub(r'[^a-z0-9]', '', t.lower())`), which counts `'Web socket'` for `'WebSocket'` and `'A p i'` for `'API'`. Below we report all three strictness tiers:

| Matching tier | Scope | ITN-on | ITN-off | Two-pass (`0.0`) | Two-pass (`0.5`) | Guarded candidate (post-hoc) |
|---|---|--:|--:|--:|--:|--:|
| Squashed case-insensitive (`score.py`) | All | 19/36 | 25/36 | 25/36 | 24/36 | 27/36 |
| Squashed case-insensitive (`score.py`) | `tech-en` | 13/21 | 15/21 | 15/21 | 15/21 | 16/21 |
| Squashed case-insensitive (`score.py`) | `tech-mixed` | 6/15 | 10/15 | 10/15 | 9/15 | 11/15 |
| Word-boundary case-insensitive | All | 16/36 | 19/36 | 19/36 | 18/36 | 22/36 |
| Word-boundary case-insensitive | `tech-en` | 10/21 | 12/21 | 12/21 | 12/21 | 13/21 |
| Word-boundary case-insensitive | `tech-mixed` | 6/15 | 7/15 | 7/15 | 6/15 | 9/15 |
| Exact case + word-boundary (code-ready) | All | 12/36 | 5/36 | 12/36 | 11/36 | 15/36 |
| Exact case + word-boundary (code-ready) | `tech-en` | 9/21 | 3/21 | 10/21 | 10/21 | 11/21 |
| Exact case + word-boundary (code-ready) | `tech-mixed` | 3/15 | 2/15 | 2/15 | 1/15 | 4/15 |

- **Terms gained by `repair(close=0.0)` over `ITN-on` (+8, squashed)**: `TypeScript` (`tech-en/0`), `Rust` (`tech-en/3`), `Whisper` (`tech-en/4`), `pull request` (`tech-mixed/8`), `API` (`tech-mixed/10`), `TypeScript` (`tech-mixed/12`), `Rust` (`tech-mixed/12`), `WebSocket` (`tech-mixed/13`).
- **Terms lost by `repair(close=0.0)` vs `ITN-on` (-2, squashed; net `19 + 8 - 2 = 25/36`)**: `JSON` (`tech-en/2`), `JSON` (`tech-mixed/10`) (`JSON` -> `Jo and` in `tech-en/2`, `JSON` -> `J s n` in `tech-mixed/10`).
- **Additional word/exact-case term regression masked by `score.py` substring matching**: `JSON` (`tech-en/2`), `memo` (`tech-mixed/9`), `JSON` (`tech-mixed/10`) — in `tech-mixed/9`, `memo` becomes `memory`, which still passes `score.py`'s substring check (`'memo' in 'memory'`) but fails word-boundary (`word_ci`) and `exact_case_word` matching.
- **Acronym protection effect**: guarding all-caps acronyms keeps both `JSON` hits while still recovering `AP` -> `API` (`tech-mixed/10`), raising offline candidate hits to **27/36 squashed** and **15/36 exact-case** (only `memo` -> `memory` remains lost). CamelCase terms decoded in lowercase by `ITN-off` (`Typescript`, `Web socket`, `Web assembly`) require client `restoreHotwordSpacing` or AI polish for exact casing.

### English-only regressions (`read-en` 30 + `talk-en` 15 + `tech-en` 8 = 53 clips)

| Metric | ITN-on | ITN-off | Two-pass (`0.0`) | Two-pass (`0.5`) | Guarded candidate (post-hoc) |
|---|--:|--:|--:|--:|--:|
| Combined English token error % (848 ref tokens) | 12.03 | 12.26 | 11.79 | 11.79 | 11.67 |
| English clips better / worse / same vs `ITN-on` | 0 / 0 / 53 | 6 / 7 / 40 | 6 / 4 / 43 | 6 / 4 / 43 | 5 / 2 / 46 |

Every English-only token-error regression under `repair(close=0.0)` (4 clips of 53; +2 more in mixed sets = 6 total worse of 136):
1. `read-en/1038214857203833067`: proper noun `Dunlap` overwritten by `ITN-off` misspelling `Dennlap` (`1 -> 2` errors; `read-en` net `9.63% -> 9.80%`).
2. `read-en/10614481583312370701`: initial word `Alloys` overwritten by `Aloys` (`2 -> 3` errors).
3. `talk-en/00077`: single false-start token `AA` expanded to two tokens `U a` not in `FILLERS` (`1 -> 2` errors).
4. `tech-en/2`: valid acronym `JSON` overwritten by two-word homophone `Jo and` (`3 -> 5` errors; prevented by all-caps acronym guard).
- Non-token-scored surface regressions in `repair(close=0.0)`: **9 clips** across the 136-clip set had clean uppercase acronyms split into spaced letters (`ISM` -> `I s m`, `IT` -> `I t`, `EPC` -> `E p c`, `TH` -> `T h`, `UG` -> `U g`, `JSON` -> `J s n`) because `score.py:tokens()` folds single ASCII letters back together during scoring.

## 2. Explicit Treatment of Punctuation, Numbers, Dates, and Currency Limitations

### Why `benchmarks/asr/score.py` masks formatting defects
- **English (`lang == 'en'`)**: `EnglishTextNormalizer` strips all punctuation, lowercases everything, and canonicalizes number words and digits (`20th` and `twentieth`, `150` and `one fifty`), except when `ITN-off` emits malformed tokens like `twent0th` or fused `151940`.
- **Chinese & mixed (`lang != 'en'`)**: `score.py` strips commas inside numbers, runs `cn2an.transform(s, 'an2cn')` (converting both `2011年8月` / `5元和100元` and `二零一一年八月` / `五元和一百元` to identical Chinese readings), discards all punctuation, lowercases all Latin text, and merges adjacent single ASCII letters.

### Actual surface formatting counts across the 136 scored clips

| Surface check | ITN-on | ITN-off | Two-pass (`0.0`) | Two-pass (`0.5`) | Guarded candidate (post-hoc) |
|---|--:|--:|--:|--:|--:|
| Clips with any punctuation | 136/136 | 1/136 | 136/136 | 136/136 | 136/136 |
| Clips with terminal sentence punctuation | 136/136 | 0/136 | 136/136 | 136/136 | 136/136 |
| English clips with initial capital letter | 52/53 | 0/53 | 52/53 | 52/53 | 52/53 |
| Arabic-digit reference clips outputting Arabic digits | 11/11 | 4/11 | 11/11 | 11/11 | 11/11 |

### Observed limitations by category (measured vs corpus gaps)
- **Punctuation**:
  - *Measured*: `ITN-off` loses terminal punctuation on **136/136 (100%)** clips (only `read-en/10751756685109361684` retains a period inside `u. n`) and loses initial capitalization on **53/53 (100%)** English clips. `ITN-off` therefore cannot be used standalone for raw dictation when AI polish is off or skipped.
  - *Structural edge case (verified via fixture)*: `score.py:repair` excludes punctuation from alignment (`keep`), so a single multi-word Latin `replace` opcode spanning an internal comma/period in `ITN-on` deletes that internal punctuation unless word-aligned.
- **Numbers & ratios**:
  - *Measured*: `Two-pass repair` never replaces digit tokens (`latin()` is false on digits), which protects `ITN-on`'s `20th`, `12`, `200`, `35mm`, `15米`, `403路`, `400只`, `10分钟` from `ITN-off`'s `twent0th` (`read-en/10335587906469246566`) and Chinese number words.
  - *Measured limitation*: because digits are untouched, `Two-pass repair` inherits `ITN-on`'s own number formatting glitches: malformed comma grouping `1,50` for `150` (`read-en/1038214857203833067`), digit-word glue `be3 to2.` for `be 3:2` (`read-en/10344335557154974057`), and Latin-digit glue `scool tube403路` (`read-zh/10112798408996336578`).
  - *Client fallback interaction (verified via code & fixtures)*: if `ITN-off` Chinese text ever reached `client/src/services/textPostProcess.ts` (`convertChineseNumbers`), some structured amounts (`一百元` -> `100元`) convert, while `五元` and `十分钟` stay as spoken, **and digit-by-digit numbers without place-value units (`四零三路`, phone/room codes) intentionally remain Chinese characters**.
- **Dates**:
  - *Measured*: Chinese year-month dates (`2011年8月`, `2017年3月`, `2007年`) format cleanly in `ITN-on` and `Two-pass repair`, except one hybrid digit glitch `自1九66年以来` in untrimmed `abl-base` (`read-zh/10563386955236607431`; VAD-trimmed `offline-sv` output `自1966年以来`). `ITN-off` outputs `二零一一年八月` / `一九六六年`, which client `convertChineseNumbers` **cannot** convert to `2011年8月` / `1966年`. In English (`read-en/10550734868852131138`), `ITN-on` reorders `15 August 1940` to US style `August 15, 1940,` while `ITN-off` fuses day and year into `august 151940`.
  - *Corpus gap (untested)*: numeric slash/ISO dates (`2026-12-28`, `12/28/2026`) and spoken version strings (`0.4.0-alpha.1`) do not appear in `sst-asr-bench`.
- **Currency**:
  - *Measured*: only **1 clip** in the 136-clip set contains currency (`read-zh/1055783299672050865`: `5 元和 100 元`, formatted as `5元和100元` by `ITN-on`/repair vs `五元和一百元` by `ITN-off`).
  - *Corpus gap (untested)*: prefix currency symbols and decimal amounts (`$19.99`, `¥3,500.50`, `€50`, `USD 200`) have **zero audio coverage** in `sst-asr-bench` and remain untested hypotheses.

## 3. Regression Fixtures and Fallback Quality Summary

- Deterministic regression fixtures (`fixtures/regression_cases.json`): **18/18 passed** across categories `{"mixed_zh_en": 4, "tech_terms": 4, "english_only_regressions": 2, "punctuation_numbers_dates_currency": 4, "fallback_quality": 4}`.
- Verified fallback quality behaviors:
  - **Pass 2 empty / aborted / CJK language drift**: `score.py:repair` safely returns Pass 1 `ITN-on` verbatim.
  - **Pass 2 severe Latin truncation (`plain = 'uh'` on a full English sentence)**: **actual defect in `score.py:repair(close=0.0)`** — `all(map(latin, x+y))` holds and collapses the entire sentence to `'Uh.'`; `close >= 0.5` or a global token-ratio fallback guard prevents this collapse.
  - **App Dictate vs Voice Edit fallback boundary** (covered by `client/src/services/__tests__/offlineAsrFallbackQuality.test.ts` for integration run): raw/failed/timed-out/implausible AI polish falls back to locally vocabulary-corrected transcript in Dictate mode, while Voice Edit (`selectedText` present) falls back to the original selection (safe no-op).

## 4. Actual Scores vs Untested Hypotheses (What to Verify at Integration)

| Claim / Question | Status | Evidence / Integration Verification Needed |
|---|---|---|
| Mixed ZH-EN error drops `11.4% -> 9.3%` (`talk-mixed`) and `9.3% -> 7.5%` (`tech-mixed`) with two-pass repair | **Measured actual score** | Verified on `sst-asr-bench` (`30 + 8` clips). Rule was chosen and scored on the same 136 clips; needs a held-out mixed dictation check at integration. |
| Tech term squashed hits rise `19/36 -> 25/36` (`27/36` with acronym guard) | **Measured actual score** | Verified on 16 synthetic SAPI clips; human-voice technical dictation remains untested. |
| Guarded candidate: `8.33%` token error on all 136 clips, `27/36` squashed and `15/36` exact-case term hits | **Post-hoc tuned, not held out** | The guard rules were tuned after seeing these clips and scored on the same clips. Treat the numbers as optimistic until checked on unseen dictation. |
| Acronym guard prevents `JSON -> Jo and / J s n` and `IT -> I t` splits without losing `AP -> API` | **Measured offline transcript simulation** | Verified on `sst-asr-bench` JSONL outputs and `regression_cases.json`; not yet implemented in Rust/TS runtime. |
| Live key-to-final latency impact of conditional second pass (~0.4 s for 5-10 s audio, triggered on 93/136 clips with `[A-Za-z]`) | **Untested hypothesis** | Not measured in `live*-sv.jsonl`; must be benchmarked on idle PC after Wave 1 runtime integration, including cancellation (`Esc`) during Pass 2. |
| Two-pass repair on VAD-trimmed chunks (`Progress::finish`) vs whole-clip `ablate` | **Untested hypothesis** | `abl-noitn.jsonl` ran without Silero VAD trimming; verify at integration that Pass 1 and Pass 2 run on identical VAD-trimmed chunk slices so chunk boundaries align. |
| Prefix currency (`$19.99`, `¥3,500.50`), ISO dates (`2026-12-28`), semantic versions (`0.4.0-alpha.1`) | **Untested hypothesis** | Zero audio clips in `sst-asr-bench`; add short recorded/TTS smoke clips at integration. |
