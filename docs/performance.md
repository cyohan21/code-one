# Performance baseline

Reference hardware is an Apple M5 Pro, 24 GiB RAM, arm64 macOS 26.7.3. Compare release builds with the same display settings, clean disposable profiles, power mode, data and cache state. Alternate variants and collect at least 30 observations before making a p95 comparison.

Measure warm launch to input-ready separately from the first presented frame and restored content. Measure a single-character edit to presentation and conflict-safe save on the 1,048,567-byte, 28,340-line Rust reference document. Alternate with a long line and a Unicode edit. Record two resource totals for a heavy chat profile (4,800 sessions and a 10,000-message conversation): steady frontend plus backend resident memory, and CPU/wakeups after the app becomes idle.

Earlier debug observations on the reference were roughly 53 ms from click release until the editor field appeared and 7.45 ms p95 frame CPU for open/edit/save. The development preview contained 117,687,934 bytes of WASM. These are distinct from release latency and compressed download size.

A release sample on this machine captured 31 launches of the reference with the Code One preview profile and a 250 ms scheduled quit. The first run is excluded. These measurements used a disposable profile while development work was active. A controlled alternating comparison is still required for a speed claim.

| Milestone | Warm samples | Median | p95 |
| --- | ---: | ---: | ---: |
| frame.first.presented | 30 | 89.90 ms | 104.82 ms |
| input.ready | 30 | 131.82 ms | 146.72 ms |
| content.live | 30 | 89.94 ms | 104.85 ms |
