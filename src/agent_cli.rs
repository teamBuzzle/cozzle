//! Terminal coding agents cozzle recognizes, in one table.
//!
//! Claude Code and Codex have deep integration elsewhere (`sessions::Agent`). Every row here gets the
//! common support: detection as the terminal's foreground program, attention from the agent's own
//! terminal notifications or bell, and, where documented, a resume command, a launch wrapper that maps
//! "Skip permission prompts" to a documented flag, and launch environment. An agent with a documented
//! hook or plugin interface cozzle can hand over at launch (`Hooks`) reports its state precisely
//! instead (`agent_hooks`). Facts in each row come from the agent's official docs; leave a field empty
//! rather than guess.

use std::path::Path;

use crate::sessions::{self, Agent};

/// How cozzle learns that an agent wants the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attention {
    /// cozzle's own hooks or state reports (Claude Code, and the rows with `Hooks`).
    Hooks,
    /// Terminal notifications (OSC 9/777) the agent sends itself, by default or when the user enables them.
    Notify,
    /// The terminal bell. cozzle turns it on through a documented environment variable.
    Bell,
    /// Nothing explicit; only output activity shows the agent is working.
    Activity,
}

pub struct Cli {
    /// Stable key for saved sessions and settings, and the command cozzle runs.
    pub id: &'static str,
    pub label: &'static str,
    /// Executable names, matched against the program and its script.
    pub names: &'static [&'static str],
    /// Path parts that identify the agent's script or binary when the name is generic.
    pub path_marks: &'static [&'static str],
    pub icon: (&'static str, u32),
    pub deep: Option<Agent>,
    pub attention: Attention,
    /// Arguments that continue the latest session for the current folder. Empty: no documented way.
    pub resume: &'static [&'static str],
    /// Documented option that continues one session by its ID; the ID is appended right after it.
    /// Used for a session picked in the Agent panel and for the one the agent's hooks reported.
    /// Empty: none.
    pub resume_id: &'static str,
    /// Documented words that start an interactive session with a first task; the quoted task follows
    /// them directly. `--` or an option bound with `=` keeps a task that starts with `-` from being read
    /// as an option (`worktree::prompt_line`). None: the agent documents no way.
    pub prompt: Option<&'static str>,
    /// Documented flag that skips all permission prompts, and options that already choose a mode.
    pub skip: Option<(&'static [&'static str], &'static [&'static str])>,
    /// Environment set when cozzle launches the agent from a terminal.
    #[allow(dead_code)] // cozzle-cli only
    pub env: &'static [(&'static str, &'static str)],
    /// Whether the cozzle CLI guide reaches the agent, and how.
    pub guide: Guide,
    /// How cozzle hands the agent its state hooks at launch.
    pub hooks: Hooks,
}

