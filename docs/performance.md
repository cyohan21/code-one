# Performance baseline

Reference hardware is an Apple M5 Pro, 24 GiB RAM, arm64 macOS 26.7.3. Compare release builds with the same display settings, clean disposable profiles, power mode, data and cache state. Alternate variants and collect at least 30 observations before making a p95 comparison.

Measure warm launch to input-ready separately from the first presented frame and restored content. Measure a single-character edit to presentation and conflict-safe save on the 1,048,567-byte, 28,340-line Rust reference document. Alternate with a long line and a Unicode edit. Record two resource totals for a heavy chat profile (4,800 sessions and a 10,000-message conversation): steady frontend plus backend resident memory, and CPU/wakeups after the app becomes idle.

Earlier debug observations on the reference were roughly 53 ms from click release until the editor field appeared and 7.45 ms p95 frame CPU for open/edit/save. The development preview contained 117,687,934 bytes of WASM. These are distinct from release latency and compressed download size.

A release sample on this machine captured 31 launches of the reference with the Code One preview profile and a 250 ms scheduled quit. The first run is excluded. These measurements used a disposable profile while development work was active. The paired measurement below uses a common time origin.

| Milestone | Warm samples | Median | p95 |
| --- | ---: | ---: | ---: |
| frame.first.presented | 30 | 89.90 ms | 104.82 ms |
| input.ready | 30 | 131.82 ms | 146.72 ms |
| content.live | 30 | 89.94 ms | 104.85 ms |

## Paired warm launch

On November 30, 2026, the Apple silicon Mac ran 31 alternating pairs of native release launches in private profiles, with the first pair discarded. Both variants used their native window and Rune presentation and event-loop marks. Times below start at entry to main. The rebuilt backend was already running. This measures a warm desktop launch, including rendering. Cold backend startup, a restored file and time to first model reply are separate workloads.

| Milestone | Reference median / p95 | Rebuild median / p95 |
| --- | --- | --- |
| First frame presented | 79.41 / 94.21 ms | 71.71 / 78.70 ms |
| Input ready | 123.16 / 138.21 ms | 109.97 / 118.42 ms |
| Backend handshake | — | 40.61 / 45.96 ms |

The warm input p95 improved by 14.3%. The proposed 20% gate remains open. Two earlier benchmark attempts stopped when a launch did not produce a complete trace within the harness deadline. Neither contributed samples to this pair. The benchmark frontend now emits partial traces for diagnosis.

The packaged revision (`c741f73`) starts the authenticated workspace load during native window creation. Its final 30 alternating warm pairs measured input-ready p95 of **218.28 ms for the reference and 183.82 ms for Code: One**, a 15.8% reduction. Median input-ready times were 148.24 and 127.39 ms. First presented frame p95 was 164.66 and 134.71 ms respectively. The rebuilt frontend connected to its warm backend at 0.53 ms median. Absolute launch times varied across runs on this workstation.

A separate debug-backend fixture loaded 4,800 sessions and 10,001 messages in one conversation. Opening the latest 60 messages took 1.15 ms at p95 for 30 warm authenticated loopback requests. The test paged backward and forward and matched the records exactly. This measures backend response time. UI frame timing is a separate measurement.

## Editing and browser delivery

A release frontend with Rune's input-replay tooling opened a 1,048,576-byte Rust file with 28,340 lines, moved to the end, typed nine bytes, and saved. Independent disk reads confirmed all 1,048,585 bytes. The colored text remained visible at the bottom. The 306 post-first frames took 2.06 ms median, 4.12 ms p95 and 8.54 ms p99 of frame CPU. The slowest was 12.91 ms. Paired native replay and Metal presentation measurements now cover ASCII, Unicode and long-line edits. See [native editor input to presentation](editor-input.md).

The packaged browser build at `c741f73` contains an 11,116,184-byte WASM module, 4,376,133 bytes with gzip. The loopback service can deliver the compressed asset. The earlier 117,687,934-byte reference measurement was a development build.

## Repeatability and idle load

Two later 30-pair warm samples measured input-ready p95 of 126.87 ms versus 103.81 ms (18.2% faster) and 118.49 ms versus 104.20 ms (12.1% faster), reference then rebuild. All three samples favor the rebuild. The reduction varied with the run and remained below the 20% target.

