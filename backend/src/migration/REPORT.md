# Recovering an OpenCode profile

Code: One accepts a selected OpenCode service SQLite database, Rune native desktop SQLite database, automation-results directory, or JSON object exported from one browser origin’s localStorage. Give each unrelated origin a distinct source profile key. When importing several artifacts from the same service, use its original server ID as the key and import its service database first. This allows task and run IDs to match across sources.

## Preview and copy

```sh
code-one-backend --dry-run-import <source> <source-key>
code-one-backend --import <source> <source-key>
```

The preview counts additions, existing receipts, changed records kept in their original imported versions, and unsupported records. It can inspect an existing destination through a private snapshot and works before the destination profile exists. Copy takes the destination profile lock and commits changes in one transaction. It leaves original SQLite files and their WALs untouched. A changing source or a rollback journal requires a consistent backup or another attempt when idle.

| Original record | Recovered content |
| --- | --- |
| Service `project`, `project_directory` | Stable project identity, name and primary/additional folder hints. Choose folders in the native picker to grant access. |
| `session_v2`, `session_message`, `session_part` | Task titles, archive state, matched project, user and assistant text in message order, and inline user pictures, including image-only turns. Tool observations enter the session activity log with the original tool name, reported status and timestamp when present. Original message and part payloads are preserved separately for richer future readers. Permanent removal of an imported session clears linked private payloads and keeps its deletion receipt. |
| Desktop `code-one-manual-tasks` | Ordered questions and answers in a task enforcing Manual mode. A pending coaching placeholder remains pending source history and creates no fabricated reply. A matching live thread can attach to its earlier imported service task when the server matches the source key. Other threads retain their separate identities. Preview index metadata is retained per session. Permanent deletion clears the matched preview metadata and prevents later imports from recovering newly discovered windows for the deleted session. |
| Window `document` rows | Unsent draft text matches a known session or Manual thread when possible. Other window drafts appear in the inbox’s Drafts section with Manual mode. A differing existing draft is preserved. Former shell input remains unexecuted text. |
| Desktop skill/project library | Named projects and inert folder hints. Original skill registrations and project options stay in the archive for review before granting access or attaching a skill. |
| `rune.settings`, preview editor choices | The first available compatible Agent/Editor preference can initialize an unconfigured destination. Existing destination layout takes precedence. The inline preference is retained for review because the destination also requires a model selection. |
| Native `automation-results` folders | SHA-256-named JSON results supply original execution IDs, names, timestamps, status and summaries. Matching `.seen` files preserve read state. An imported result that is locally opened stays read on subsequent imports. |
| One-origin browser JSON export | Known localStorage run, seen, coaching, preview and library records, namespaced layout preferences and IndexedDB text drafts use the same typed adapters as desktop imports. The importer never enumerates installed browsers. |
| Service `automation` | Definition, former target and last outcome. A last-run snapshot creates one historical observation for local review. Without its result archive, original read state and older executions remain unknown. “Triggered,” “Skipped,” and “Late” retain their original meanings. |

Service imports recover up to eight inline PNG, JPEG, GIF or WebP files per user message. Each must decode, fit the native 4 MiB and dimension limits, and have a matching declared format. The original bytes stay available in the transcript, session export, and forked prompts. Paths, mentions, remote URLs, and media store references stay in the source archive. Import does not open them.

Code: One now links each imported transcript row to its exact source record. Earlier imports lack that link. Replaying a snapshot reports previously imported picture turns without a link and keeps the existing conversation intact. It also reports late-discovered picture turns that would fall before already imported history. Import the complete snapshot into a fresh profile to recover those pictures in order.

## Export one legacy browser origin

In the browser tab with the original Rune workspace open, run this one-time snippet in the developer console. It downloads selected workspace records and unsent text drafts from that origin. Use the downloaded JSON as the source for the dry-run and import commands above. Use the same source key as a corresponding service import to match session drafts. The download can contain private conversations.