/// How cozzle hands an agent its state hooks for one launch, without editing the user's or the
/// repository's files. The hooks run `cozzle-cli agent-hook --agent <id>` (`agent_hooks`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hooks {
    None,
    /// A settings file of cozzle's own named by the agent's documented "system defaults" variable,
    /// the lowest settings layer. The agent adds hook lists from every layer together, so the user's
    /// hooks still run. `own` is the agent's own system defaults file on macOS and Linux: when the
    /// machine has one, cozzle leaves it in effect and adds nothing.
    SystemDefaults {
        var: &'static str,
        own: (&'static str, &'static str),
    },
    /// A plugin folder of cozzle's own passed with the documented `--plugin-dir` option.
    PluginDir,
    /// A config folder of cozzle's own, named by a documented variable, that the agent searches for
    /// plugins in addition to the user's folders.
    ConfigDir(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    /// Passed on every launch by cozzle's own code (Claude Code, Codex).
    Launch,
    /// A documented option that appends text to the system prompt; the short note goes there.
    Flag(&'static str),
    /// A documented environment variable naming a file the agent adds to its context.
    EnvFile(&'static str),
    /// Installed into the agent's user folder from Settings on request.
    Install,
    /// The cozzle skill inside the plugin cozzle hands over at launch (`Hooks::PluginDir`).
    Plugin,
    None,
}

pub const CLAUDE: &str = "claude";
pub const CODEX: &str = "codex";
pub const GEMINI: &str = "gemini";

pub static ALL: &[Cli] = &[
    Cli {
        id: CLAUDE,
        label: "Claude Code",
        names: &["claude"],
        path_marks: &[],
        icon: ("sparkles", 0xD97757),
        deep: Some(Agent::Claude),
        attention: Attention::Hooks,
        resume: &[],
        resume_id: "--resume ",
        prompt: Some("-- "),
        skip: None,
        env: &[],
        guide: Guide::Launch,
        hooks: Hooks::None,
    },
    Cli {
        id: CODEX,
        label: "Codex",
        names: &["codex"],
        path_marks: &[],
        icon: ("bot", 0x10A37F),
        deep: Some(Agent::Codex),
        attention: Attention::Notify,
        resume: &[],
        resume_id: "resume ",
        prompt: Some("-- "),
        skip: None,
        env: &[],
        guide: Guide::Launch,
        hooks: Hooks::None,
    },
    // https://geminicli.com/docs/cli/cli-reference, /docs/cli/session-management, /docs/reference/configuration,
    // /docs/hooks, /docs/hooks/reference
    Cli {
        id: GEMINI,
        label: "Gemini CLI",
        names: &["gemini"],
        path_marks: &["/@google/gemini-cli/"],
        icon: ("bot", 0x4285F4),
        deep: None,
        attention: Attention::Hooks,
        resume: &["--resume", "latest"],
        resume_id: "--resume ",
        prompt: Some("--prompt-interactive="),
        skip: Some((
            &["--approval-mode=yolo"],
            &["--approval-mode", "--yolo", "-y"],
        )),
        env: &[],
        guide: Guide::Install,
        hooks: Hooks::SystemDefaults {
            var: "GEMINI_CLI_SYSTEM_DEFAULTS_PATH",
            own: (
                "/Library/Application Support/GeminiCli/system-defaults.json",
                "/etc/gemini-cli/system-defaults.json",
            ),
        },
    },
    // `--continue`, `--session <id>` and `--auto` ("auto-approve permissions that are not explicitly
    // denied", 1.17+; hidden aliases `--yolo`, `--dangerously-skip-permissions`) are in `opencode --help`
    // of 1.x and 2.x (packages/cli/src/commands/commands.ts@v2.5.1). The plugin and OPENCODE_CONFIG_DIR
    // are 1.x only (https://opencode.ai/v1/docs/plugins, /v1/docs/config): "V1 plugin implementations do
    // not run in V2", so cozzle hands the folder only to 1.x (`agent_hooks::opencode_takes_plugin`).
    Cli {
        id: "opencode",
        label: "OpenCode",
        names: &["opencode"],
        path_marks: &[],
        icon: ("bot", 0x8E8E93),
        deep: None,
        attention: Attention::Hooks,
        resume: &["--continue"],
        resume_id: "--session ",
        prompt: Some("--prompt="),
        skip: Some((
            &["--auto"],
            &["--auto", "--yolo", "--dangerously-skip-permissions"],
        )),
        env: &[],
        guide: Guide::None,
        hooks: Hooks::ConfigDir("OPENCODE_CONFIG_DIR"),
    },
    // https://cursor.com/docs/cli/reference/parameters, /docs/cli/reference/configuration
    // The docs name the command `agent`; only `cursor-agent` and its install folder are specific enough to detect.
    Cli {
        id: "cursor-agent",
        label: "Cursor CLI",
        names: &["cursor-agent"],
        path_marks: &["/cursor-agent/"],
        icon: ("bot", 0x6E6E73),
        deep: None,
        // `notifications` in `~/.cursor/cli-config.json`.
        attention: Attention::Notify,
        // `cursor-agent --help` lists the `resume` subcommand ("Resume the latest chat session").
        resume: &["resume"],
        resume_id: "--resume=",
        prompt: Some("-- "),
        skip: Some((&["--force"], &["--force", "-f", "--yolo"])),
        env: &[],
        guide: Guide::None,
        hooks: Hooks::None,
    },
    // https://ampcode.com/docs/cli/settings, https://ampcode.com/docs/threads
    Cli {
        id: "amp",
        label: "Amp",
        names: &["amp"],
        path_marks: &[],
        icon: ("bot", 0xF34E3F),
        deep: None,
        // Amp rings the bell instead of playing a sound when `AMP_FORCE_BEL` is set.
        attention: Attention::Bell,
        // `amp threads continue --help`: `--last` continues "the last thread for this terminal and mode
        // in this checkout, falling back to the last thread in this checkout".
        resume: &["threads", "continue", "--last"],
        resume_id: "",
        // A first message is documented only through a pipe, which takes the terminal away from Amp.
        prompt: None,
        skip: None,
        env: &[("AMP_FORCE_BEL", "1")],
        guide: Guide::None,
        hooks: Hooks::None,
    },
    // https://aider.chat/docs/config/options.html
    Cli {
        id: "aider",
        label: "Aider",
        names: &["aider"],
        path_marks: &[],
        icon: ("bot", 0x14B014),
        deep: None,
        // `--notifications` runs `--notifications-command` through the shell whenever Aider waits for
        // the user (a finished reply or a yes/no question). Its output is captured, so the command
        // rings the terminal itself.
        attention: Attention::Bell,
        resume: &["--restore-chat-history"],
        resume_id: "",
        // `--message` answers once and exits.
        prompt: None,
        skip: Some((&["--yes-always"], &["--yes-always"])),
        env: &[
            ("AIDER_NOTIFICATIONS", "true"),
            ("AIDER_NOTIFICATIONS_COMMAND", "printf '\\a' >/dev/tty"),
        ],
        guide: Guide::None,
        hooks: Hooks::None,
    },
    // https://docs.github.com/en/copilot/reference/cli-command-reference,
    // /copilot/reference/copilot-cli-reference/cli-config-dir-reference,
    // /copilot/reference/hooks-configuration, /copilot/reference/copilot-cli-reference/cli-plugin-reference
    Cli {
        id: "copilot",
        label: "GitHub Copilot CLI",
        names: &["copilot"],
        path_marks: &["/@github/copilot/"],
        icon: ("bot", 0x8957E5),
        deep: None,
        attention: Attention::Hooks,
        resume: &["--continue"],
        resume_id: "--resume=",
        prompt: Some("--interactive="),
        skip: Some((
            &["--allow-all"],
            &["--allow-all", "--yolo", "--allow-all-tools"],
        )),
        env: &[],
        guide: Guide::Plugin,
        hooks: Hooks::PluginDir,
    },
    // https://github.com/QwenLM/qwen-code/blob/main/docs/users/configuration/settings.md, .../features/headless.md,
    // .../features/hooks.md
    Cli {
        id: "qwen",
        label: "Qwen Code",
        names: &["qwen"],
        path_marks: &["/@qwen-code/qwen-code/"],
        icon: ("bot", 0x615CED),
        deep: None,
        attention: Attention::Hooks,
        resume: &["--continue"],
        resume_id: "--resume ",
        prompt: Some("--prompt-interactive="),
        skip: Some((
            &["--approval-mode=yolo"],
            &["--approval-mode", "--yolo", "-y"],
        )),
        env: &[],
        guide: Guide::Flag("--append-system-prompt"),
        hooks: Hooks::SystemDefaults {
            var: "QWEN_CODE_SYSTEM_DEFAULTS_PATH",
            own: (
                "/Library/Application Support/QwenCode/system-defaults.json",
                "/etc/qwen-code/system-defaults.json",
            ),
        },
    },
    // https://goose-docs.ai/docs/guides/environment-variables, .../sessions/session-management
    Cli {
        id: "goose",
        label: "Goose",
        names: &["goose"],
        path_marks: &[],
        icon: ("bot", 0x8E8E93),
        deep: None,
        attention: Attention::Bell,
        resume: &["session", "-r"],
        resume_id: "session -r --session-id ",
        prompt: Some("run --interactive --text="),
        // Autonomous mode is already the default (`GOOSE_MODE=auto`); there is no flag to map.
        skip: None,
        env: &[("GOOSE_CLI_BELL", "true")],
        guide: Guide::EnvFile("GOOSE_MOIM_MESSAGE_FILE"),
        hooks: Hooks::None,
    },
    // https://crush.charm.land/reference/cli-reference (`--continue`, `-s <id>`).
    // No guide: `CRUSH_SKILLS_DIR` replaces every global skills folder (`GlobalSkillsDirs` in
    // internal/config/load.go), so it would hide the user's own skills. Hooks live in `crushrc`, `crush.json`
    // and plugins; `CRUSH_GLOBAL_CONFIG` replaces the user's global config folder, so cozzle uses neither.
    Cli {
        id: "crush",
        label: "Crush",
        names: &["crush"],
        path_marks: &["/@charmland/crush/"],
        icon: ("bot", 0x6B50FF),
        deep: None,
        // Native notifications by default; `option notifications osc|bell` reaches cozzle.
        attention: Attention::Activity,
        resume: &["--continue"],
        resume_id: "--session ",
        // `crush run` answers once and exits.
        prompt: None,
        // `--normal` (0.105) and `--sysadmin` (1.1) choose a mode too, and the CLI refuses either with `--yolo`.
        skip: Some((&["--yolo"], &["--yolo", "-y", "-yy", "--normal", "--sysadmin"])),
        env: &[],
        guide: Guide::None,
        hooks: Hooks::None,
    },
    // https://kiro.dev/docs/reference/cli-commands/, https://kiro.dev/docs/reference/settings/
    Cli {
        id: "kiro-cli",
        label: "Kiro CLI",
        names: &["kiro-cli"],
        path_marks: &[],
        icon: ("bot", 0x9046FF),
        deep: None,
        // `chat.enableNotifications` with `chat.notificationMethod` bel or osc9.
        attention: Attention::Notify,
        resume: &["chat", "--resume"],
        resume_id: "",
        prompt: Some("chat -- "),
        // `--trust-all-tools` is documented for `kiro-cli chat` only, so it is not added to a bare start.
        skip: None,
        env: &[],
        guide: Guide::None,
        hooks: Hooks::None,
    },
];

/// Agents that report their state to the terminal with OSC 7501 (`program_status`): Claude Code
/// 2.1.295+ after the host answers its query, and these without asking. Codex 0.163.0+
/// (openai/codex#52725), Goose 1.56+ (`GOOSE_CLI_PROGRAM_STATUS`, aaif-goose/goose#12928), Qwen Code
/// 0.27.0+ in its default terminal UI (QwenLM/qwen-code#16407) and OpenCode 2.x
/// (packages/tui/src/context/program-status.ts). Older versions send nothing and stay on the
/// other signals.
const PROGRAM_STATUS: &[&str] = &[CLAUDE, CODEX, "goose", "qwen", "opencode"];

pub fn by_id(id: &str) -> Option<&'static Cli> {
    ALL.iter().find(|c| c.id == id)
}

/// The ids of the agents `pick` accepts, for an error message.
#[allow(dead_code)] // app only
pub fn ids(pick: impl Fn(&Cli) -> bool) -> String {
    ALL.iter()
        .filter(|c| pick(c))
        .map(|c| c.id)
        .collect::<Vec<_>>()
        .join("|")
}

pub fn of_agent(agent: Agent) -> &'static Cli {
    ALL.iter()
        .find(|c| c.deep == Some(agent))
        .expect("every deep agent has a row")
}

