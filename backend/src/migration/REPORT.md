# OpenCode migration coverage

The importer takes a caller-selected SQLite database and a stable source profile key. Keep the same key when importing a later backup of the same service. Use a distinct key for each service or desktop profile. Each run returns counts of new records, existing records, changed source records whose original imported versions were kept, and skipped records.

Call `dry_run(&destination, &source_path, source_key)` to inspect the report. It makes no database writes to the destination. `import(&mut destination, &source_path, source_key)` copies records in one immediate transaction. The destination must already have the Code: One task/message and project schemas with foreign keys enabled. Backup reads only selectors requested by the migration. Opening SQLite and any WAL recovery take place on a temporary private copy. A changing source or rollback journal causes a retryable error.

## Source mapping

| Source | Imported representation |
| --- | --- |
| Service `project` and `project_directory` | Namespaced stable project IDs and ordered root hints. Picking a directory in the host dialog explicitly grants access. The `/` sentinel in the worktree field supplies no hint. |
| `session_v2` | Title, archived flag and project binding. Separate imported sessions retain separate task IDs even if their titles match. |
| `session_message`, `session_part` | User text and assistant text parts appear in source message order. Original message payloads plus ordered part payloads remain in the local migration archive. Non-text source messages with no plain text are counted. |
| `automation` | Inert archived definitions, action, trigger, timezone, status, last outcome and latest output. No runnable schedules are created. The source scheduler continues independently. |
| Native desktop SQLite `state`, namespace `opencode.global.dat`, keys beginning `code-one-library-` | Desktop project names, primary and additional folder hints. The original project options and registered skill name/path records are archived for review. Service-specific profiles stay distinct. |
| Native desktop `code-one-manual-tasks` and `code-one-preview-manual-sessions` | Source-qualified archive records for coaching threads and preview session metadata. |

## Remaining gaps

- Legacy v1 service schemas, browser localStorage and IndexedDB require separate adapters. The desktop’s fallback browser entries are origin-specific. There is no background scan of installed browser profiles.
- The text transcript does not reconstruct references to binary attachments, blobs, rendered tool widgets, compactions, shell interactions, reasoning UI, provider accounting, forks or the exact transcript timeline. Raw message payloads can contain sensitive conversation content and retain the protection of the destination profile.
- Manual session mode, unsent drafts, workspace layout, open tabs, file edits, application preferences and external activity logs need dedicated migration. A source’s Manual thread stays in the archive until the destination can enforce its original mode.
- Active automation schedules, execution history, outstanding retries/jobs and unread markers require an explicit side-by-side reconciliation. This importer never launches tasks or changes either scheduler. Service account credentials, permission grants and private files are outside its scope.
- Desktop and service projects are namespaced separately because their original IDs have different meanings. When importing both, reconcile matching project roots manually. Register skill paths in Settings after choosing which file should supply a given name.
- A repeated import adds newly identified source rows. Changed source records retain the original imported version and are counted for review. Locally deleted tasks and project records stay deleted. This is a copy operation with stable receipts, not bidirectional synchronization.

## Validation

The disposable source used for the archive workflow exposed service tables `session_v2`, `session_message`, `session_part`, `project`, `project_directory` and `automation`. Dry-run and copy counted 102 sessions. A second copy added zero records. A separate populated fixture exercised user/assistant text, ordered parts, non-text message preservation, concurrent-open WAL reads, changed-source reporting, native desktop project and skill entries, and Manual state. No folder became enabled and no automation began running.
