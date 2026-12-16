//! Where the agents in `agent_cli::ALL` keep their configuration and sessions, and the readers of
//! their session lists. Claude Code and Codex keep their own readers (`agent_config`, `sessions`).
//!
//! Every file here is untrusted: reads are bounded, only names, titles and times leave this module,
//! and a session ID reaches a shell only through `Session::resume_command`, which checks it.
//! Places come from each agent's documentation or from a run in an empty home folder; the list with
//! versions and dates is in `docs/wiki/AI-Agents.md`.

use std::cmp::Reverse;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::agent_config::{Kind, Tool};
use crate::session_db;
use crate::sessions::{self, Session, VersionCache, head_lines, prompt_title};

/// Sessions read per agent, newest first.
const MAX_SESSIONS: usize = 50;
/// Folder entries looked at in one session folder.
const MAX_ENTRIES: usize = 2000;
/// Bytes read from an index or an old one-document chat.
const MAX_INDEX: u64 = 4 << 20;
/// Bytes read from one session's metadata.
const MAX_META: u64 = 64 << 10;

/// What one documented place holds.
#[derive(Clone, Copy)]
pub enum Find {
    Instructions,
    /// A JSON settings file: its hook events, and the names under this key as MCP servers.
    Settings(&'static str),
    /// A file that only names MCP servers, under this key.
    Mcp(&'static str),
    /// A settings file cozzle lists without looking inside.
    Plain,
    /// Goose's `config.yaml`: the names under `extensions:`.
    Goose,
    /// A folder of hook files in JSON.
    HookFiles,
    /// A folder with one file per item, with this extension.
    Files(Kind, &'static str),
    Rules,
    Skills,
}

pub struct Layout {
    pub id: &'static str,
    /// Places inside the project and the folders above it.
    pub project: &'static [(Find, &'static str)],
    /// Places under the home folder. `.config/` follows `XDG_CONFIG_HOME`.
    pub user: &'static [(Find, &'static str)],
    /// The agent reads `AGENTS.md`. Several agents do, so it is shown but is no evidence for one.
    pub agents_md: bool,
}

use Find::{Files, Goose, HookFiles, Instructions, Mcp, Plain, Rules, Settings, Skills};

