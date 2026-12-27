// Runs inside Claude Code 2.1.333 and later, as a module of cozzle's plugin. Opens the subagent the user clicked in
// cozzle: cozzle leaves an empty file named after its id and presses Ctrl+^ (`Walk::open_at_once` in
// subagent_panel.rs). Claude Code raises `ui.key` only while its message box has the keyboard, never for a key that
// a permission prompt, a question or another dialog gets.
const REQUESTS = "{requests}";

export function register(on) {
  on("ui.key", { component: "Prompt", key: "^", ctrl: true }, async ($, e, next) => {
    try {
      const asked = (await $.fs.list(REQUESTS)).map((file) => file.name);
      const agent = asked.length > 0 && (await $.agent.list()).find(({ id }) => asked.includes(id));
      if (agent && !(await $.ui.view({ agentId: agent.id })).deny) return {};
    } catch {
      // No folder: nothing was asked for.
    }
    return next(e);
  });
}