/// Programs that run an agent's script: the script, not the interpreter, names the agent.
fn interpreter(name: &str) -> bool {
    matches!(
        name,
        "node" | "nodejs" | "bun" | "deno" | "sh" | "bash" | "zsh" | "dash"
    ) || name.starts_with("python")
        || name.starts_with("node")
}

fn base(word: &str) -> String {
    Path::new(word)
        .file_name()
        .map_or_else(|| word.to_owned(), |n| n.to_string_lossy().to_lowercase())
        .trim_start_matches('-')
        .to_owned()
}

fn matches(cli: &Cli, word: &str) -> bool {
    cli.names.contains(&base(word).as_str()) || cli.path_marks.iter().any(|m| word.contains(m))
}

/// The agent a terminal's foreground program runs. Claude Code and Codex keep their wider check
/// (`sessions::agent_of_word` on every word); other agents count only as the program itself or the
/// script an interpreter runs, so a word such as `amp` in another command's arguments does not.
pub fn detect(name: &str, argv: &[String]) -> Option<&'static Cli> {
    if let Some(agent) = std::iter::once(name)
        .chain(argv.iter().map(String::as_str))
        .find_map(sessions::agent_of_word)
    {
        return Some(of_agent(agent));
    }
    // A program that renamed itself (`process.title`) shows one argument with spaces.
    let words: Vec<&str> = match argv {
        [one] if one.contains(' ') => one.split_whitespace().take(16).collect(),
        _ => argv.iter().take(16).map(String::as_str).collect(),
    };
    let mut program = vec![name];
    if let Some(first) = words.first() {
        program.push(first);
        if (interpreter(&base(first)) || interpreter(&base(name)))
            && let Some(script) = words[1..].iter().find(|w| !w.starts_with('-'))
        {
            program.push(script);
        }
    }
    ALL.iter()
        .filter(|c| c.deep.is_none())
        .find(|c| program.iter().any(|w| matches(c, w)))
}