pub static LAYOUTS: &[Layout] = &[
    // https://geminicli.com/docs/reference/configuration, /docs/cli/gemini-md, /docs/cli/custom-commands,
    // /docs/core/subagents, /docs/cli/skills
    Layout {
        id: "gemini",
        project: &[
            (Instructions, "GEMINI.md"),
            (Settings("mcpServers"), ".gemini/settings.json"),
            (Files(Kind::Command, "toml"), ".gemini/commands"),
            (Files(Kind::Agent, "md"), ".gemini/agents"),
            (Skills, ".gemini/skills"),
        ],
        user: &[
            (Instructions, ".gemini/GEMINI.md"),
            (Settings("mcpServers"), ".gemini/settings.json"),
            (Files(Kind::Command, "toml"), ".gemini/commands"),
            (Files(Kind::Agent, "md"), ".gemini/agents"),
            (Skills, ".gemini/skills"),
        ],
        agents_md: false,
    },
    // https://opencode.ai/docs/config, /docs/rules, /docs/agents, /docs/commands, /docs/skills
    Layout {
        id: "opencode",
        project: &[
            (Settings("mcp"), "opencode.json"),
            (Settings("mcp"), "opencode.jsonc"),
            (Files(Kind::Command, "md"), ".opencode/commands"),
            (Files(Kind::Command, "md"), ".opencode/command"),
            (Files(Kind::Agent, "md"), ".opencode/agents"),
            (Files(Kind::Agent, "md"), ".opencode/agent"),
            (Skills, ".opencode/skills"),
        ],
        user: &[
            (Instructions, ".config/opencode/AGENTS.md"),
            (Settings("mcp"), ".config/opencode/opencode.json"),
            (Settings("mcp"), ".config/opencode/opencode.jsonc"),
            (Settings("mcp"), ".config/opencode/config.json"),
            (Files(Kind::Command, "md"), ".config/opencode/commands"),
            (Files(Kind::Command, "md"), ".config/opencode/command"),
            (Files(Kind::Agent, "md"), ".config/opencode/agents"),
            (Files(Kind::Agent, "md"), ".config/opencode/agent"),
            (Skills, ".config/opencode/skills"),
        ],
        agents_md: true,
    },
    // https://cursor.com/docs/cli/reference/configuration, /docs/context/rules, /docs/context/mcp, /docs/hooks
    Layout {
        id: "cursor-agent",
        project: &[
            (Instructions, ".cursorrules"),
            (Rules, ".cursor/rules"),
            (Plain, ".cursor/cli.json"),
            (Mcp("mcpServers"), ".cursor/mcp.json"),
            (Settings("mcpServers"), ".cursor/hooks.json"),
            (Files(Kind::Command, "md"), ".cursor/commands"),
            (Files(Kind::Agent, "md"), ".cursor/agents"),
            (Skills, ".cursor/skills"),
        ],
        user: &[
            (Plain, ".cursor/cli-config.json"),
            (Mcp("mcpServers"), ".cursor/mcp.json"),
            (Settings("mcpServers"), ".cursor/hooks.json"),
            (Files(Kind::Command, "md"), ".cursor/commands"),
            (Files(Kind::Agent, "md"), ".cursor/agents"),
            (Skills, ".cursor/skills"),
        ],
        agents_md: true,
    },
    // https://ampcode.com/manual
    Layout {
        id: "amp",
        project: &[
            (Settings("amp.mcpServers"), ".amp/settings.json"),
            (Settings("amp.mcpServers"), ".amp/settings.jsonc"),
        ],
        user: &[
            (Instructions, ".config/amp/AGENTS.md"),
            (Settings("amp.mcpServers"), ".config/amp/settings.json"),
            (Settings("amp.mcpServers"), ".config/amp/settings.jsonc"),
            (Skills, ".config/amp/skills"),
        ],
        agents_md: true,
    },
    // https://aider.chat/docs/config/aider_conf.html, /docs/config/adv-model-settings.html
    Layout {
        id: "aider",
        project: &[
            (Plain, ".aider.conf.yml"),
            (Plain, ".aider.model.settings.yml"),
        ],
        user: &[
            (Plain, ".aider.conf.yml"),
            (Plain, ".aider.model.settings.yml"),
        ],
        agents_md: false,
    },
    // https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-config-dir-reference,
    // /copilot/reference/hooks-configuration, /copilot/reference/custom-agents-configuration
    Layout {
        id: "copilot",
        project: &[
            (Instructions, ".github/copilot-instructions.md"),
            (Rules, ".github/instructions"),
            (Files(Kind::Agent, "md"), ".github/agents"),
            (Skills, ".github/skills"),
            (HookFiles, ".github/hooks"),
            (Settings("mcpServers"), ".github/copilot/settings.json"),
        ],
        user: &[
            (Instructions, ".copilot/copilot-instructions.md"),
            (Settings("mcpServers"), ".copilot/settings.json"),
            (Mcp("mcpServers"), ".copilot/mcp-config.json"),
            (Files(Kind::Agent, "md"), ".copilot/agents"),
            (Skills, ".copilot/skills"),
            (HookFiles, ".copilot/hooks"),
        ],
        agents_md: true,
    },
    // https://github.com/QwenLM/qwen-code/blob/main/docs/users/configuration/settings.md
    Layout {
        id: "qwen",
        project: &[
            (Instructions, "QWEN.md"),
            (Settings("mcpServers"), ".qwen/settings.json"),
            (Files(Kind::Command, "md"), ".qwen/commands"),
            (Files(Kind::Agent, "md"), ".qwen/agents"),
            (Skills, ".qwen/skills"),
        ],
        user: &[
            (Instructions, ".qwen/QWEN.md"),
            (Settings("mcpServers"), ".qwen/settings.json"),
            (Files(Kind::Command, "md"), ".qwen/commands"),
            (Files(Kind::Agent, "md"), ".qwen/agents"),
            (Skills, ".qwen/skills"),
        ],
        agents_md: true,
    },
    // https://goose-docs.ai/docs/guides/config-files, /docs/guides/context-engineering/using-goosehints
    Layout {
        id: "goose",
        project: &[(Instructions, ".goosehints")],
        user: &[
            (Instructions, ".config/goose/.goosehints"),
            (Goose, ".config/goose/config.yaml"),
        ],
        agents_md: true,
    },
    // https://crush.charm.land/reference/configuration
    Layout {
        id: "crush",
        project: &[
            (Instructions, "CRUSH.md"),
            (Settings("mcp"), "crush.json"),
            (Settings("mcp"), ".crush.json"),
            (Skills, ".crush/skills"),
        ],
        user: &[
            (Settings("mcp"), ".config/crush/crush.json"),
            (Skills, ".config/crush/skills"),
        ],
        agents_md: true,
    },
    // https://kiro.dev/docs/cli/reference/settings, /docs/cli/steering, /docs/cli/custom-agents
    Layout {
        id: "kiro-cli",
        project: &[
            (Rules, ".kiro/steering"),
            (Mcp("mcpServers"), ".kiro/settings/mcp.json"),
            (Files(Kind::Agent, "json"), ".kiro/agents"),
            (Skills, ".kiro/skills"),
        ],
        user: &[
            (Rules, ".kiro/steering"),
            (Plain, ".kiro/settings/cli.json"),
            (Mcp("mcpServers"), ".kiro/settings/mcp.json"),
            (Files(Kind::Agent, "json"), ".kiro/agents"),
            (Skills, ".kiro/skills"),
        ],
        agents_md: true,
    },
];