On a disposable profile of 4,800 sessions and a restored 10,000-message conversation, a synthetic backlog of 4,800 pending text-log exports delayed standalone backend startup by 705 ms. Moving recovery after service initialization brought that observation to 7 ms. The test counted all 4,800 recovered files. Steady RSS at the end of a ten-second idle observation was 15.1 MiB for the backend and 96.7 MiB for the frontend. Neither accumulated enough CPU during that interval to register at the host process timer's 0.01-second resolution. These macOS measurements used a disabled provider adapter. See the matched profile comparison below.

## Matched idle and chat workloads

On November 30, the reference service and rebuilt service each loaded 4,800 synthetic sessions and the same 10,000 user messages into a private profile. The native frontends selected the same conversation. In one 15-second observation after six seconds of settling, macOS reported the following per-process RSS and interrupt wakeups. The kernel reported zero package-idle wakeups for all four processes. These observations preceded the final cross-client polling changes.

| Process | Reference RSS | Rebuild RSS | Reference interrupt wakeups | Rebuild interrupt wakeups |
| --- | ---: | ---: | ---: | ---: |
| Backend | 400.8 MiB | 9.9 MiB | 239 | 2 |
| Frontend | 158.3 MiB | 89.4 MiB | 22 | 22 |

The same idle workload on the earlier packaged macOS build measured 747.5 MiB backend and 193.8 MiB frontend for the reference, against 17.4 MiB backend and 107.0 MiB frontend for Code: One. That is **941.3 MiB versus 124.4 MiB combined** in this observation. Interrupt wakeups were 217 and 22 for the reference, and 1 and 176 for the rebuild. The rebuilt frontend woke more often in this run. Combined counts were 239 and 177, with zero package-idle wakeups for every process. These are individual 15-second observations on a shared workstation.

A separate 10,000-message chat mixed Markdown, Rust code blocks and plain user questions. Rendering the entire 60-message page while typing cost 3.18 ms p95 of frame CPU. Rendering only the rows around the viewport reduced the same replay to 0.94 ms p95. All 198 measured frames after startup completed below 16.67 ms. Paging backward and forward preserved the unsent draft and the expected message boundary.

## Matched package at `8cfacbf`

Across 30 alternating measured launches of the two packaged native apps, input-ready p95 was 134.759 ms for the reference and 112.239 ms for the rebuild (16.7% faster). First frame p95 was 109.175 ms and 88.687 ms (18.8% faster). The target is a 20% reduction. Input-ready medians were 106.4 and 94.9 ms. The optimized browser module was 14,111,554 bytes, or 5,480,453 bytes with gzip.

On the same matched idle workload described above, the reference backend and frontend used 720.7 and 187.7 MiB. The rebuilt processes used 19.0 and 102.8 MiB. The combined totals were 908.4 and 121.8 MiB. The 15-second sample recorded 259 combined interrupt wakeups for the reference and 74 for the rebuild, with zero and one package-idle wakeups respectively.

The package at `1dbeb46`, which includes image attachments and configurable shortcuts, measured 150.069 ms reference versus 131.912 ms rebuilt input-ready p95 over 30 matched launches (12.1% lower). First frame p95 was 100.902 versus 84.055 ms (16.7% lower). The packaged WebAssembly was 14,230,162 bytes or 5,526,883 bytes with gzip. The 20% warm-start target remains open.

## Session workflow package at `b0b6f3b`

Across 30 alternating warm launches per app on the shared Mac, input-ready p95 was 204.627 ms for the reference and 153.185 ms for Code: One (25.1% lower). The respective medians were 146.73 and 128.38 ms. First presented frame p95 was 154.405 and 100.629 ms. The 20% input-ready target was reached in this sample. Both binaries ran slower than in the previous measurements, and the spread across runs still calls for a quiet-machine repeat. The trace measures application readiness; physical input-to-display latency remains open.

## Local build at `cca66e1`

Thirty alternating warm launches per app produced input-ready p95 of 163.950 ms in Rune and 133.383 ms in Code: One, an 18.6% reduction. Medians were 129.52 and 116.40 ms. First presented frame p95 was 111.290 and 89.478 ms, a 19.6% reduction. The earlier 25.1% improvement did not repeat on this build. Reproducible 20% improvement and physical input-to-display measurements remain open.

After the notebook restoration fix at `9f1fd97`, the same 30-pair packaged test measured input-ready p95 of 165.230 ms for Rune and 133.068 ms for Code: One (19.5% lower). First frame p95 was 107.516 ms versus 86.438 ms. Input-ready medians were 132.18 ms versus 118.80 ms.