impl Cli {
    /// Whether the agent reports its state with OSC 7501 (`PROGRAM_STATUS`).
    pub fn program_status(&self) -> bool {
        PROGRAM_STATUS.contains(&self.id)
    }

    /// The line that continues the latest session in the current folder, from table constants only.
    pub fn resume_command(&self) -> Option<String> {
        (!self.resume.is_empty()).then(|| format!("{} {}\n", self.id, self.resume.join(" ")))
    }

    /// The line that continues the session the agent's hooks reported, else the latest one.
    /// The ID comes from a saved file, so only plain IDs are typed.
    pub fn resume_session_command(&self, session: Option<&str>) -> Option<String> {
        match session.filter(|id| !self.resume_id.is_empty() && sessions::safe_id(id)) {
            Some(id) => Some(format!("{} {}{id}\n", self.id, self.resume_id)),
            None => self.resume_command(),
        }
    }

    /// Arguments cozzle puts before the user's. The skip flag is added only for an interactive start
    /// (no subcommand or prompt word first) that has not chosen a permission mode itself.
    #[allow(dead_code)] // Only `cozzle agent-args` launches agents.
    pub fn launch_args(&self, user: &[String], bypass: bool) -> Vec<String> {
        let Some((flags, own)) = self.skip.filter(|_| bypass) else {
            return Vec::new();
        };
        let options = user.iter().take_while(|a| *a != "--");
        let chose = options.clone().any(|a| {
            own.iter()
                .any(|o| a == o || a.strip_prefix(o).is_some_and(|r| r.starts_with('=')))
        });
        let interactive = user.first().is_none_or(|a| a.starts_with('-'));
        if chose || !interactive {
            return Vec::new();
        }
        flags.iter().map(|f| (*f).to_owned()).collect()
    }
}