/// The user's folders, with the overrides the agents follow.
pub struct Homes {
    pub home: PathBuf,
    config: PathBuf,
    data: PathBuf,
    copilot: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    /// Whether the user trusts a project folder.
    trusted: fn(&Path) -> bool,
}

impl Homes {
    pub fn new() -> Option<Self> {
        let home = sessions::home_dir()?;
        let or = |var: &str, rel: &str| {
            std::env::var_os(var)
                .filter(|d| !d.is_empty())
                .map_or_else(|| home.join(rel), PathBuf::from)
        };
        Some(Self {
            config: or("XDG_CONFIG_HOME", ".config"),
            data: or("XDG_DATA_HOME", ".local/share"),
            copilot: or("COPILOT_HOME", ".copilot"),
            claude: sessions::claude_dir(&home),
            codex: sessions::codex_dir(&home),
            trusted: crate::lsp::folder_trusted,
            home,
        })
    }

    /// Every folder at its usual place under `home`.
    #[cfg(test)]
    pub fn plain(home: &Path) -> Self {
        Self {
            home: home.to_owned(),
            config: home.join(".config"),
            data: home.join(".local/share"),
            copilot: home.join(".copilot"),
            claude: home.join(".claude"),
            codex: home.join(".codex"),
            trusted: |_| true,
        }
    }

    /// The real path of a `Layout::user` place.
    pub fn place(&self, rel: &str) -> PathBuf {
        for (prefix, dir) in [(".config/", &self.config), (".local/share/", &self.data), (".copilot/", &self.copilot)] {
            if let Some(rest) = rel.strip_prefix(prefix) {
                return dir.join(rest);
            }
        }
        self.home.join(rel)
    }
}

/// Sessions of every agent started in `roots`, newest first.
pub fn load(roots: &[PathBuf]) -> Vec<Session> {
    let mut all = sessions::load(roots);
    if let Some(homes) = Homes::new() {
        all.extend(load_from(&homes, roots));
    }
    all.sort_by_key(|s| Reverse(s.modified));
    all
}

fn load_from(homes: &Homes, roots: &[PathBuf]) -> Vec<Session> {
    let mut all = Vec::new();
    for read in [gemini, qwen, copilot, cursor, opencode, goose, crush, aider] {
        let mut of = read(homes, roots);
        of.sort_by_key(|s| Reverse(s.modified));
        of.truncate(MAX_SESSIONS);
        all.extend(of);
    }
    all
}

/// When each agent last wrote a session on this computer (Crush and Aider keep theirs in the project).
/// Looks only at names and times, so it can run every few seconds.
pub fn last_used(homes: &Homes, root: &Path) -> Vec<(Tool, SystemTime)> {
    let under = |dir: PathBuf, sub: &str| {
        entries(&dir)
            .into_iter()
            .filter_map(|e| newest(&e.join(sub)))
            .max()
    };
    let database = |path: PathBuf| {
        let wal = path.with_extension("db-wal");
        stamp(&path).max(stamp(&path).and(stamp(&wal)))
    };
    [
        ("claude", newest(&homes.claude.join("projects"))),
        ("codex", newest(&homes.codex.join("sessions")).and_then(|_| last_day(&homes.codex.join("sessions")))),
        ("gemini", under(homes.home.join(".gemini/tmp"), "chats")),
        ("qwen", under(homes.home.join(".qwen/projects"), "chats")),
        ("copilot", newest(&homes.copilot.join("session-state"))),
        (
            "cursor-agent",
            under(homes.home.join(".cursor/chats"), "")
                .max(under(homes.home.join(".cursor/projects"), "agent-transcripts")),
        ),
        ("opencode", database(homes.data.join("opencode/opencode.db"))),
        ("goose", database(homes.data.join("goose/sessions/sessions.db"))),
        ("crush", database(root.join(".crush/crush.db"))),
        ("aider", stamp(&root.join(AIDER_HISTORY))),
    ]
    .into_iter()
    .filter_map(|(id, at)| Some((Tool(id), at?)))
    .collect()
}

