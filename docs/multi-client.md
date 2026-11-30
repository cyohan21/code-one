# Concurrent task clients

The native app and browser tabs share task history, drafts and archive state. Each browser tab restores its own selection, Agent/Editor layout and agent panel from session storage. A fresh tab starts with the desktop view. A new task carries the project displayed in its originating client, including an explicit Personal selection.

A visible client checks the task change clock every four seconds while idle. Unchanged tasks return only the clock. A draft-only change updates the composer without fetching history or approvals. Native and browser clients continue using the existing run watch for streaming responses. If two clients edit the same saved draft, the composer retains the local text and offers **Use my draft** and **Use saved draft**. Sending checks the displayed draft and most recent user message before starting a provider request.

## Qualification

On November 30, 2026, two independent Chrome tabs rendered the WebAssembly app against a disposable copy of the production backend. A third authenticated HTTP client used the native request format. The test paused a browser draft request, saved a conflicting edit through the third client, and released the request. The desktop-side text remained intact until the browser user chose their version. Reload restored the tab’s task. Navigation in the second tab left the first tab and the desktop restore record intact. Remote archive, restore and permanent deletion propagated to the active browser, while the other task remained accessible.

The same run verified that a stale send was rejected before provider delivery, duplicate identical draft saves were idempotent, and an explicitly selected project overrode the other client’s default. Automated Rust tests cover the second conflict choice, late responses after navigation, archive/delete revisions, and refusal to write a draft to a closed task. Browser qualification used headless Chrome, a mock-unavailable provider and newly created records. Background-tab update timing depends on browser scheduling.
