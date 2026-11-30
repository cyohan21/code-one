# Native keyboard and accessibility qualification

On macOS 26.7.3, the debug desktop frontend and backend ran against a disposable profile. A Swift probe read the window tree through macOS Accessibility and sent individual keystrokes only to that frontend process. VoiceOver and system keyboard settings were left untouched.

Before the fix, five consecutive Tab presses left focus on the task prompt. Enabling Rune’s full tab sequence in the desktop app made the following routes reachable with the existing system settings.

| Interaction | Native accessibility observation |
| --- | --- |
| Tab to the gear and press Space | A focused button named **Settings** opened Settings. The page exposed named buttons including Back, General, Editor, Providers, Usage, Skills, Projects, Automations, Archived sessions and About. |
| Tab to Back, press Space, then tab to the composer | The focused text area was named **Task prompt**. Its empty state exposed the placeholder **Ask anything…**. Typing changed the accessibility value from `x` to `xx`. The draft also survived a round trip through the editor. |
| Tab to Switch to Editor and press Space | The layout changed. Its switch became **Switch to Agent**, and Tab reached the **Open folder** button. Shift+Tab navigated back to the layout switch. |
| Press Space on Open folder | The editor presented the operating system’s folder-selection sheet, exposed as `AXSheet` with the identifier `open-panel`. |

These observations cover an empty editor workspace, the Settings entry page and an unsent composer draft. The test ended at the native picker because the probe could not confirm the selected directory. File editing through a screen reader, spoken feedback, announcement timing, reading order and other platforms remain outside this check.
