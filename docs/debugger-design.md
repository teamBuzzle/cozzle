# Debugger design note (Debug Adapter Protocol)

Status: not built. This note records what a minimal debugger needs, so it can be built in one
focused change later instead of being half-shipped now.

## Why it is not in this change

cozzle has no debugger today. A useful minimum is more than a protocol client: it needs
breakpoints drawn and toggled in the editor gutter, a paused-line highlight, a panel with the
call stack, variables and a debug console, and launch configuration. The editor component
(gpui-kit `EditorState`) exposes no gutter click hook or per-line gutter decoration today, so
breakpoints would need either an upstream hook or an overlay like the problem marks in
`src/lsp/overlay.rs`. Together that is too large to ship well next to the language and
refactoring work, and a debugger that cannot set breakpoints reliably is worse than none.

Until then, debug in a terminal tab (`lldb`, `dlv`, `python -m pdb`, `node inspect`) or ask
the agent, which can run those tools.

## Minimum scope

1. One adapter first: `lldb-dap` (C, C++, Rust, Swift). It ships with the system toolchain on
   macOS and with LLVM elsewhere, and speaks DAP over stdio. Then `debugpy` (Python) and
   `dlv dap` (Go), which use the same client.
2. Launch and attach from a user configuration, `~/.config/cozzle/debug.json`:

   ```json
   {
     "configurations": [
       { "name": "app", "adapter": "lldb-dap", "request": "launch",
         "program": "${workspace}/target/debug/app", "args": [], "cwd": "${workspace}" }
     ]
   }
   ```

   Like language servers, adapters and configurations come only from the user file, never from
   a workspace file (`.claude/rules/security.md`: a file in a repository must never lead to
   code execution), and only start in trusted folders (reuse `src/lsp/trust.rs`).
3. Breakpoints: line breakpoints toggled with `F9` and by clicking the gutter; stored per file
   in memory and sent with `setBreakpoints` on start and on change. Conditions and logpoints
   later.
4. Run control: continue (`F5`), step over (`F10`), step into (`F11`), step out (`⇧F11`),
   pause, stop. Commands in the palette and the editor context menu.
5. When stopped: open the file at the top frame, highlight the line, and show a right-panel
   **Debug** view with the call stack (`stackTrace`), variables of the selected frame
   (`scopes`, `variables`, expandable) and a debug console (`output` events plus `evaluate`).

## Shape of the code

- `src/dap/rpc.rs`: framing and request/response/event loop. The framing is the same
  `Content-Length` form as `src/lsp/rpc.rs`; share `read_frame` rather than copy it.
- `src/dap/session.rs`: one debug session state machine (initialize → launch/attach →
  configurationDone → running/stopped → terminated), breakpoints and the last stack.
- `src/dap/config.rs`: reads and validates `debug.json`, expands `${workspace}` and `${file}`.
- `src/debug_view.rs`: the panel and gutter marks, as an app submodule like `lsp_view.rs`.
- Tests: framing round trip, configuration parsing and variable expansion, and the session
  state machine driven by recorded adapter messages (no adapter process in unit tests).

## Effort

Roughly the size of the language server client (`src/lsp/`, about 5,000 lines with tests):
2,000 to 3,000 lines for one adapter with the panel. Gutter breakpoints depend on an editor
hook; check gpui-kit for one first.
