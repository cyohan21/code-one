# Local release qualification

The replacement uses an independent profile. Live cutover requires distribution, migration and performance qualification on macOS, Windows and Linux. The reference snapshot and current profile remain available.

| Workflow | Evidence | Remaining qualification |
| --- | --- | --- |
| macOS desktop | Opened the ad-hoc Apple silicon app with LaunchServices. Verified a native window, its bundled backend, an authenticated task query and the packaged browser index and WebAssembly. Two local release bundles passed an upgrade and cold-backup rollback rehearsal on a copied legacy profile. The earlier binary reopened its original inbox after restoring a byte-identical backup. | Developer ID signing, notarization, Gatekeeper on a clean machine and a signed production update. |
| Browser | Opened the shared Rune UI, read live weekly usage, switched Agent/Editor and opened the agent pane. Exercised the file editor and PTY on a disposable profile. | Browser storage recovery for older origins and broader browser/IME coverage. |
| Tasks and projects | Created and reopened a task, preserved drafts and panel state, paged long history, archived/restored and permanently deleted disposable records. Tool mode and folder grants are checked by the backend. | Large real-profile UI latency, power-loss testing and concurrent client journeys. |
| Chat and automations | Received and recovered an actual signed-in Codex reply. A scheduled one-shot finished with no frontend. Direct-provider protocol fixtures exercised the supported wire formats. | Live Claude, Gemini, Grok, hosted OpenAI API and Ollama accounts where available. Native Codex sampling delivers its answer at completion. AI coaching instructions and backend tool denial have distinct guarantees. |
| Usage and resets | Read the signed-in account’s weekly window and reset inventory. Tested the redemption logic, threshold and duplicate prevention with controlled responses. | A real credit redemption spends an account entitlement. No credit was spent in this round. |
| Editor and notebooks | Exercised save/conflict, grouped undo, syntax-colored large-file tail, file icons, Markdown, cell execution, shared-kernel output, JupyterLab handoff, exports, persistent clean tabs, dirty-close protection and PTY. After force-killing the client, recovered a 1 MiB source file and a notebook edit, reviewed an external modification, then verified save and discard against disk. Only completed checkpoints are durable. | Additional language kernels, platform IMEs and a directly paired physical input-to-display latency measurement. |
| Migration | Rehearsed using copies of both old preview databases. Service dry-run and import agreed on 118 added records, repeat import added zero. Desktop added two records, then zero. Raw payloads remained in the archive for 31 messages without display text in that rehearsal. Tested deletion followed by reimport. | Reconcile live counts and manual/scheduled state immediately before any cutover. See [migration coverage](../backend/src/migration/REPORT.md). |
| Linux and Windows | Linked Linux x86_64 ELF and Windows x86_64 PE executables, checked archive contents. | Real desktop launches on both systems, Windows existing-file replacement/Recycle Bin, unrestricted Windows agent commands and native installer qualification. |
| Performance | Warm startup improved and the release editor stayed below 16.67 ms of frame CPU on the measured edit workload. | Proposed 20% startup and edit-to-display improvements, paired RSS, idle wakeups and long-chat frame timing. See [performance measurements](performance.md). |

The RustSec advisory database at commit `05e4504a7e156a2c313ce29dd5b4c15cd76ce1dc` reported zero known vulnerabilities in the audited workspace lockfile on November 30, 2026. It flagged five unmaintained packages (`chrono`, `chrono-tz`, `zbus_names`, `zvariant`, `zvariant_derive`). Repeat this check on the exact distribution lockfile. Source review separately exercised host/origin authentication, manual-mode tool denial, stale file revisions, proposal approval and private session deletion.

## Later platform journeys

| Capability | Acceptance journey |
| --- | --- |
| Remote MCP, SSH and WSL | Connect to an authorized test host, inspect the granted tools and files, disconnect and verify revocation. |
| Embedded browsing, Office and media | Open a document with external references, verify origin isolation and deliberate navigation, then close and release its renderer. |
| Worktrees and subagents | Create a test worktree, run a child within its parent’s grants, cancel and recover from the durable activity record. |
| Dictation, notifications and pairing | On a supported OS, verify permission grant/denial/revocation and delivery to the intended device. |
| Localization and accessibility | Navigate both layouts with the platform screen reader and keyboard; verify translated text, long strings, focus and reduced motion. |
| Signed updates | Install a signed package, preserve a recoverable profile, apply a verified update and exercise rollback. |
