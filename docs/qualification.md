# Local release qualification

The replacement uses an independent profile. Live cutover requires distribution, migration and performance qualification on macOS, Windows and Linux. The previous cross-platform qualification used `c741f73`. Newer builds also have to pass the [visual and functional parity inventory](parity.md). The live profile is still served by the reference app.

| Workflow | Evidence | Remaining qualification |
| --- | --- | --- |
| macOS desktop | Opened the ad-hoc Apple silicon app with LaunchServices. Verified a native window, its bundled backend, an authenticated task query and the packaged browser index and WebAssembly. The v2 desktop displayed its incompatibility message with the v1 backend and opened successfully against v2. Both checks left the disposable inbox empty. Two local release bundles passed an upgrade and cold-backup rollback rehearsal on a copied legacy profile. The earlier binary reopened its original inbox after restoring a byte-identical backup. | The packaging script supports Developer ID and notarization. This Mac has no valid signing identity. Signed installation, Gatekeeper on a clean Mac and signed production update remain open. |
| Browser | Opened the shared Rune UI, read live weekly usage, switched Agent/Editor and opened the agent pane. Exercised the file editor and PTY on a disposable profile. Chromium, Firefox and WebKit preserved a Unicode draft across layout changes and reload. Chromium also passed IME composition and commit. | Read-only legacy IndexedDB draft export/import passed in Chromium. See [migration coverage](../backend/src/migration/REPORT.md) for the remaining browser stores. |
| Tasks and projects | Created and reopened a task, preserved drafts and panel state, paged long history, archived/restored and permanently deleted disposable records. Tool mode and folder grants are checked by the backend. | Independent native/browser drafts, simultaneous edits, explicit conflict resolution, per-tab reload and remote archive/delete passed. Killing the backend during parallel writes and replaying them recovered exactly 500 tasks, messages and logs. Physical power-loss behavior remains unmeasured. [Multi-client evidence](multi-client.md) |
| Chat and automations | Received and recovered an actual signed-in Codex reply. A scheduled one-shot finished with no frontend. A temporary real Ollama service ran SmolLM2 135M for chat, inline completion and an independent scheduled result. Protocol fixtures exercised the remaining wire formats. | End-to-end Claude, Gemini, Grok and separately billed OpenAI API connections require their authorized credentials. Native Codex sampling delivers its answer at completion. AI coaching instructions and backend tool denial have distinct guarantees. |
| Usage and resets | Read the signed-in account’s weekly window and reset inventory. Tested the redemption logic, threshold and duplicate prevention with controlled responses. | The current signed-in account reported a weekly window and reset inventory. Its windows were above the automatic threshold. Live credit redemption remains untested. |
| Editor and notebooks | Exercised save/conflict, grouped undo, syntax-colored large-file tail, file icons, Markdown, cell execution, shared-kernel output, JupyterLab handoff, exports, persistent clean tabs, dirty-close protection and PTY. After force-killing the client, recovered a 1 MiB source file and a notebook edit, reviewed an external modification, then verified save and discard against disk. Only completed checkpoints are durable. | Bash and Python shared-kernel journeys passed. JupyterLab reused the Bash kernel and its save triggered the expected editor conflict. Physical keyboard/display timing, widgets and additional kernels remain open. [Notebook evidence](notebook-kernel-qualification.md) |
| Migration | Rehearsed using copies of both old preview databases. Service dry-run and import agreed on 118 added records, repeat import added zero. Desktop added two records, then zero. Raw payloads remained in the archive for 31 messages without display text in that rehearsal. Two legacy activity files matched imported sessions, contributing two entries. Three more files lacked a verified session match and remain in the source. The final snapshot contained ten tasks and zero scheduled jobs. Tested deletion followed by reimport. | Reconcile live counts and manual/scheduled state immediately before any cutover. See [migration coverage](../backend/src/migration/REPORT.md). |
| Linux and Windows | Linux X11 and Wayland rendered the packaged x86_64 desktop in a Debian VM, including editing, PTY and folder selection. The Windows PE rendered and accepted input under Wine 11. Wine passed revisioned existing-file saves, native command consent and child-process cleanup. [Distribution checks](native-distribution.md) | Native Windows hardware, Explorer Recycle Bin and restore, physical Linux GPUs, and installer qualification. Wine returned E_NOTIMPL for recycling and preserved the original file. |
| Performance | Warm startup improved and the release editor stayed below 16.67 ms of frame CPU on the measured edit workload. | The 8,192-column native editor case improved 23.3%. At `c741f73`, warm input-ready p95 improved 15.8%. Short-line editing and warm startup remain below the target. Physical key-to-photon latency remains unmeasured. See [performance measurements](performance.md). |