fn stamp(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

/// Entries of a folder, without hidden ones.
fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .take(MAX_ENTRIES)
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect()
}

/// The newest change among a folder's entries. `None` for an empty or missing folder.
fn newest(dir: &Path) -> Option<SystemTime> {
    entries(dir).iter().filter_map(|p| stamp(p)).max()
}

/// Codex keeps `sessions/YYYY/MM/DD`: the newest change in the last day that has sessions.
fn last_day(dir: &Path) -> Option<SystemTime> {
    let mut dir = dir.to_owned();
    for _ in 0..3 {
        dir = entries(&dir).into_iter().max()?;
    }
    newest(&dir)
}

/// The newest `MAX_SESSIONS` of `files` with their times.
fn recent(files: impl IntoIterator<Item = PathBuf>) -> Vec<(SystemTime, PathBuf)> {
    let mut files: Vec<_> = files
        .into_iter()
        .filter_map(|p| Some((stamp(&p)?, p)))
        .collect();
    files.sort_by_key(|(at, _)| Reverse(*at));
    files.truncate(MAX_SESSIONS);
    files
}

/// The first `max` bytes of a regular file (a pipe or a device would block or never end).
fn read_small(path: &Path, max: u64) -> Option<String> {
    use std::io::Read;
    if !path.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(max)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn small_json(path: &Path, max: u64) -> Option<Value> {
    serde_json::from_str(&read_small(path, max)?).ok()
}

fn at_millis(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_millis(millis))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// A session when `cwd` is inside one of the open projects.
fn session(
    agent: &'static str,
    roots: &[PathBuf],
    cwd: PathBuf,
    id: String,
    title: String,
    modified: SystemTime,
) -> Option<Session> {
    let root = roots.iter().find(|root| cwd.starts_with(root))?;
    Some(Session {
        agent,
        title,
        workspace: sessions::workspace_name(root),
        branch: None,
        modified,
        messages: None,
        id,
        cwd,
    })
}

/// The text of a Gemini-style message: a string, or parts with `text`.
fn parts_text(content: &Value) -> Option<&str> {
    content.as_str().or_else(|| {
        content
            .as_array()?
            .iter()
            .find_map(|part| part["text"].as_str())
    })
}

/// `~/.gemini/projects.json` maps folders to names; a chat is `tmp/<name>/chats/session-*.jsonl`, whose
/// first line has the ID (0.73). Older versions write one JSON document (`.json`).
fn gemini(homes: &Homes, roots: &[PathBuf]) -> Vec<Session> {
    static READ: VersionCache<Option<(String, String)>> = VersionCache::new();
    let dir = homes.home.join(".gemini");
    let projects = small_json(&dir.join("projects.json"), MAX_INDEX).unwrap_or_default();
    let mut out = Vec::new();
    for (cwd, name) in projects["projects"].as_object().into_iter().flatten() {
        let cwd = PathBuf::from(cwd);
        // The name becomes a path part, so it must be a plain one.
        let Some(name) = name.as_str().filter(|n| plain_name(n)) else {
            continue;
        };
        if !roots.iter().any(|root| cwd.starts_with(root)) {
            continue;
        }
        let chats = entries(&dir.join("tmp").join(name).join("chats"));
        for (at, path) in recent(chats.into_iter().filter(|p| p.is_file())) {
            let Ok(meta) = fs::metadata(&path) else { continue };
            if let Some((id, title)) = READ.get(&path, &meta, || gemini_chat(&path)) {
                out.extend(session("gemini", roots, cwd.clone(), id, title, at));
            }
        }
    }
    out
}

fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':'])
}

fn gemini_chat(path: &Path) -> Option<(String, String)> {
    let lines = if path.extension().is_some_and(|e| e == "json") {
        let mut chat = small_json(path, MAX_INDEX)?;
        // Indexing a document that is no object would panic here.
        let messages = chat.get_mut("messages").map(Value::take).unwrap_or_default();
        std::iter::once(chat)
            .chain(messages.as_array().cloned().unwrap_or_default())
            .collect()
    } else {
        head_lines(path)
    };
    let head = lines.first()?;
    if head["kind"] == "subagent" {
        return None;
    }
    let title = lines
        .iter()
        .filter(|v| v["type"] == "user")
        .find_map(|v| prompt_title(parts_text(&v["content"])?))?;
    Some((head["sessionId"].as_str()?.to_owned(), title))
}