```js
(async () => {
    const records = {};
    const supported = /^(?:openly\.code-one\.(?:run\.|seen\.|coach\.|sample-session\.)|code-one-library-|opencode\.global\.dat:code-one-library-)/;
    for (const key of Object.keys(localStorage)) {
        if (supported.test(key) || ["openly.code-one.preview.editor", "opencode.global.dat:rune.settings", "opencode.global.dat:settings.v3"].includes(key)) {
            records[key] = localStorage.getItem(key);
        }
    }
    const request = operation => new Promise((resolve, reject) => {
        operation.onsuccess = () => resolve(operation.result);
        operation.onerror = () => reject(operation.error);
    });
    const name = "opencode-rune-storage";
    if ((await indexedDB.databases()).some(db => db.name === name)) {
        const db = await request(indexedDB.open(name));
        try {
            if (db.objectStoreNames.contains("documents")) {
                const docs = db.transaction("documents").objectStore("documents");
                const keys = (await request(docs.getAllKeys())).filter(k =>
                    typeof k === "string" && /^opencode\.window\..*\.dat:draft:/.test(k));
                records[name + ":documents"] = Object.fromEntries(
                    await Promise.all(keys.map(async k => [k, await request(docs.get(k))])));
            }
        } finally {
            db.close();
        }
    }
    const url = URL.createObjectURL(new Blob([JSON.stringify(records)], {type: "application/json"}));
    const download = document.createElement("a");
    download.href = url;
    download.download = "code-one-workspace.json";
    download.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
})();
```

## Recover task activity

After importing sessions, select the original desktop `activity` folder. Supply the same import source key and the original Rune server identifier. Offline samples use `"Code One offline preview"`. Each original log folder is named with a digest of the server and session identity. Inspect the matched and unmatched file counts before applying.

```sh
code-one-backend --dry-run-activity <activity-folder> <source-key> <legacy-server-id>
code-one-backend --import-activity <activity-folder> <source-key> <legacy-server-id>
```

Completed entries retain their original text and order in the task’s Activity view and exported log. Stable entry identifiers deduplicate repeated imports. Unmatched folders and incomplete entries are counted. Removing an imported task permanently removes its recovered entries as well. Each selected file is limited to 16 MiB.

## Scheduler handoff

Ordinary import creates zero executable schedules. Review a single original schedule against a selected source snapshot.

```sh
code-one-backend --review-schedule-handoff <source-db> <source-key> <original-id>
```

The report identifies the former target, calendar conversion, destination project and blockers. A supported transfer requires a matching earlier-imported definition and a fresh snapshot showing the original schedule paused, with no expiration or pending retry. Code: One cannot verify subsequent changes to that source. The operator must keep its scheduler from resuming that schedule. Source ownership and the new destination require separate explicit acknowledgments.

```sh
code-one-backend --resume-imported-schedule <source-db> <source-key> <original-id> --source-paused --standalone-inbox
```

The destination runs a text prompt independently and places its result in the automation inbox. It does not send to the former session or subagent. Supported calendar shapes are a future one-time RFC 3339 timestamp, a positive fixed interval in seconds through weeks, or a five-field cron expression in the source schedule’s IANA timezone. A successful handoff records the destination ID atomically with schedule creation. Retrying returns that same ID. The CLI does not start either scheduler.

## Coverage gaps

Browser IndexedDB blobs, queued outbox records and caches, non-image attachments and referenced media blobs, editor buffers and undo, tool widgets, exact fork timelines, old v1 service schemas, provider credentials, spending/reset settings, unknown application settings require separate recovery. Rich draft references remain unavailable until their original blobs can be resolved. Source-side shell/code automations, event triggers, session delivery, retries and expiring schedules require deliberate recreation. Archive snapshots cannot reconstruct executions they never recorded.

## Validation

A disposable database produced by the old service yielded 102 sessions in both dry-run and import, and zero additions on repeat. Other fixtures exercised an open WAL, repeated source edits, Manual questions/answers, parked drafts, existing preferences, two distinct native run records and read markers, a browser run export, a three-stage copy/review/resume sequence, and unchanged source bytes. Active-source and unacknowledged handoffs failed. The eligible future weekly schedule was created exactly once in an isolated destination. No service or scheduler was launched during handoff qualification.

On a copied profile with 118 previously imported service records, dry-run and apply both recovered 14 historical tool observations. The native log API returned all 14 with their source timestamps. No agent runs were created. A repeat import added zero, and permanently deleting a disposable session removed its observations and kept them deleted on the next import. Of the 31 messages without display text in this profile, 16 were idle events, one was a system event and 14 contained these tool observations.