The RustSec advisory database at commit `8cfccd2c20916f01964332b40623bc7cb8e1f211` reported zero known vulnerabilities in the audited workspace lockfile on November 30, 2026. It flagged five unmaintained packages (`chrono`, `chrono-tz`, `zbus_names`, `zvariant`, `zvariant_derive`). The check used the packaged revision’s lockfile. Source review separately exercised host/origin authentication, manual-mode tool denial, stale file revisions, proposal approval and private session deletion.

The Linux tarball and Windows ZIP at `c741f73` each included all 21 browser resources. Freshly extracted packages launched outside the installation directory, served the authenticated v2 API, and opened Terminal via keyboard. Debian also launched Chromium from Settings and served all three Inter fonts. Windows rendered typed text under Wine. Both archives were checked against the release binaries, web assets and notices.

| Archive | SHA-256 |
| --- | --- |
| `code-one-linux-x86_64.tar.gz` | `4729751004e5bcb4d207c4e6c8061451d05ee02c97bf82a3ee943056e1f2b6a1` |
| `code-one-windows-x86_64-dev.zip` | `e56208690afea85eb98e14239aa34bda1583e14b0d8750ede9245600a02c1caf` |

## Packaged checkpoint at `8cfacbf`

The macOS bundle passed strict ad-hoc signature verification, launched through LaunchServices, and served its authenticated backend and optimized preview. Chromium, Firefox and WebKit exercised the release web build. The Linux and Windows archives contained matching copies of all 21 preview assets and the notices. Both extracted apps reached input-ready, authenticated to protocol v3, opened a session, exported its history and recalled a submitted prompt. Debian also opened the selected file in Mousepad, selected it in Thunar, exported the full activity text and navigated via the command palette. Wine 11 accepted desktop input, although its host title bar covered part of the app header. Physical Windows, Developer ID signing and notarization remain outstanding.

| Portable archive at this revision | SHA-256 |
| --- | --- |
| Linux x86-64 | `ac2b45792af20a2b88968fde7aecca37f8852c379063e55db212f5b6425aaf8a` |
| Windows x86-64 | `7a2fb38ca5ea1a63a375391da77ceb5057ad45db002c0d32ccd60859f80100ce` |

A subsequent macOS package with the updated transcript and line index passed LaunchServices startup, strict ad-hoc signature verification and a copied-profile rollback to the previous bundle. The repeated imports added zero records after 118 service and two desktop records. After exercising Archive in the upgraded copy, restoring the cold backup reproduced the earlier inbox and the exact prelaunch backup bytes.

## Packaged checkpoint at `1dbeb46`

The macOS app passed LaunchServices startup, the authenticated backend and optimized preview checks, and strict ad-hoc signature verification. The three browser engines preserved Unicode input and reloaded the shared editor layout. A separate copied-profile rehearsal restored its cold backup byte for byte and the previous binary reopened its original inbox.

The Debian and Wine extractions each included all 21 optimized preview resources. In each desktop app a saved and reopened image prompt delivered its original PNG bytes to a controlled Ollama-format provider. Both rendered the image thumbnail and showed its 66-token response in the header. Clicking the count opened the receipt with 59 input, seven output and 13 cached input tokens. These systems used isolated profiles. Physical Windows and signed distribution remain open.

| Portable archive at this revision | Bytes | SHA-256 |
| --- | ---: | --- |
| Linux x86-64 | 35,880,284 | `73df9dbb04aa8c19540b523b335221d1f347743d1337f9b82a503e1bf2149327` |
| Windows x86-64 | 42,291,863 | `f5e431c655c156e3af66fcbf6bbca5b131f50c7e515309b878eda5c4aa8c2437` |

## Later platform journeys

| Capability | Acceptance journey |
| --- | --- |
| Remote MCP, SSH and WSL | Connect to an authorized test host, inspect the granted tools and files, disconnect and verify revocation. |
| Embedded browsing, Office and media | Open a document with external references, verify origin isolation and deliberate navigation, then close and release its renderer. |
| Worktrees and subagents | Create a test worktree, run a child within its parent’s grants, cancel and recover from the durable activity record. |
| Dictation, notifications and pairing | On a supported OS, verify permission grant/denial/revocation and delivery to the intended device. |
| Localization and accessibility | Native macOS Accessibility confirmed named controls, forward and reverse keyboard traversal, draft retention and the folder picker. Spoken feedback, editing with a screen reader and localization still need coverage. [Native accessibility results](native-accessibility-qualification.md) |
| Signed updates | Install a signed package, preserve a recoverable profile, apply a verified update and exercise rollback. |