/// The folder of the Gemini CLI chats started in `cwd`.
pub fn gemini_chats(homes: &Homes, cwd: &Path) -> Option<PathBuf> {
    let dir = homes.home.join(".gemini");
    let projects = small_json(&dir.join("projects.json"), MAX_INDEX)?;
    let name = projects["projects"][cwd.to_str()?].as_str().filter(|n| plain_name(n))?;
    Some(dir.join("tmp").join(name).join("chats"))
}

/// The folder of the Qwen Code chats started in `cwd`.
pub fn qwen_chats(homes: &Homes, cwd: &Path) -> PathBuf {
    sessions::project_dir_in(&homes.home.join(".qwen/projects"), cwd).join("chats")
}

/// `~/.qwen/projects/<folder with '-'>/chats/<session>.jsonl`, with the title in `<session>.title.json`.
fn qwen(homes: &Homes, roots: &[PathBuf]) -> Vec<Session> {
    static READ: VersionCache<Option<(PathBuf, Option<String>)>> = VersionCache::new();
    let mut out = Vec::new();
    for root in roots {
        let chats = entries(&qwen_chats(homes, root));
        let records = chats
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "jsonl") && p.is_file());
        for (at, path) in recent(records) {
            let Ok(meta) = fs::metadata(&path) else { continue };
            let found = READ.get(&path, &meta, || {
                let head = head_lines(&path);
                let cwd = head.iter().find_map(|v| v["cwd"].as_str())?.into();
                let title = head
                    .iter()
                    .filter(|v| v["type"] == "user")
                    .find_map(|v| prompt_title(parts_text(v.pointer("/message/parts")?)?));
                Some((cwd, title))
            });
            let Some((cwd, first)) = found else { continue };
            let named = small_json(&path.with_extension("title.json"), MAX_META)
                .and_then(|v| prompt_title(v["displayName"].as_str()?));
            let (Some(title), Some(id)) = (named.or(first), path.file_stem()) else {
                continue;
            };
            out.extend(session("qwen", roots, cwd, id.to_string_lossy().into_owned(), title, at));
        }
    }
    out
}

/// `session-state/<id>/workspace.yaml`: one `key: value` per line.
fn copilot(homes: &Homes, roots: &[PathBuf]) -> Vec<Session> {
    let states = entries(&homes.copilot.join("session-state"));
    states
        .into_iter()
        .filter_map(|dir| {
            let path = dir.join("workspace.yaml");
            let text = read_small(&path, MAX_META)?;
            let field = |key: &str| {
                text.lines()
                    .find_map(|l| l.strip_prefix(key)?.strip_prefix(": "))
                    .map(|v| v.trim().trim_matches(['"', '\'']))
                    .filter(|v| !v.is_empty() && *v != "null")
            };
            // A session without a prompt has no name and nothing to resume.
            let title = field("name").or_else(|| field("summary")).and_then(prompt_title)?;
            let at = field("updated_at")
                .and_then(sessions::parse_time)
                .max(stamp(&dir.join("events.jsonl")))?;
            let cwd = PathBuf::from(field("cwd")?);
            let found = session("copilot", roots, cwd, field("id")?.to_owned(), title, at)?;
            Some(Session {
                branch: field("branch").map(str::to_owned),
                ..found
            })
        })
        .collect()
}

/// `~/.cursor/chats/<hash of the folder>/<chat>/meta.json`, written by the CLI since 2026.
fn cursor(homes: &Homes, roots: &[PathBuf]) -> Vec<Session> {
    let chats = entries(&homes.home.join(".cursor/chats"))
        .iter()
        .flat_map(|dir| entries(dir))
        .take(MAX_ENTRIES)
        .collect::<Vec<_>>();
    chats
        .into_iter()
        .filter_map(|dir| {
            let path = dir.join("meta.json");
            let meta = small_json(&path, MAX_META)?;
            if meta["isSubagent"] == true || meta["hasConversation"] != true {
                return None;
            }
            let at = meta["updatedAtMs"].as_u64().map(at_millis).or_else(|| stamp(&path))?;
            session(
                "cursor-agent",
                roots,
                meta["cwd"].as_str()?.into(),
                dir.file_name()?.to_string_lossy().into_owned(),
                prompt_title(meta["title"].as_str()?)?,
                at,
            )
        })
        .collect()
}

fn opencode(homes: &Homes, roots: &[PathBuf]) -> Vec<Session> {
    session_db::rows(
        &homes.data.join("opencode"),
        "opencode.db",
        "session",
        "substr(id, 1, 100) as id, substr(title, 1, 200) as title, \
         substr(directory, 1, 4096) as directory, time_updated",
        "where parent_id is null and time_archived is null order by time_updated desc",
    )
    .iter()
    .filter_map(|row| {
        session(
            "opencode",
            roots,
            row["directory"].as_str()?.into(),
            row["id"].as_str()?.to_owned(),
            prompt_title(row["title"].as_str()?)?,
            at_millis(row["time_updated"].as_u64()?),
        )
    })
    .collect()
}

