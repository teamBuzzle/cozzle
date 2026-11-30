# Naming rules

- Do not use other product or brand names for comparison or reference in comments, commit messages, docs, UI text or release notes. This covers every other editor, terminal, browser, Git tool and ADE. Use generic phrases such as "like a common editor" or "a common terminal default".
  - Why: this is a public repository, so such names read as traces of copying another product, and removing them from history means rewriting it.
- Use names that the feature really needs: Claude Code, Codex, GitHub, macOS, Linux, Windows, Ghostty (terminal engine, reading its settings), Gravatar, dependency package names, and commands actually called (`git`, `gh`, `curl`).
- The product name is lowercase `cozzle`. The app is `cozzle.app`. Do not change: the Keychain service "Cozzle Browser Login", the Windows WebView2 folder "Cozzle", the winget id `teamBuzzle.Cozzle`, Rust type names, and the wiki files `Cozzle-CLI*`.
- Before committing, check `git diff --cached` for newly added brand names.
