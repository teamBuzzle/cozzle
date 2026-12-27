// Runs inside Claude Code 2.1.333 and later, as a module of cozzle's plugin. Opens the subagent the user clicked in
// cozzle: cozzle leaves an empty file named after its id and presses a key (`Walk::open_at_once` in
// subagent_panel.rs). No key that a permission prompt, a question or another dialog gets comes here:
// - Ctrl+^ in the main conversation. Claude Code raises `ui.key` only while its message box has the keyboard.
// - Ctrl+] while a subagent is open, where it raises no `ui.key`. That key belongs to `app:openArtifact`. Without an
//   artifact Claude Code gives it to a button of that action, unless a dialog is up.
const REQUESTS = "{requests}";

async function open($) {
  try {
    const asked = (await $.fs.list(REQUESTS)).map((file) => file.name);
    const [agent, other] = asked.length > 0 ? (await $.agent.list()).filter(({ id }) => asked.includes(id)) : [];
    // Two: one of them is left over from a cozzle that ended early.
    if (!agent || other || (await $.ui.view({ agentId: agent.id })).deny) return false;
    // Tells cozzle that this one is open.
    await $.fs.remove(REQUESTS + "/" + agent.id);
    return true;
  } catch {
    // No folder: nothing was asked for.
    return false;
  }
}

export function register(on) {
  on("ui.key", { component: "Prompt", key: "^", ctrl: true }, async ($, e, next) => ((await open($)) ? {} : next(e)));

  on("ui.render", { component: "AbovePrompt" }, async ($, e, next) => {
    const drawn = await next(e);
    if (!e.props.view?.agentId) return drawn;
    const { Box, Button } = $.ui.resolve(e);
    // Without a label it takes no room.
    const button = Button({ key: "open", label: "", plain: true, action: "app:openArtifact", onPress: () => open($) });
    return Box({ flexDirection: "column", children: drawn ? [drawn, button] : [button] });
  });
}