fn goose(homes: &Homes, roots: &[PathBuf]) -> Vec<Session> {
    session_db::rows(
        &homes.data.join("goose"),
        "sessions/sessions.db",
        "sessions",
        "substr(id, 1, 100) as id, substr(name, 1, 200) as name, \
         substr(description, 1, 200) as description, \
         substr(working_dir, 1, 4096) as working_dir, substr(updated_at, 1, 40) as updated_at",
        "where session_type = 'user' order by updated_at desc",
    )
    .iter()
    .filter_map(|row| {
        let text = |key: &str| row[key].as_str().and_then(prompt_title);
        session(
            "goose",
            roots,
            row["working_dir"].as_str()?.into(),
            row["id"].as_str()?.to_owned(),
            text("name").or_else(|| text("description"))?,
            // `2026-12-16 09:00:00`, in UTC.
            sessions::parse_time(&row["updated_at"].as_str()?.replacen(' ', "T", 1))?,
        )
    })
    .collect()
}

/// Crush keeps its sessions only in the project (`.crush/crush.db`). A cloned repository can bring
/// its own file, so it is read only in a folder the user trusts. Its times are in seconds.
fn crush(homes: &Homes, roots: &[PathBuf]) -> Vec<Session> {
    let read = |root: &PathBuf| {
        session_db::rows(
            root,
            ".crush/crush.db",
            "sessions",
            "substr(id, 1, 100) as id, substr(title, 1, 200) as title, message_count, updated_at",
            "where parent_session_id is null order by updated_at desc",
        )
        .iter()
        .filter_map(|row| {
            let found = session(
                "crush",
                roots,
                root.clone(),
                row["id"].as_str()?.to_owned(),
                prompt_title(row["title"].as_str()?)?,
                at_millis(row["updated_at"].as_u64()?.saturating_mul(1000)),
            )?;
            Some(Session {
                messages: row["message_count"].as_u64().map(|n| n as usize),
                ..found
            })
        })
        .collect::<Vec<_>>()
    };
    roots
        .iter()
        .filter(|root| (homes.trusted)(root))
        .flat_map(read)
        .collect()
}

const AIDER_HISTORY: &str = ".aider.chat.history.md";

