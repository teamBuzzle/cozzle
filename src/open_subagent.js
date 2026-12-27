// Runs inside Claude Code 2.1.333 and later, as a module of cozzle's plugin. Opens the subagent the user clicked in
// cozzle: cozzle leaves an empty file named after its id and presses a key (`Walk::to` in
// subagent_panel.rs). No key that a permission prompt, a question or another dialog gets comes here:
// - Ctrl+^ in the main conversation. Claude Code raises `ui.key` only while its message box has the keyboard.
// - Ctrl+] where it raises none: while a subagent is open or the panel has the keyboard. That key belongs to
//   `app:openArtifact`. Without an artifact Claude Code gives it to a button of that action, unless a dialog is up.
const REQUESTS = "{requests}";

async function open($) {
  try {
    // Claude Code gives a `ui.key` hook 50 ms.
    const [files, agents] = await Promise.all([$.fs.list(REQUESTS), $.agent.list()]);
    const [agent, other] = agents.filter(({ id }) => files.some((file) => file.name === id));
    // Two: one of them is left over from a cozzle that ended early.
    if (!agent || other) return false;
    const request = REQUESTS + "/" + agent.id;
    // cozzle may have given up meanwhile.
    if (!(await $.fs.exists(request)) || (await $.ui.view({ agentId: agent.id })).deny) return false;
    // Tells cozzle that this one is open.
    $.fs.remove(request).catch(() => {});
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
    const { Box, Button } = $.ui.resolve(e);
    // Without a label it takes no room.
    const button = Button({ key: "open", label: "", plain: true, action: "app:openArtifact", onPress: () => open($) });
    return Box({ flexDirection: "column", children: drawn ? [drawn, button] : [button] });
  });
}