## Session workflow package at `b0b6f3b`

The macOS bundle opened through LaunchServices and passed strict ad-hoc signature verification. Its backend served the packaged browser UI. Chromium 158, Firefox 150.0.2 and WebKit 26.4 each exercised conversation Find, paged Fork and retained drafts. In Editor layout, keyboard Find searched the file or the chat according to focus. Paired light and dark screenshots matched the reference shell, conversation and Editor measurements.

The preceding macOS bundle imported 132 service records and two desktop records from fresh SQLite copies. A repeat imported zero. The updated app reopened the inbox and archived an item. Restoring the cold backup reproduced its exact bytes and the preceding bundle reopened the original inbox.

Both portable packages contained the matching web resources. Debian and Wine ran Find, forked an image-bearing prompt and archived just the fork. On Debian, assistive technology exposed distinct session and Archive buttons, and pressing Enter on Archive worked. The Linux tarball SHA-256 is `cb934c988703264a0308b22b7d01f76df76e040760d02b92b179cc4c7b938800`. The Windows ZIP SHA-256 is `d5cfc4b8f4875bc1bb6d30fbc69a61d7de339653a241ffcf583fb4ac1bd2253d`. RustSec reported zero known vulnerabilities and five unmaintained dependencies.

## Local build at `cca66e1`

The macOS bundle passed LaunchServices launch, authenticated bootstrap, packaged preview and strict ad-hoc signing checks. A fresh first launch showed the composer without requiring provider credentials. Repeating the copied-profile upgrade and rollback preserved 132 service records, two desktop records and the earlier inbox. Rune and Code: One matched the measured Preferences search rail, layout row and dropdown at 1200 × 800. The layout row was (536, 204, 608, 77). Browsers exercised keyboard search and switching layouts with a saved worktree, draft and attached file excerpt. The retained checkout also directed a reviewed file read to the correct directory.

An existing signed-in ChatGPT connection correctly identified a synthetic blue image. The receipt contained the model, input, output, cached input and total tokens. A read-only usage refresh returned a named plan, a weekly remaining percentage and reset time, and reset inventory. The check used an isolated profile and consumed no reset.

The Debian and Wine packages contained all 21 matching preview assets. Both opened Editor from the Preferences dropdown. On Debian, Explorer's Open With opened a notebook as complete JSON and restored its rendered cells. The Linux archive SHA-256 is `6e009afe50aad1e387f0e06989236ac6add71d1cb4b7d2e6a6241639443f3c53`, the Windows ZIP is `7dab892564755434584c37ea4c07d429b56c78e03585dd0c517e82a30a068ee1`, and the WebAssembly module is `68edac6f85702672a68d7e18b71ea309a8a86fda31cf4d3b85702edf5f36b900`. Physical Windows and Developer ID signing remain open.

## Notebook restoration package at `9f1fd97`

Native macOS and Firefox ran the complete notebook round trip on real Python kernels. A new regression test verified one kernel status request on restoration and bounded retry behavior. All 36 workspace tests, strict Clippy and formatting passed. The final macOS app launched through LaunchServices, served the packaged browser resources, passed strict ad-hoc signature verification and passed the copied-profile rollback rehearsal. Chromium, WebKit and Firefox exercised shared editor/chat state and conversation Find on the final optimized preview. Light and dark comparisons passed for the home, open conversation, Preferences and empty Editor.

The extracted Debian and Wine apps authenticated to the packaged backend and selected Editor through Preferences. The Debian desktop reopened the synthetic notebook from its saved editor state after a restart and folder regrant. Both cells rendered and the toolbar reported JupyterLab availability without a click. Debian lacked JupyterLab. Python execution was separately tested on macOS and Firefox. Windows qualification used Wine 11.

| Final artifact | SHA-256 |
| --- | --- |
| Linux x86-64 tarball | `25968f49733b6bad274b2711e020e45d87ffd1307eda8467caa6fb9c00b98a4d` |
| Windows x86-64 development ZIP | `06055f6bd3c7f87729bf3092ba6eba6fda89c2abf422e4bf284011a45c81d162` |
| Packaged WebAssembly | `80cc0ddfa2f584603d9f429631450099eaad01319497af0371c79f82a478c0f7` |
