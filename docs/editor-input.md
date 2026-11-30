# Native editor input to presentation

On November 30, 2026, the OpenCode Rune reference and Code: One each accepted 42 scripted, single-character edits per workload in native release windows on an Apple M5 Pro with macOS 26.7.3. Both windows measured 1120 × 790 points. Rune reported 120 Hz and a 2× display scale. Each window opened an isolated Rust file containing 1,048,567 bytes and 28,340 lines. The ASCII and Unicode tests inserted `W` and `λ` at the start of the first line. The third test inserted `W` at the start of an 8,192-column line. All 252 edits were independently verified by comparing the complete saved files against the expected UTF-8 bytes.

| Workload | Timed samples, reference / Code: One | Reference median (ms) | Code: One median (ms) | Reference p95 (ms) | Code: One p95 (ms) | p95 reduction |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ASCII | 41 / 33 | 31.97 | 29.30 | 37.32 | 38.61 | -3.5% |
| Unicode | 41 / 37 | 32.71 | 29.21 | 36.38 | 33.58 | +7.7% |
| 8192-column | 42 / 38 | 51.68 | 30.20 | 59.17 | 45.41 | +23.3% |

The 20% p95 reduction target was reached for the long-line workload. The two short-line workloads still have an open performance target. On short ASCII lines, Code: One’s median dispatch-to-submission time was 8.47 ms, followed by 21.96 ms median from submission to Metal presentation. For Unicode the corresponding medians were 7.24 ms and 21.39 ms. The reference’s corresponding submission-to-presentation medians were 20.92 ms and 21.49 ms. Each stage was summarized independently. The CPU profile identified a fix for long lines specifically. An application-level CPU hotspot for short lines remains unverified.

## Editor change

A process sample on the long line identified paragraph layout and line breaking as the busiest application work. The editor used the longest line to set the input's wrap width, so growing that line could invalidate the layout of every other paragraph. Code: One now reserves horizontal space in 32-column increments for lines longer than 256 columns in large files. This permits up to 31 extra columns of horizontal scrolling. File contents, caret offsets, tab widths and save behavior use the original text.

Two alternating, same-build comparisons isolated that change. Each variant received 48 edits. The original width policy measured 44.18 ms median and 49.50 ms p95 (42 timed samples). The reserved width measured 28.45 ms median and 38.84 ms p95 (41 timed samples). A separate trial of two Metal drawables produced comparable or slightly higher p95 values, so the app keeps Rune’s default frame latency.

## Measurement and limits

Rune replayed each edit on its native event loop using `--native --window-script`. A mark immediately before the character records actual dispatch time on the same first-frame clock as `--trace`. For each accepted sample the analyzer subtracts dispatch from Metal's `CAMetalDrawable.presentedTime` for the first subsequently submitted drawable that reached the display. Dispatch markers round to the nearest millisecond. Samples with a submission within 0.5 ms of the mark are labeled ambiguous and excluded from the summaries. Every mark remains in the CSV. Percentiles use nearest rank.

This measures native scripted dispatch to the next displayed application frame. Keyboard hardware, OS key delivery, and physical panel scan-out are outside the measurement. The direct comparisons alternate which app runs first across workloads, and the more tightly controlled width comparison reverses order on its second pass. These workstation results cover the specified file and macOS display configuration.

The reference release binary’s SHA-256 starts with `578a1032fc9519cb`. Code: One used checkout `d484435` with the viewport change from `cd88a83` and a diagnostic startup hook that opens only the disposable benchmark folder. The hook runs before timing. The measured build’s SHA-256 starts with `99bccb7c2cc93c75`. Editor input, rendering and save use the regular app path.

The individual observations are in [native-editor-input.csv](measurements/native-editor-input.csv). To analyze another run, place its native trace in `trace.jsonl`, its replay output in `window.log`, and run [analyze-editor-present.py](../scripts/analyze-editor-present.py) with one or more `LABEL=DIRECTORY` arguments.

## Short-line CPU follow-up

On the same Apple M5 Pro, a 1 ms process sample of the release editor during ASCII typing included the line-index rebuild below the input-change callback. Each edit split the entire document into lines and searched every line separately for tabs. Commit `494d605` scans newline and tab bytes together with `memchr2_iter` and keeps the same line starts and tab-expanded width.

The table compares release builds of `caf9c8c` and the single-pass change. Times are milliseconds per accepted edit.

| 1 MiB workload | Median dirty-state/index update, before → after | Median edit through field construction, before → after | p95 edit through field construction, before → after |
| --- | ---: | ---: | ---: |
| ASCII | 0.291 → 0.185 | 0.451 → 0.354 | 0.729 → 0.557 |
| Unicode | 0.288 → 0.171 | 0.433 → 0.316 | 0.490 → 0.363 |
| ASCII with tabs | 0.375 → 0.315 | 0.524 → 0.469 | 0.576 → 0.604 |

The matched release binaries ran in A/B/B/A order. Each run opened three fresh copies of the 28,340-line fixture and inserted 60 characters in each. The first three edits per copy warmed caches, leaving 342 reported samples per variant per workload. The tabbed fixture replaced the space after `let` with a tab, preserving the byte count. Timers covered editing, the change callback, visible syntax spans and construction of the Rune input field. Each round verified the complete edited document and grouped undo back to the original. The tab-heavy p95 rose by 0.028 ms despite the lower median.

A second experiment replayed the complete editor with the private backend and verified all 336 saved edits. Rune drew 1120 × 790 point offscreen frames at 2× scale on a 60 Hz virtual clock. In two counterbalanced pairs, the p95 CPU duration of the frame containing the edit changed from 10.110 to 9.827 ms for ASCII and from 9.996 to 6.012 ms for Unicode (84 edits per cell). Frame measurements varied between runs, and they include layout, drawing and competing desktop activity.

The reference release also saved 42 ASCII and 42 Unicode edits in the offscreen harness. Its single-pass frame CPU p95 was 9.113 ms for ASCII and 6.516 ms for Unicode. Across these runs the candidate was slower than the reference on ASCII and faster on Unicode.

The native presentation retry found the macOS session locked. The 120 Hz candidate window submitted one frame with zero Metal presentation timestamps. The short-line presentation gate and the physical keyboard-to-display gate remain open. [Per-pass results](measurements/short-line-editor-cpu.csv)
