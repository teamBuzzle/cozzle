# Security rules

- Do not trust workspace files. A file in a repository must never lead to code execution.
  - A project `.cozzle/settings.json` accepts only the display settings on the allowlist. Values such as the shell, commands and link handling are read only from the user file.
  - Call git only through hardened calls such as `workspace::quiet_git` (so that hooks, filters, fsmonitor and the like from the repository config do not run). Check ref names with `git_ops::refspec`.
  - Read statusLine and hook commands only from policy and user settings; never run a project's `.claude/settings*.json`. Start language servers only after the folder is trusted.
- Secrets: never read OAuth tokens, passwords or key files (`~/.claude/sessions/*.key` and so on), and never write them to records, logs or the screen. Do not build a feature that reads the plan through the Keychain.
- Saved logins: agents never see passwords. Fill only when the origin (scheme, host, port) matches exactly, and block eval, html and storage after filling. Only the user uses passkeys.
- File operations (rename, delete, paste, replace) happen only inside the workspace root, and deletion goes to the Trash.
  - One exception: `cozzle ssh get` may save into an existing folder outside the workspace, named by its absolute path. The user approves every save on a card that says so and shows the real folder, also for temporary folders and also when the agent runs without permission prompts. It never replaces a file there and never writes into Git's own folders.
- Terminal host sockets and tokens: 0700 folder, 0600 files, same user only. If there is no safe place, run terminals inside the app.
- Send out only what is needed, over HTTPS. Do not send the user's email, paths or repository names without reason.
