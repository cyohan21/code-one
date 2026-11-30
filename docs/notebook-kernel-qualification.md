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