/// Aider has one history per project and no session IDs: one row that continues it, titled with the
/// first prompt (`#### `) in the file's last part.
fn aider(_: &Homes, roots: &[PathBuf]) -> Vec<Session> {
    use std::io::{Read, Seek, SeekFrom};
    let tail = |path: &Path| {
        let mut file = fs::File::open(path).ok()?;
        let len = file.metadata().ok()?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(64 << 10))).ok()?;
        let mut bytes = Vec::new();
        file.take(64 << 10).read_to_end(&mut bytes).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    roots
        .iter()
        .filter_map(|root| {
            // A link to a file outside the project must not show that file's text.
            let path = session_db::inside(root, AIDER_HISTORY)?;
            let text = tail(&path)?;
            let title = text
                .lines()
                .rev()
                .find_map(|l| prompt_title(l.strip_prefix("#### ")?))?;
            session("aider", roots, root.clone(), String::new(), title, stamp(&path)?)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("cozzle-agent-files-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, rel: &str, text: &str) {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text.replace("{ROOT}", "/work/shop")).unwrap();
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(rel: &str) -> String {
        sessions::fixtures::text(rel)
    }

    fn roots() -> Vec<PathBuf> {
        vec!["/work/shop".into()]
    }

    /// (agent, id, title, resume line) of every session found.
    fn found(home: &Temp, roots: &[PathBuf]) -> Vec<(&'static str, String, String, Option<String>)> {
        load_from(&Homes::plain(&home.0), roots)
            .iter()
            .map(|s| (s.agent, s.id.clone(), s.title.clone(), s.resume_command()))
            .collect()
    }

    #[test]
    fn every_agent_without_its_own_reader_has_a_layout() {
        for cli in crate::agent_cli::ALL.iter().filter(|c| c.deep.is_none()) {
            assert!(LAYOUTS.iter().any(|l| l.id == cli.id), "{}", cli.id);
        }
        assert_eq!(LAYOUTS.len(), crate::agent_cli::ALL.len() - 2);
    }

    /// The fixtures are sessions recorded with Gemini CLI 0.73.0, Qwen Code 0.30.2 and Copilot CLI
    /// 1.0.127 against a stand-in model, with the paths replaced.
    #[test]
    fn contract_recorded_session_files() {
        recorded("recorded", |jsonl| jsonl);
        recorded("recorded-unknowns", |jsonl| sessions::fixtures::with_unknowns(&jsonl));
    }

    fn recorded(name: &str, change: impl Fn(String) -> String) {
        let home = Temp::new(name);
        home.write(".gemini/projects.json", r#"{"projects":{"{ROOT}":"shop","/other":"../x"}}"#);
        home.write(".gemini/tmp/shop/chats/session-1.jsonl", &change(fixture("gemini/chat.jsonl")));
        // A subagent's chat is in a folder of its own; one at the top level is still no session.
        home.write(
            ".gemini/tmp/shop/chats/session-2.jsonl",
            &change(fixture("gemini/chat.jsonl").replace("\"main\"", "\"subagent\"")),
        );
        home.write(".qwen/projects/-work-shop/chats/2f19efc8.jsonl", &change(fixture("qwen/chat.jsonl")));
        home.write(
            ".copilot/session-state/693b860b/workspace.yaml",
            &format!("future_field: 1\n{}", fixture("copilot/workspace.yaml")),
        );
        assert_eq!(
            found(&home, &roots()),
            [
                (
                    "gemini",
                    "03d3f91e-2d18-4db0-876c-bd735860b278".to_owned(),
                    "Check the example".to_owned(),
                    Some("gemini --resume 03d3f91e-2d18-4db0-876c-bd735860b278\n".to_owned())
                ),
                (
                    "qwen",
                    "2f19efc8".to_owned(),
                    "Check the example".to_owned(),
                    Some("qwen --resume 2f19efc8\n".to_owned())
                ),
                (
                    "copilot",
                    "693b860b-3018-48f4-820e-fb9ce58df27d".to_owned(),
                    "Check the example".to_owned(),
                    Some("copilot --resume=693b860b-3018-48f4-820e-fb9ce58df27d\n".to_owned())
                ),
            ]
        );
        // Another project sees none of them, and each store dates its agent.
        assert!(found(&home, &["/work/other".into()]).is_empty());
        let used: Vec<_> = last_used(&Homes::plain(&home.0), Path::new("/work/shop"))
            .into_iter()
            .map(|(tool, _)| tool.0)
            .collect();
        assert_eq!(used, ["gemini", "qwen", "copilot"]);
    }

    #[test]
    fn reads_cursor_chats_and_the_aider_history() {
        let home = Temp::new("cursor");
        let meta = |title: &str, extra: &str| {
            format!(
                r#"{{"schemaVersion":1,"createdAtMs":1,"hasConversation":true,"title":"{title}","updatedAtMs":1797352169051,"cwd":"{{ROOT}}"{extra}}}"#
            )
        };
        home.write(".cursor/chats/7b52/aaaa-1/meta.json", &meta("Fix the cart", ""));
        home.write(".cursor/chats/7b52/aaaa-2/meta.json", &meta("Child", r#","isSubagent":true"#));
        assert_eq!(
            found(&home, &roots()),
            [(
                "cursor-agent",
                "aaaa-1".to_owned(),
                "Fix the cart".to_owned(),
                Some("cursor-agent --resume=aaaa-1\n".to_owned())
            )]
        );
        let project = Temp::new("aider");
        project.write(AIDER_HISTORY, "# aider chat started at 2026-12-01\n\n#### add a test\n\nDone.\n");
        assert_eq!(
            found(&Temp::new("empty"), std::slice::from_ref(&project.0)),
            [(
                "aider",
                String::new(),
                "add a test".to_owned(),
                Some("aider --restore-chat-history\n".to_owned())
            )]
        );
    }

    /// The tables carry the columns the readers use, as OpenCode 1.19.6, Goose and Crush create them.
    #[test]
    fn reads_sqlite_session_lists() {
        let home = Temp::new("sqlite");
        let project = Temp::new("sqlite-project");
        let root = project.0.clone();
        let make = |path: PathBuf, sql: &str| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::process::Command::new("sqlite3")
                .arg(path)
                .arg(sql.replace("{ROOT}", &root.to_string_lossy()))
                .status()
                .is_ok_and(|s| s.success())
        };
        if !make(
            home.0.join(".local/share/opencode/opencode.db"),
            "create table session(id, parent_id, title, directory, time_updated, time_archived);
             insert into session values('ses_1', null, 'Fix it', '{ROOT}', 3000, null);
             insert into session values('ses_2', 'ses_1', 'Child', '{ROOT}', 2000, null);
             insert into session values('ses_3', null, 'Elsewhere', '/other', 2000, null);
             insert into session values('x; rm -rf ~', null, 'Crafted', '{ROOT}', 1000, null);",
        ) {
            return; // No `sqlite3` here: the list stays empty, as documented.
        }
        make(
            home.0.join(".local/share/goose/sessions/sessions.db"),
            "create table sessions(id, name, description, session_type, working_dir, updated_at);
             insert into sessions values('20261216_1', 'Goose chat', '', 'user', '{ROOT}', '2026-12-16 01:02:03');
             insert into sessions values('20261216_2', 'Part', '', 'sub_agent', '{ROOT}', '2026-12-16 01:02:03');",
        );
        make(
            root.join(".crush/crush.db"),
            "create table sessions(id, parent_session_id, title, message_count, updated_at);
             insert into sessions values('c-1', null, 'Crush chat', 4, 1797352169);",
        );
        let of = found(&home, std::slice::from_ref(&root));
        let short: Vec<_> = of.iter().map(|(a, _, t, r)| (*a, t.as_str(), r.as_deref())).collect();
        assert_eq!(
            short,
            [
                ("opencode", "Fix it", Some("opencode --session ses_1\n")),
                // An ID the shell could misread is listed but not resumable.
                ("opencode", "Crafted", None),
                ("goose", "Goose chat", Some("goose session -r --session-id 20261216_1\n")),
                ("crush", "Crush chat", Some("crush --session c-1\n")),
            ]
        );
        // A database from a folder the user does not trust is not opened.
        let homes = Homes { trusted: |_| false, ..Homes::plain(&home.0) };
        assert!(crush(&homes, std::slice::from_ref(&root)).is_empty());
    }

    #[test]
    fn broken_files_are_skipped() {
        let home = Temp::new("broken");
        home.write(".gemini/projects.json", "{");
        home.write(".qwen/projects/-work-shop/chats/a.jsonl", "not json\n{\"type\":\"user\"}\n");
        home.write(".copilot/session-state/a/workspace.yaml", "\u{0}: :\nname:\n");
        home.write(".cursor/chats/a/b/meta.json", "[]");
        home.write(".local/share/opencode/opencode.db", "not a database");
        assert!(found(&home, &roots()).is_empty());
    }

    mod prop_tests {
        use super::*;
        use proptest::{collection::vec, prelude::*, sample::select};

        /// JSON built from the field names and values the readers look for, in any wrong place.
        fn record() -> impl Strategy<Value = Value> {
            const KEYS: &[&str] = &[
                "sessionId", "kind", "type", "content", "text", "messages", "message", "parts", "cwd",
                "projects", "title", "displayName", "updatedAtMs", "hasConversation", "/work/shop",
            ];
            let leaf = prop_oneof![
                Just(Value::Null),
                any::<bool>().prop_map(Value::from),
                any::<u64>().prop_map(Value::from),
                select(&["user", "shop", "/work/shop"][..]).prop_map(Value::from),
                "[ -~가\u{0}]{0,12}".prop_map(Value::from),
            ];
            leaf.prop_recursive(4, 24, 5, |inner| {
                prop_oneof![
                    vec(inner.clone(), 0..4).prop_map(Value::from),
                    vec((select(KEYS), inner), 0..6).prop_map(|fields| {
                        Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
                    }),
                ]
            })
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]

            /// Session files are written by other programs and may hold anything.
            #[test]
            fn session_files_never_panic(records in vec(record(), 1..4), text in "[ -~가\n]{0,80}") {
                let home = Temp::new("prop");
                let project = Temp::new("prop-project");
                let jsonl: String = records.iter().map(|r| format!("{r}\n")).collect();
                let json = records[0].to_string();
                home.write(".gemini/projects.json", r#"{"projects":{"{ROOT}":"shop"}}"#);
                home.write(".gemini/tmp/shop/chats/session-1.jsonl", &jsonl);
                home.write(".gemini/tmp/shop/chats/session-2.json", &json);
                home.write(".qwen/projects/-work-shop/chats/a.jsonl", &jsonl);
                home.write(".qwen/projects/-work-shop/chats/a.title.json", &json);
                home.write(".copilot/session-state/a/workspace.yaml", &format!("cwd: {text}\nname: {text}"));
                home.write(".cursor/chats/a/b/meta.json", &json);
                project.write(AIDER_HISTORY, &format!("#### {text}"));
                found(&home, &["/work/shop".into(), project.0.clone()]);
                // The index itself may be anything too.
                home.write(".gemini/projects.json", &json);
                found(&home, &roots());
            }
        }
    }
}