/// Shell functions that route agent commands through `cozzle agent-args` (see the app's
/// `agent_functions`). Every agent gets one, also where cozzle adds nothing: `agent-args` is where a
/// policy that requires containers refuses the host. Names come from the table, which holds only plain
/// command names.
/// The text is typed into a starting shell, so one helper keeps each wrapper short.
/// None: `shell` does not take these functions. sh and dash go without the names with a hyphen,
/// because dash then rejects the whole line.
#[allow(dead_code)] // app only
pub fn shell_functions(shell: &str) -> Option<String> {
    let plain = match Path::new(shell).file_name()?.to_str()? {
        "zsh" | "bash" => false,
        "sh" | "dash" => true,
        _ => return None,
    };
    let mut out = String::from(
        " __cza() { __ct=0; [ -t 0 ] && [ -t 1 ] && __ct=1; __cz=$(COZZLE_AGENT_TTY=$__ct \"$COZZLE_CLI\" agent-args \"$@\") || __cz='command \"$@\"'; eval \"$__cz\"; };",
    );
    for c in ALL.iter().filter(|c| !(plain && c.id.contains('-'))) {
        out.push_str(&format!(" {0}() {{ __cza {0} \"$@\"; }};", c.id));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_owned()).collect()
    }

    fn id(name: &str, words: &[&str]) -> Option<&'static str> {
        detect(name, &argv(words)).map(|c| c.id)
    }

    #[test]
    fn table_is_well_formed() {
        for (i, c) in ALL.iter().enumerate() {
            // Ids become shell function names and resume lines.
            assert!(
                c.id.chars().all(|ch| ch.is_ascii_lowercase() || ch == '-'),
                "{}",
                c.id
            );
            assert!(ALL[..i].iter().all(|o| o.id != c.id), "{}", c.id);
            assert!(c.names.contains(&c.id) || c.deep.is_some(), "{}", c.id);
            // Resume words are typed into a shell; environment values are quoted by `agent-args`.
            for word in c.resume.iter().chain(c.env.iter().map(|e| &e.0)) {
                assert!(
                    word.chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || "-=_.".contains(ch)),
                    "{word}"
                );
            }
        }
        assert_eq!(of_agent(Agent::Codex).id, CODEX);
        // Every agent named as reporting OSC 7501 is in the table.
        for id in PROGRAM_STATUS {
            assert!(by_id(id).is_some_and(Cli::program_status), "{id}");
        }
        assert!(!by_id(GEMINI).unwrap().program_status());
    }

    #[test]
    fn detects_agents_by_program() {
        assert_eq!(id("claude", &["claude"]), Some(CLAUDE));
        assert_eq!(
            id(
                "2.1.332",
                &["/Users/me/.local/share/claude/versions/2.1.332"]
            ),
            Some(CLAUDE)
        );
        assert_eq!(id("gemini", &["gemini", "-m", "x"]), Some(GEMINI));
        // npm installs run the bin link through node.
        assert_eq!(
            id("node", &["node", "/opt/homebrew/bin/gemini", "--resume"]),
            Some(GEMINI)
        );
        assert_eq!(
            id(
                "node",
                &[
                    "node",
                    "--no-warnings",
                    "/usr/lib/node_modules/@google/gemini-cli/dist/index.js"
                ]
            ),
            Some(GEMINI)
        );
        assert_eq!(id("node", &["gemini --resume latest"]), Some(GEMINI));
        assert_eq!(
            id(
                "Python",
                &["/usr/bin/python3.12", "/Users/me/.local/bin/aider", "x.py"]
            ),
            Some("aider")
        );
        assert_eq!(
            id(
                "node",
                &[
                    "/Users/me/.local/share/cursor-agent/versions/1/node",
                    "/Users/me/.local/share/cursor-agent/versions/1/index.js"
                ]
            ),
            Some("cursor-agent")
        );
        assert_eq!(id("amp", &["/Users/me/.local/bin/amp"]), Some("amp"));
        // A launcher script run by a shell.
        assert_eq!(id("sh", &["/bin/sh", "/tmp/stub/qwen"]), Some("qwen"));
        assert_eq!(id("bash", &["bash", "deploy.sh", "amp"]), None);
        // The word in another program's arguments is not the agent.
        assert_eq!(id("git", &["git", "commit", "-m", "amp"]), None);
        assert_eq!(id("vim", &["vim", "gemini"]), None);
        assert_eq!(id("node", &["node", "server.js", "aider"]), None);
        assert_eq!(id("agent", &["agent"]), None);
        assert_eq!(id("zsh", &["-zsh"]), None);
    }

    #[test]
    fn maps_skip_permissions() {
        let gemini = by_id(GEMINI).unwrap();
        assert_eq!(
            gemini.launch_args(&[], true),
            argv(&["--approval-mode=yolo"])
        );
        assert!(gemini.launch_args(&[], false).is_empty());
        assert!(
            gemini
                .launch_args(&argv(&["--approval-mode", "plan"]), true)
                .is_empty()
        );
        assert!(
            gemini
                .launch_args(&argv(&["--approval-mode=plan"]), true)
                .is_empty()
        );
        assert!(gemini.launch_args(&argv(&["-y"]), true).is_empty());
        // Subcommands and prompt words are left alone.
        assert!(gemini.launch_args(&argv(&["mcp", "list"]), true).is_empty());
        assert_eq!(
            gemini.launch_args(&argv(&["-m", "x", "--", "--yolo"]), true),
            argv(&["--approval-mode=yolo"])
        );
        let crush = by_id("crush").unwrap();
        assert_eq!(crush.launch_args(&[], true), argv(&["--yolo"]));
        assert!(crush.launch_args(&argv(&["--normal"]), true).is_empty());
        assert!(crush.launch_args(&argv(&["--sysadmin"]), true).is_empty());
        let opencode = by_id("opencode").unwrap();
        assert_eq!(opencode.launch_args(&[], true), argv(&["--auto"]));
        assert!(opencode.launch_args(&argv(&["--yolo"]), true).is_empty());
        // Starting with a task is interactive too, and the task is no option.
        let cursor = by_id("cursor-agent").unwrap();
        assert_eq!(
            cursor.launch_args(&argv(&["--", "--yolo"]), true),
            argv(&["--force"])
        );
        assert!(cursor.launch_args(&argv(&["mcp", "list"]), true).is_empty());
        let copilot = by_id("copilot").unwrap();
        assert_eq!(
            copilot.launch_args(&argv(&["--interactive=--yolo"]), true),
            argv(&["--allow-all"])
        );
        // No documented flag, nothing added.
        assert!(by_id("amp").unwrap().launch_args(&[], true).is_empty());
    }

    #[test]
    fn builds_resume_lines_from_the_table() {
        assert_eq!(
            by_id(GEMINI).unwrap().resume_command().as_deref(),
            Some("gemini --resume latest\n")
        );
        assert_eq!(
            by_id("amp").unwrap().resume_command().as_deref(),
            Some("amp threads continue --last\n")
        );
        assert!(by_id("x; rm -rf ~").is_none());
    }

    #[test]
    fn resumes_the_hooked_session_by_id() {
        let line =
            |id: &str, session: Option<&str>| by_id(id).unwrap().resume_session_command(session);
        assert_eq!(
            line(GEMINI, Some("4f1c-2b")).as_deref(),
            Some("gemini --resume 4f1c-2b\n")
        );
        assert_eq!(
            line("copilot", Some("ab_1")).as_deref(),
            Some("copilot --resume=ab_1\n")
        );
        assert_eq!(
            line("opencode", Some("ses_9")).as_deref(),
            Some("opencode --session ses_9\n")
        );
        // An unsafe or missing ID falls back to the latest session.
        assert_eq!(
            line("qwen", Some("x; rm -rf ~")).as_deref(),
            Some("qwen --continue\n")
        );
        assert_eq!(line("qwen", None).as_deref(), Some("qwen --continue\n"));
        // Without a documented option for one session, the latest one continues.
        assert_eq!(
            line("aider", Some("abc")).as_deref(),
            Some("aider --restore-chat-history\n")
        );
        // An agent whose hooks report a session ID can resume it.
        for c in ALL.iter().filter(|c| c.hooks != Hooks::None) {
            assert!(!c.resume_id.is_empty() && !c.resume.is_empty(), "{}", c.id);
        }
    }

    #[test]
    fn wraps_every_agent() {
        // A required container is refused in the wrapper, so an agent without one would run on the host.
        let functions = shell_functions("/opt/homebrew/bin/bash").unwrap();
        for c in ALL {
            assert!(
                functions.contains(&format!(" {0}() {{ __cza {0} ", c.id)),
                "{}",
                c.id
            );
        }
        let plain = shell_functions("/bin/sh").unwrap();
        assert!(
            plain.contains(" claude() {")
                && !plain.contains("-agent()")
                && !plain.contains("-cli()")
        );
        for other in ["/opt/homebrew/bin/fish", "/usr/local/bin/nu", "pwsh", ""] {
            assert!(shell_functions(other).is_none(), "{other}");
        }
    }

    /// One name a shell refuses drops every wrapper on the line, so run the line in each real shell
    /// and call every agent. A stand-in CLI answers; no agent is on this PATH.
    #[cfg(unix)]
    #[test]
    fn every_shell_takes_the_wrappers() {
        use std::{fs, os::unix::fs::PermissionsExt, process::Command};
        let dir = std::env::temp_dir().join(format!("cozzle-wrappers-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let cli = dir.join("cli");
        fs::write(&cli, "#!/bin/sh\necho \"echo $1 $2\"\n").unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
        for shell in ["/bin/dash", "/bin/sh", "/bin/bash", "/bin/zsh"] {
            if !Path::new(shell).exists() {
                continue;
            }
            let sh = shell.ends_with("/sh") || shell.ends_with("/dash");
            let names: Vec<&str> = ALL
                .iter()
                .map(|c| c.id)
                .filter(|id| !(sh && id.contains('-')))
                .collect();
            let calls: String = names.iter().map(|n| format!("{n} x\n")).collect();
            let out = Command::new(shell)
                .arg("-c")
                .arg(format!("{} :\n{calls}", shell_functions(shell).unwrap()))
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("HOME", &dir)
                .env("COZZLE_CLI", &cli)
                .output()
                .unwrap();
            let expected: String = names.iter().map(|n| format!("agent-args {n}\n")).collect();
            assert_eq!(
                String::from_utf8_lossy(&out.stdout),
                expected,
                "{shell}: {out:?}"
            );
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
