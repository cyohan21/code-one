# Bash notebook qualification

On November 30, 2026, the macOS backend ran a Bash notebook through the authenticated editor API. The test used a disposable project, a private Code: One profile, and a temporary Python 3.9.6 environment with JupyterLab 4.5.11, Jupyter Server 2.18.2 and bash_kernel 0.10.0. Bash 3.2.57 executed the cells. The notebook named the installed `bash` kernelspec in its metadata.

| Workflow | Observed result |
| --- | --- |
| Run Cell | One cell assigned `sample=9`. A second cell produced `next=10` using that variable. Execution counts increased from 1 to 2. Completion of `pri` included `printf`. |
| Run All | The editor skipped Markdown, ran the code in order, collected standard output, a static HTML table and a byte-identical PNG, then stopped at `false` with exit status 1. The following cell retained its original state. |
| Interrupt and restart | An interrupt stopped a 20-second sleep before its completion marker. The kernel accepted another cell. Restart cleared the variable and reset the execution count to 1. Shutdown reported stopped. Running again created a fresh kernel. |
| Save and reopen | Execution left the original notebook bytes untouched. Explicit save preserved the cell IDs, custom metadata, Markdown, outputs and following cell. |
| JupyterLab handoff | Chrome rendered the saved table and image. Before and after opening the Lab page, the server reported the same session ID and kernel ID. Opening left the saved bytes intact. A Markdown edit saved from Lab produced a revision conflict when Code: One tried the earlier revision. Reopening showed the Lab edit and retained the image and metadata. |

The cold-start check found that the first WebSocket handshake could exhaust the editor's one-second message polling interval while Bash was starting. The handshake now gets up to 35 seconds. Two consecutive fresh startups passed without adding a delay to the client.

This run covers Bash on macOS. Julia, R, other platform and kernel combinations, interactive widgets and language-specific debuggers need their own acceptance runs.

## Installed kernel selection and editing

A second desktop run used the native Rune input replay with disposable notebooks and real Bash and Python kernels. It opened the installed-kernel menu on a file naming an unavailable kernelspec, selected Bash and saved. Independent reads confirmed updated kernel metadata, unmodified cell JSON and preserved unrelated metadata.

The UI ran a Bash cell, completed `printen` to `printenv` from the displayed candidates and switched the running notebook to Python. The next Python execution began at count 1. Ctrl+Space and Tab completed a variable declared in that kernel. The replacement range followed Jupyter’s character indices correctly in source containing an earlier emoji. The native run exercised mouse and keyboard acceptance. A separate authenticated Python kernel request returned the expected single candidate and character offsets 5 through 17.

In a separate cell-editing run the UI inserted code and Markdown, moved and duplicated cells, converted code to Markdown, removed a cell and undid/redid deletion. Run Above executed code preceding the selected cell and Run Below included the selected cell. Results held the expected shared Bash value and four ordered execution counts. Clearing one cell’s output left the neighboring execution count intact. Clearing all outputs preserved Markdown attachments and cell IDs. A blank nbformat 4.4 document saved after adding and later deleting its sole cell without adding a version-incompatible ID.
