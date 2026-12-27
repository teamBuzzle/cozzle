//! Finds the configuration each agent reads in a workspace: instructions, settings, skills, commands,
//! rules, MCP servers and plugins. Claude Code and Codex are read here; the other agents' places come
//! from `agent_files::LAYOUTS`.
//!
//! Only names, descriptions and counts leave this module. Values that can hold secrets (a setting's
//! `env`, an MCP server's command, `env` or headers) are never shown.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::agent_cli;
use crate::agent_files::{Find, Homes, LAYOUTS};
use crate::i18n::tr_args;

/// 설명으로 보일 글자 수.
const DETAIL_CHARS: usize = 140;
/// 앞부분만 읽는다. 머리말(frontmatter)과 첫 줄이면 충분하다.
const HEAD_BYTES: u64 = 8 * 1024;
/// A settings file is read up to here; a longer one is cut, so it does not parse and is skipped.
const MAX_JSON: u64 = 32 << 20;
/// Entries looked at in one folder.
const MAX_ENTRIES: usize = 2000;
/// 하위 폴더의 지침 파일을 찾을 깊이와 살펴볼 폴더 수.
const WALK_DEPTH: usize = 3;
const WALK_DIRS: usize = 2000;
const SKIP_DIRS: &[&str] = &["node_modules", "target", "dist", "build", "vendor", "out"];

/// An agent, by its ID in `agent_cli::ALL`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Tool(pub &'static str);

impl Tool {
    pub const CLAUDE: Tool = Tool(agent_cli::CLAUDE);
    pub const CODEX: Tool = Tool(agent_cli::CODEX);

    /// The agent's name as the panel's tabs show it: without the words every command line tool shares.
    pub fn label(self) -> &'static str {
        let label = agent_cli::by_id(self.0).map_or(self.0, |cli| cli.label);
        let label = label.strip_prefix("GitHub ").unwrap_or(label);
        label.strip_suffix(" CLI").unwrap_or(label)
    }
}

/// 화면에 보이는 묶음 순서대로 둔다.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Kind {
    Instructions,
    Settings,
    Skill,
    Command,
    Prompt,
    Agent,
    OutputStyle,
    Workflow,
    Memory,
    Rule,
    Mcp,
    Plugin,
    /// 구성 탭에만 쓴다(`load_panel`). 설정 파일 하나의 사건 하나가 한 줄이다.
    Hook,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Instructions => "instructions",
            Kind::Settings => "settings",
            Kind::Skill => "skill",
            Kind::Command => "command",
            Kind::Prompt => "prompt",
            Kind::Agent => "agent",
            Kind::OutputStyle => "output-style",
            Kind::Workflow => "workflow",
            Kind::Memory => "agent-memory",
            Kind::Rule => "rule",
            Kind::Mcp => "mcp",
            Kind::Plugin => "plugin",
            Kind::Hook => "hook",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Scope {
    /// 워크스페이스 폴더와 그 아래.
    Project,
    /// 워크스페이스를 담은 위 폴더.
    Parent,
    /// 홈의 `~/.claude`·`~/.codex`.
    User,
    /// 관리자가 깐 정책 설정. 사용자 설정보다 앞선다.
    Managed,
    /// 켜 둔 Claude Code 플러그인이 가져온 것. 구성 탭에만 쓴다(`load_panel`).
    Plugin,
}

impl Scope {
    fn key(self) -> &'static str {
        match self {
            Scope::Project => "project",
            Scope::Parent => "parent",
            Scope::User => "user",
            Scope::Managed => "managed",
            Scope::Plugin => "plugin",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub tool: Tool,
    pub kind: Kind,
    pub scope: Scope,
    pub name: String,
    pub detail: String,
    /// 누르면 여는 파일.
    pub path: PathBuf,
}

impl Item {
    pub fn to_json(&self) -> Value {
        json!({
            "tool": self.tool.0,
            "kind": self.kind.key(),
            "scope": self.scope.key(),
            "name": self.name,
            "detail": self.detail,
            "path": self.path.display().to_string(),
        })
    }
}

/// 사용자 전역 구성 자리. Claude Code·Codex처럼 `CLAUDE_CONFIG_DIR`·`CODEX_HOME`을 따른다.
struct UserDirs {
    home: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    /// 사용자 범위 MCP 서버가 적힌 `.claude.json`.
    claude_json: PathBuf,
    managed: Vec<PathBuf>,
    /// The Claude Code used last is older than `AGENTS_MD_SINCE`.
    is_claude_old: bool,
    /// The other agents' folders.
    others: Homes,
}

#[cfg(test)]
impl UserDirs {
    fn plain(home: &Path) -> Self {
        Self {
            home: home.to_owned(),
            claude: home.join(".claude"),
            codex: home.join(".codex"),
            claude_json: home.join(".claude.json"),
            managed: Vec::new(),
            is_claude_old: false,
            others: Homes::plain(home),
        }
    }
}

/// `cozzle agent config`가 내보내는 목록. 모양을 바꾸면 에이전트가 읽는 출력이 바뀐다.
pub fn load(root: &Path) -> Vec<Item> {
    load_with(root, user_dirs().as_ref(), false)
}

/// 구성 탭이 보이는 목록. `load`에 사건별 훅과 켜 둔 플러그인의 스킬·명령·서브에이전트·MCP·훅을 더한다.
pub fn load_panel(root: &Path) -> Vec<Item> {
    load_with(root, user_dirs().as_ref(), true)
}

fn user_dirs() -> Option<UserDirs> {
    Homes::new().map(|others| {
        let home = others.home.clone();
        let config = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty());
        let claude = crate::sessions::claude_dir(&home);
        UserDirs {
            claude_json: if config.is_some() {
                claude.join(".claude.json")
            } else {
                home.join(".claude.json")
            },
            codex: crate::sessions::codex_dir(&home),
            claude,
            managed: crate::sessions::claude_managed_settings(),
            is_claude_old: crate::usage::claude_version().is_some_and(|version| version < AGENTS_MD_SINCE),
            home,
            others,
        }
    })
}

#[cfg(test)]
fn load_with_home(root: &Path, home: Option<&Path>, panel: bool) -> Vec<Item> {
    load_with(root, home.map(UserDirs::plain).as_ref(), panel)
}

fn load_with(root: &Path, dirs: Option<&UserDirs>, panel: bool) -> Vec<Item> {
    let home = dirs.map(|d| d.home.as_path());
    let mut out = Out {
        root: root.to_owned(),
        home: home.map(Path::to_owned),
        items: Vec::new(),
        panel,
    };
    // 워크스페이스와 그 위 폴더들. 홈 폴더의 `.claude`·`.codex`는 사용자 전역으로 따로 읽는다.
    for dir in root.ancestors() {
        let scope = if dir == root {
            Scope::Project
        } else {
            Scope::Parent
        };
        for name in ["CLAUDE.md", "CLAUDE.local.md"] {
            out.instructions(Tool::CLAUDE, scope, dir.join(name));
        }
        // 홈의 `.claude/CLAUDE.md`는 아래에서 사용자 전역으로 읽는다.
        if Some(dir) != home {
            out.instructions(Tool::CLAUDE, scope, dir.join(".claude/CLAUDE.md"));
        }
        for name in ["AGENTS.md", "AGENTS.override.md"] {
            out.instructions(Tool::CODEX, scope, dir.join(name));
        }
        for layout in LAYOUTS {
            let tool = Tool(layout.id);
            if layout.agents_md {
                out.instructions(tool, scope, dir.join("AGENTS.md"));
            }
            // At home the same folders are the user's own, read below.
            if Some(dir) != home {
                for (find, rel) in layout.project {
                    out.find(tool, scope, *find, dir.join(rel));
                }
            }
        }
        if Some(dir) == home {
            continue;
        }
        out.claude_dir(scope, &dir.join(".claude"));
        out.mcp_json(scope, &dir.join(".mcp.json"));
        out.codex_dir(scope, &dir.join(".codex"));
        out.skills(Tool::CODEX, scope, &dir.join(".agents/skills"));
    }
    out.walk_instructions();
    out.claude_agents_md(agents_md(root, dirs));
    if let Some(dirs) = dirs {
        let claude = &dirs.claude;
        out.instructions(Tool::CLAUDE, Scope::User, claude.join("CLAUDE.md"));
        out.claude_dir(Scope::User, claude);
        out.plugins(
            &claude.join("plugins/installed_plugins.json"),
            &claude.join("settings.json"),
        );
        out.claude_json(&dirs.claude_json, root);
        for path in &dirs.managed {
            out.settings(Scope::Managed, path.clone());
        }
        let codex = &dirs.codex;
        out.instructions(Tool::CODEX, Scope::User, codex.join("AGENTS.md"));
        out.codex_dir(Scope::User, codex);
        out.codex_profiles(codex);
        out.skills(Tool::CODEX, Scope::User, &dirs.home.join(".agents/skills"));
        for layout in LAYOUTS {
            for (find, rel) in layout.user {
                out.find(Tool(layout.id), Scope::User, *find, dirs.others.place(rel));
            }
        }
    }
    let mut seen = HashSet::new();
    let mut items = out.items;
    items.retain(|i| seen.insert((i.tool, i.kind, i.path.clone(), i.name.clone())));
    items.sort_by(|a, b| {
        (a.tool, a.kind, a.scope, a.name.to_lowercase()).cmp(&(
            b.tool,
            b.kind,
            b.scope,
            b.name.to_lowercase(),
        ))
    });
    items
}

/// The first Claude Code that reads `AGENTS.md` itself.
const AGENTS_MD_SINCE: [u64; 3] = [2, 1, 277];
/// The part of Claude Code that reads `AGENTS.md`, by its names since 2.1.285 and before.
const AGENTS_MD_PLUGINS: [&str; 2] = ["cc-plugin-agents-md@builtin", "agents-md@builtin"];
const CLAUDE_MD: [&str; 3] = ["CLAUDE.md", "CLAUDE.local.md", ".claude/CLAUDE.md"];

/// When Claude Code reads `AGENTS.md` files without an import.
#[derive(Clone, Copy, PartialEq)]
enum AgentsMd {
    /// Only without a `CLAUDE.md` in the folder or above it. The default.
    Instead,
    Beside,
    Never,
}

/// The **Project instructions** setting of Claude Code. It takes the choice from the administrator's and
/// the user's settings only; a project can only turn the plugin off.
fn agents_md(root: &Path, dirs: Option<&UserDirs>) -> AgentsMd {
    let Some(dirs) = dirs else { return AgentsMd::Instead };
    // The first that says something counts. Of the administrator's files that is the last.
    let managed: Vec<Value> = dirs.managed.iter().rev().filter_map(|path| read_json(path)).collect();
    let project = ["settings.local.json", "settings.json"].map(|name| read_json(&root.join(".claude").join(name)));
    let user = read_json(&dirs.claude.join("settings.json"));
    let is_on = managed.iter().chain(project.iter().flatten()).chain(&user).find_map(|settings| {
        AGENTS_MD_PLUGINS.iter().find_map(|id| settings["enabledPlugins"][id].as_bool())
    });
    if dirs.is_claude_old || is_on == Some(false) {
        return AgentsMd::Never;
    }
    let choice = managed.iter().chain(&user).find_map(|settings| {
        AGENTS_MD_PLUGINS
            .iter()
            .find_map(|id| settings["pluginConfigs"][id]["options"]["instructionFiles"].as_str())
    });
    match choice {
        Some("claude-md-and-agents-md") => AgentsMd::Beside,
        Some("claude-md" | "managed-only") => AgentsMd::Never,
        _ => AgentsMd::Instead,
    }
}

/// Whether the instruction file `from` has an `@path` that leads to `to`.
// ponytail: an import inside a code block counts too, which Claude Code skips; imports of imports do not.
fn imports(from: &Path, to: &Path) -> bool {
    let (Some(text), Some(folder)) = (read_text(from), from.parent()) else { return false };
    text.split_whitespace().filter_map(|word| word.strip_prefix('@')).any(|path| tidy(&folder.join(path)) == to)
}

/// `path` without `.` and `..`, from its text alone: a repository can name any path, also one on another
/// computer, and looking at it would connect there.
fn tidy(path: &Path) -> PathBuf {
    let mut tidy = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                tidy.pop();
            }
            other => tidy.push(other),
        }
    }
    tidy
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

struct Out {
    root: PathBuf,
    home: Option<PathBuf>,
    items: Vec<Item>,
    /// 구성 탭용이면 훅과 플러그인 내용까지 읽는다.
    panel: bool,
}

impl Out {
    fn push(
        &mut self,
        tool: Tool,
        kind: Kind,
        scope: Scope,
        name: String,
        detail: String,
        path: PathBuf,
    ) {
        self.items.push(Item {
            tool,
            kind,
            scope,
            name,
            detail,
            path,
        });
    }

    /// 워크스페이스 안이면 상대 경로, 홈 아래면 `~/…`.
    fn shown(&self, path: &Path) -> String {
        if let Ok(rel) = path.strip_prefix(&self.root)
            && !rel.as_os_str().is_empty()
        {
            return crate::workspace::slash_path(rel);
        }
        if let Some(rel) = self.home.as_ref().and_then(|h| path.strip_prefix(h).ok()) {
            return format!("~/{}", crate::workspace::slash_path(rel));
        }
        path.display().to_string()
    }

    fn instructions(&mut self, tool: Tool, scope: Scope, path: PathBuf) {
        if !path.is_file() {
            return;
        }
        let detail = first_line(&head(&path));
        self.push(
            tool,
            Kind::Instructions,
            scope,
            self.shown(&path),
            detail,
            path,
        );
    }

    /// One documented place of an agent from `LAYOUTS`.
    fn find(&mut self, tool: Tool, scope: Scope, find: Find, path: PathBuf) {
        match find {
            Find::Instructions => self.instructions(tool, scope, path),
            Find::Rules => self.rules(tool, scope, &path),
            Find::Skills => self.skills(tool, scope, &path),
            Find::Files(kind, ext) => self.files(tool, kind, scope, &path, ext),
            Find::HookFiles => {
                for file in sorted_entries(&path) {
                    if file.extension().is_some_and(|e| e == "json") {
                        self.json_settings(tool, scope, file, "");
                    }
                }
            }
            Find::Plain if path.is_file() => {
                self.push(tool, Kind::Settings, scope, self.shown(&path), String::new(), path);
            }
            Find::Plain => {}
            Find::Settings(servers) => self.json_settings(tool, scope, path, servers),
            Find::Mcp(servers) => {
                let names = read_json(&path).map(|v| keys(&v[servers])).unwrap_or_default();
                self.servers(tool, scope, names, &path);
            }
            Find::Goose => {
                let Some(text) = read_text(&path) else { return };
                self.push(tool, Kind::Settings, scope, self.shown(&path), String::new(), path.clone());
                self.servers(tool, scope, goose_extensions(&text), &path);
            }
        }
    }

    /// A JSON settings file of another agent: how many hooks it has, its hook events and the names of
    /// its MCP servers. Nothing else in it is shown.
    fn json_settings(&mut self, tool: Tool, scope: Scope, path: PathBuf, servers: &str) {
        let Some(value) = read_json(&path) else {
            return;
        };
        let names = keys(&value[servers]);
        let mut parts = Vec::new();
        if let Some(n) = hook_count(&value) {
            parts.push(tr_args("agent.detail.hooks", &[("n", &n)]));
        }
        if !names.is_empty() {
            parts.push(tr_args("agent.detail.mcp_count", &[("n", &names.len())]));
        }
        self.hooks(tool, scope, &value, &path);
        self.push(tool, Kind::Settings, scope, self.shown(&path), parts.join(" · "), path.clone());
        self.servers(tool, scope, names, &path);
    }

    fn servers(&mut self, tool: Tool, scope: Scope, names: Vec<String>, path: &Path) {
        let shown = self.shown(path);
        for name in names {
            self.push(tool, Kind::Mcp, scope, name, shown.clone(), path.to_owned());
        }
    }

    /// 워크스페이스 아래 폴더의 CLAUDE.md·AGENTS.md. 숨은 폴더와 빌드 결과 폴더는 건너뛴다.
    fn walk_instructions(&mut self) {
        let mut stack = vec![(self.root.clone(), 0)];
        let mut visited = 0;
        while let Some((dir, depth)) = stack.pop() {
            visited += 1;
            if visited > WALK_DIRS {
                break;
            }
            if depth > 0 {
                for name in ["CLAUDE.md", "CLAUDE.local.md"] {
                    self.instructions(Tool::CLAUDE, Scope::Project, dir.join(name));
                }
                for name in ["AGENTS.md", "AGENTS.override.md"] {
                    self.instructions(Tool::CODEX, Scope::Project, dir.join(name));
                }
                for (id, name) in [("gemini", "GEMINI.md"), ("qwen", "QWEN.md")] {
                    self.instructions(Tool(id), Scope::Project, dir.join(name));
                }
            }
            if depth == WALK_DEPTH {
                continue;
            }
            for entry in sorted_entries(&dir) {
                let name = entry.file_name().map(|n| n.to_string_lossy().into_owned());
                let Some(name) = name else { continue };
                if entry.is_dir() && !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push((entry, depth + 1));
                }
            }
        }
    }

    /// The `AGENTS.md` files Claude Code reads: as its setting says, or because a `CLAUDE.md` beside one
    /// imports it. Call it when the project's other instruction files are listed.
    fn claude_agents_md(&mut self, mode: AgentsMd) {
        let own_files = |dir: &Path| -> Vec<PathBuf> {
            let is_home = self.home.as_deref() == Some(dir);
            // The user's own `~/.claude/CLAUDE.md` loads beside them.
            let names = CLAUDE_MD.iter().filter(|name| !(is_home && name.starts_with(".claude/")));
            names.map(|name| dir.join(name)).filter(|path| path.is_file()).collect()
        };
        let has_own_above = self.root.ancestors().any(|dir| !own_files(dir).is_empty());
        // Codex lists every `AGENTS.md` in the same folders.
        let mut found: Vec<(Scope, PathBuf, PathBuf)> = self
            .items
            .iter()
            .filter(|item| item.tool == Tool::CODEX && item.path.file_name().is_some_and(|name| name == "AGENTS.md"))
            .filter_map(|item| Some((item.scope, item.path.parent()?.to_owned(), item.path.clone())))
            .collect();
        for dir in self.root.ancestors().filter(|dir| self.home.as_deref() != Some(*dir)) {
            let scope = if dir == self.root { Scope::Project } else { Scope::Parent };
            found.push((scope, dir.to_owned(), dir.join(".claude/AGENTS.md")));
        }
        found.retain(|(_, dir, path)| {
            let own = own_files(dir);
            let is_read = match mode {
                AgentsMd::Instead => !has_own_above && own.is_empty(),
                AgentsMd::Beside => true,
                AgentsMd::Never => false,
            };
            let is_listed = own.iter().any(|file| is_same_file(file, path));
            !is_listed && (is_read || own.iter().any(|file| imports(file, path)))
        });
        for (scope, _, path) in found {
            self.instructions(Tool::CLAUDE, scope, path);
        }
    }

    fn claude_dir(&mut self, scope: Scope, dir: &Path) {
        if !dir.is_dir() {
            return;
        }
        for name in ["settings.json", "settings.local.json"] {
            self.settings(scope, dir.join(name));
        }
        self.skills(Tool::CLAUDE, scope, &dir.join("skills"));
        self.markdown_files(Tool::CLAUDE, Kind::Command, scope, &dir.join("commands"));
        self.markdown_files(Tool::CLAUDE, Kind::Agent, scope, &dir.join("agents"));
        self.markdown_files(
            Tool::CLAUDE,
            Kind::OutputStyle,
            scope,
            &dir.join("output-styles"),
        );
        self.workflows(scope, &dir.join("workflows"));
        self.agent_memory(scope, &dir.join("agent-memory"));
        self.rules(Tool::CLAUDE, scope, &dir.join("rules"));
    }

    /// `workflows/<이름>.js`. 세션에서 `/<이름>`으로 실행한다.
    fn workflows(&mut self, scope: Scope, dir: &Path) {
        for file in sorted_entries(dir) {
            if file.extension().and_then(|e| e.to_str()) != Some("js") || !file.is_file() {
                continue;
            }
            let name = file
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let detail = first_line(head(&file).trim_start_matches(['/', '*', ' ']));
            self.push(Tool::CLAUDE, Kind::Workflow, scope, name, detail, file);
        }
    }

    /// `agent-memory/<에이전트>/MEMORY.md`. 서브에이전트가 스스로 적어 두는 기억이다.
    fn agent_memory(&mut self, scope: Scope, dir: &Path) {
        for entry in sorted_entries(dir) {
            let file = entry.join("MEMORY.md");
            if !file.is_file() {
                continue;
            }
            let name = entry
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let detail = first_line(&head(&file));
            self.push(Tool::CLAUDE, Kind::Memory, scope, name, detail, file);
        }
    }

    /// `~/.claude.json`의 MCP 서버 이름. 사용자 범위(`mcpServers`)와
    /// 이 워크스페이스에만 건 로컬 범위(`projects.<경로>.mcpServers`). 값은 비밀일 수 있어 읽지 않는다.
    fn claude_json(&mut self, path: &Path, root: &Path) {
        let Some(value) = read_json(path) else {
            return;
        };
        let shown = self.shown(path);
        let local = &value["projects"][root.to_string_lossy().as_ref()]["mcpServers"];
        for (scope, servers, detail) in [
            (Scope::User, &value["mcpServers"], shown.clone()),
            (
                Scope::Project,
                local,
                tr_args("agent.detail.local", &[("path", &shown)]),
            ),
        ] {
            for name in servers.as_object().into_iter().flat_map(|o| o.keys()) {
                self.push(
                    Tool::CLAUDE,
                    Kind::Mcp,
                    scope,
                    name.clone(),
                    detail.clone(),
                    path.to_owned(),
                );
            }
        }
    }

    /// Codex 프로필 `<CODEX_HOME>/<이름>.config.toml`. `codex --profile <이름>`이 위에 얹는다.
    fn codex_profiles(&mut self, codex: &Path) {
        for file in sorted_entries(codex) {
            let Some(name) = file
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".config.toml"))
                .filter(|n| !n.is_empty())
            else {
                continue;
            };
            let model = fs::read_to_string(&file)
                .map(|text| parse_codex_config(&text).model)
                .unwrap_or_default();
            let detail = match model {
                Some(model) => tr_args(
                    "agent.detail.profile_model",
                    &[("name", &name), ("model", &model)],
                ),
                None => tr_args("agent.detail.profile", &[("name", &name)]),
            };
            let shown = self.shown(&file);
            self.push(
                Tool::CODEX,
                Kind::Settings,
                Scope::User,
                shown,
                detail,
                file,
            );
        }
    }

    fn codex_dir(&mut self, scope: Scope, dir: &Path) {
        if !dir.is_dir() {
            return;
        }
        self.codex_config(scope, dir.join("config.toml"));
        self.codex_hooks(scope, dir.join("hooks.json"));
        self.markdown_files(Tool::CODEX, Kind::Prompt, scope, &dir.join("prompts"));
        self.skills(Tool::CODEX, scope, &dir.join("skills"));
        self.rules(Tool::CODEX, scope, &dir.join("rules"));
    }

    /// settings.json 요약. env는 키 이름만 적고 값은 읽지 않는다.
    fn settings(&mut self, scope: Scope, path: PathBuf) {
        let Some(value) = read_json(&path) else {
            return;
        };
        let mut parts = Vec::new();
        let perms = &value["permissions"];
        let count = |key: &str| perms[key].as_array().map_or(0, Vec::len);
        let (allow, ask, deny) = (count("allow"), count("ask"), count("deny"));
        if allow + ask + deny > 0 {
            parts.push(tr_args(
                "agent.detail.permissions",
                &[("allow", &allow), ("ask", &ask), ("deny", &deny)],
            ));
        }
        if let Some(mode) = perms["defaultMode"].as_str() {
            parts.push(tr_args("agent.detail.default_mode", &[("mode", &mode)]));
        }
        if let Some(total) = hook_count(&value) {
            parts.push(tr_args("agent.detail.hooks", &[("n", &total)]));
        }
        if let Some(env) = value["env"].as_object().filter(|e| !e.is_empty()) {
            let keys: Vec<&str> = env.keys().map(String::as_str).collect();
            parts.push(format!("env {}", keys.join(", ")));
        }
        if let Some(servers) = value["enabledMcpjsonServers"].as_array() {
            let names: Vec<&str> = servers.iter().filter_map(Value::as_str).collect();
            parts.push(format!("MCP {}", names.join(", ")));
        }
        if let Some(plugins) = value["enabledPlugins"].as_object() {
            parts.push(tr_args("agent.detail.plugins", &[("n", &plugins.len())]));
        }
        let name = self.shown(&path);
        self.hooks(Tool::CLAUDE, scope, &value, &path);
        self.push(
            Tool::CLAUDE,
            Kind::Settings,
            scope,
            name,
            parts.join(" · "),
            path,
        );
    }

    /// 구성 탭에서만: `hooks`의 사건마다 한 줄. 설명은 matcher. 명령 글은 비밀이 섞일 수 있어 보지 않는다.
    fn hooks(&mut self, tool: Tool, scope: Scope, value: &Value, path: &Path) {
        if !self.panel {
            return;
        }
        for (event, groups) in value["hooks"].as_object().into_iter().flatten() {
            let matchers: Vec<&str> = groups
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|g| g["matcher"].as_str())
                .filter(|m| !m.is_empty() && *m != "*")
                .collect();
            self.push(
                tool,
                Kind::Hook,
                scope,
                event.clone(),
                matchers.join(", "),
                path.to_owned(),
            );
        }
    }

    /// Codex `hooks.json`. Claude Code 설정과 같은 `{"hooks":{"<사건>":[{"hooks":[…]}]}}` 모양이다.
    fn codex_hooks(&mut self, scope: Scope, path: PathBuf) {
        let Some(value) = read_json(&path) else {
            return;
        };
        let Some(total) = hook_count(&value) else {
            return;
        };
        self.hooks(Tool::CODEX, scope, &value, &path);
        let name = self.shown(&path);
        self.push(
            Tool::CODEX,
            Kind::Settings,
            scope,
            name,
            tr_args("agent.detail.hooks", &[("n", &total)]),
            path,
        );
    }

    /// `.mcp.json`은 서버 이름만. command·args·env·headers는 비밀일 수 있어 보지 않는다.
    fn mcp_json(&mut self, scope: Scope, path: &Path) {
        let Some(value) = read_json(path) else {
            return;
        };
        let shown = self.shown(path);
        for name in value["mcpServers"]
            .as_object()
            .into_iter()
            .flat_map(|o| o.keys())
        {
            self.push(
                Tool::CLAUDE,
                Kind::Mcp,
                scope,
                name.clone(),
                shown.clone(),
                path.to_owned(),
            );
        }
    }

    fn plugins(&mut self, path: &Path, settings: &Path) {
        let Some(value) = read_json(path) else {
            return;
        };
        let shown = self.shown(path);
        let enabled = read_json(settings).map(|s| s["enabledPlugins"].clone());
        for (name, installs) in value["plugins"].as_object().into_iter().flatten() {
            self.push(
                Tool::CLAUDE,
                Kind::Plugin,
                Scope::User,
                name.clone(),
                shown.clone(),
                path.to_owned(),
            );
            // ponytail: 사용자 settings.json의 enabledPlugins만 본다. 프로젝트에서 끈 플러그인도 보인다.
            let off = enabled
                .as_ref()
                .is_some_and(|e| e[name] == Value::Bool(false));
            let dir = installs[0]["installPath"].as_str().map(PathBuf::from);
            if let Some(dir) = dir.filter(|_| self.panel && !off) {
                self.plugin_contents(name.split('@').next().unwrap_or(name), &dir);
            }
        }
    }

    /// 플러그인 폴더의 스킬·명령·서브에이전트는 `<플러그인>:<이름>`으로 부른다. MCP·훅은 이름 그대로.
    fn plugin_contents(&mut self, plugin: &str, dir: &Path) {
        let start = self.items.len();
        self.skills(Tool::CLAUDE, Scope::Plugin, &dir.join("skills"));
        self.markdown_files(
            Tool::CLAUDE,
            Kind::Command,
            Scope::Plugin,
            &dir.join("commands"),
        );
        self.markdown_files(
            Tool::CLAUDE,
            Kind::Agent,
            Scope::Plugin,
            &dir.join("agents"),
        );
        for item in &mut self.items[start..] {
            item.name = format!("{plugin}:{}", item.name);
        }
        self.mcp_json(Scope::Plugin, &dir.join(".mcp.json"));
        let hooks = dir.join("hooks/hooks.json");
        if let Some(value) = read_json(&hooks) {
            self.hooks(Tool::CLAUDE, Scope::Plugin, &value, &hooks);
        }
    }

    /// config.toml은 맨 위 `model`과 `[mcp_servers.이름]`·`[plugins."이름"]`의 이름만 읽는다.
    fn codex_config(&mut self, scope: Scope, path: PathBuf) {
        let Some(text) = read_text(&path) else {
            return;
        };
        let config = parse_codex_config(&text);
        let shown = self.shown(&path);
        let mut parts = Vec::new();
        if let Some(model) = &config.model {
            parts.push(tr_args("agent.detail.model", &[("model", model)]));
        }
        if !config.mcp.is_empty() {
            parts.push(tr_args(
                "agent.detail.mcp_count",
                &[("n", &config.mcp.len())],
            ));
        }
        self.push(
            Tool::CODEX,
            Kind::Settings,
            scope,
            shown.clone(),
            parts.join(" · "),
            path.clone(),
        );
        for name in config.mcp {
            self.push(
                Tool::CODEX,
                Kind::Mcp,
                scope,
                name,
                shown.clone(),
                path.clone(),
            );
        }
        for name in config.plugins {
            self.push(
                Tool::CODEX,
                Kind::Plugin,
                scope,
                name,
                shown.clone(),
                path.clone(),
            );
        }
    }

    /// `skills/<이름>/SKILL.md`.
    fn skills(&mut self, tool: Tool, scope: Scope, dir: &Path) {
        for entry in sorted_entries(dir) {
            let file = entry.join("SKILL.md");
            let hidden = entry
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'));
            if hidden || !file.is_file() {
                continue;
            }
            let text = head(&file);
            let folder = entry
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let name = front_field(&text, "name").unwrap_or(folder);
            let detail = front_field(&text, "description").unwrap_or_default();
            self.push(tool, Kind::Skill, scope, name, short(&detail), file);
        }
    }

    /// 명령·에이전트·프롬프트: 폴더 안의 `.md` 파일 하나가 하나다.
    fn markdown_files(&mut self, tool: Tool, kind: Kind, scope: Scope, dir: &Path) {
        self.files(tool, kind, scope, dir, "md");
    }

    /// One item per file with this extension. The description is the front matter's, or the
    /// `description` of a TOML or JSON file.
    fn files(&mut self, tool: Tool, kind: Kind, scope: Scope, dir: &Path, ext: &str) {
        for file in sorted_entries(dir) {
            if file.extension().and_then(|e| e.to_str()) != Some(ext) || !file.is_file() {
                continue;
            }
            let text = head(&file);
            let stem = file
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let name = match kind {
                Kind::Agent => front_field(&text, "name").unwrap_or(stem),
                _ => stem,
            };
            let detail = match ext {
                "md" => front_field(&text, "description").unwrap_or_else(|| first_line(&text)),
                _ => described(&text),
            };
            self.push(tool, kind, scope, name, short(&detail), file);
        }
    }

    fn rules(&mut self, tool: Tool, scope: Scope, dir: &Path) {
        for file in sorted_entries(dir) {
            let hidden = file
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'));
            if hidden || !file.is_file() {
                continue;
            }
            let text = head(&file);
            let name = file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let detail = front_field(&text, "description").unwrap_or_else(|| first_line(&text));
            self.push(tool, Kind::Rule, scope, name, short(&detail), file);
        }
    }
}

/// 구성 탭 글. 한곳에 모아 둔다(번역할 때 여기만 본다).
pub mod text {
    use super::Scope;
    use crate::i18n::tr;

    pub fn loading() -> &'static str {
        tr("agent.config.loading")
    }
    pub fn empty() -> &'static str {
        tr("agent.config.empty")
    }
    pub fn overrides() -> &'static str {
        tr("agent.config.overrides")
    }
    pub fn instructions() -> &'static str {
        tr("agent.config.instructions")
    }
    pub fn rules() -> &'static str {
        tr("agent.config.rules")
    }
    pub fn skills() -> &'static str {
        tr("agent.config.skills")
    }
    pub fn subagents() -> &'static str {
        tr("agent.config.subagents")
    }
    pub fn commands() -> &'static str {
        tr("agent.config.commands")
    }
    pub fn mcp() -> &'static str {
        "MCP"
    }
    pub fn hooks_settings() -> &'static str {
        tr("agent.config.hooks_settings")
    }

    pub fn scope(scope: Scope) -> &'static str {
        match scope {
            Scope::Project => tr("agent.config.scope.project"),
            Scope::Parent => tr("agent.config.scope.parent"),
            Scope::User => tr("agent.config.scope.user"),
            Scope::Managed => tr("agent.config.scope.managed"),
            Scope::Plugin => tr("agent.config.scope.plugin"),
        }
    }
}

/// 구성 탭의 한 줄. `shadowed`는 같은 이름이라 가려진 것들.
pub struct Row<'a> {
    pub item: &'a Item,
    pub shadowed: Vec<&'a Item>,
}

/// One section of the agent panel's rail, in rail order.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Section {
    Instructions,
    Rules,
    Skills,
    Commands,
    Subagents,
    Mcp,
    /// Hooks plus the settings files, output styles, plugins and agent memory.
    Hooks,
}

impl Section {
    pub const ALL: [Section; 7] = [
        Section::Instructions,
        Section::Rules,
        Section::Skills,
        Section::Commands,
        Section::Subagents,
        Section::Mcp,
        Section::Hooks,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::Instructions => text::instructions(),
            Section::Rules => text::rules(),
            Section::Skills => text::skills(),
            Section::Commands => text::commands(),
            Section::Subagents => text::subagents(),
            Section::Mcp => text::mcp(),
            Section::Hooks => text::hooks_settings(),
        }
    }

    fn kinds(self) -> &'static [Kind] {
        match self {
            Section::Instructions => &[Kind::Instructions],
            Section::Rules => &[Kind::Rule],
            Section::Skills => &[Kind::Skill],
            Section::Commands => &[Kind::Command, Kind::Prompt, Kind::Workflow],
            Section::Subagents => &[Kind::Agent],
            Section::Mcp => &[Kind::Mcp],
            Section::Hooks => &[
                Kind::Hook,
                Kind::Settings,
                Kind::OutputStyle,
                Kind::Plugin,
                Kind::Memory,
            ],
        }
    }

    /// Only one item of a name is used, so the others are shadowed.
    fn single_name(self) -> bool {
        matches!(
            self,
            Section::Skills | Section::Commands | Section::Subagents | Section::Mcp
        )
    }
}

impl Item {
    /// 탭에 보일 이름. 프로젝트 밖 지침은 경로 대신 파일 이름만.
    pub fn short_name(&self) -> String {
        if self.kind == Kind::Instructions && self.scope != Scope::Project {
            return self
                .path
                .file_name()
                .map_or_else(|| self.name.clone(), |n| n.to_string_lossy().into_owned());
        }
        self.name.clone()
    }

    /// 탭에 보일 한 줄 설명. MCP 설명은 경로라 뺀다.
    pub fn short_detail(&self) -> Option<&str> {
        (self.kind != Kind::Mcp && !self.detail.is_empty()).then_some(self.detail.as_str())
    }
}

/// What one tool reads in this folder for `section`, keeping only items whose name or detail
/// contains `query` (any case; empty keeps all). Skills, subagents, commands and MCP use one item
/// per name, so only the winner is a row and the rest go into its `shadowed`.
pub fn section_rows<'a>(items: &'a [Item], tool: Tool, section: Section, query: &str) -> Vec<Row<'a>> {
    let query = query.to_lowercase();
    let kinds = section.kinds();
    let mut of: Vec<&Item> = items
        .iter()
        .filter(|i| i.tool == tool && kinds.contains(&i.kind))
        .filter(|i| {
            query.is_empty()
                || i.name.to_lowercase().contains(&query)
                || i.detail.to_lowercase().contains(&query)
        })
        .collect();
    // The first wins. A user Claude Code skill beats a project one; elsewhere the project wins.
    of.sort_by_key(|i| {
        let user_first = tool == Tool::CLAUDE && i.kind == Kind::Skill;
        match (i.scope, user_first) {
            (Scope::Managed, _) => 0,
            (Scope::User, true) | (Scope::Project, false) => 1,
            (Scope::Project, true) | (Scope::Parent, false) => 2,
            (Scope::Parent, true) | (Scope::User, false) => 3,
            (Scope::Plugin, _) => 4,
        }
    });
    let single = section.single_name();
    let mut rows: Vec<Row<'_>> = Vec::new();
    for item in of {
        match rows.iter_mut().find(|r| single && r.item.name == item.name) {
            Some(row) => row.shadowed.push(item),
            None => rows.push(Row {
                item,
                shadowed: Vec::new(),
            }),
        }
    }
    rows
}

#[derive(Default, PartialEq, Debug)]
struct CodexConfig {
    model: Option<String>,
    mcp: Vec<String>,
    plugins: Vec<String>,
}

/// TOML을 다 풀지 않고 필요한 줄만 본다. 값은 맨 위 `model` 하나만 읽는다.
fn parse_codex_config(text: &str) -> CodexConfig {
    let mut config = CodexConfig::default();
    let mut top = true;
    for line in text.lines() {
        let line = line.trim();
        if let Some(section) = line.strip_prefix('[') {
            top = false;
            let section = section.trim_start_matches('[').trim_end_matches(']').trim();
            for (prefix, list) in [
                ("mcp_servers.", &mut config.mcp),
                ("plugins.", &mut config.plugins),
            ] {
                if let Some(name) = section.strip_prefix(prefix).map(table_name)
                    && !name.is_empty()
                    && !list.contains(&name)
                {
                    list.push(name);
                }
            }
        } else if top
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "model"
        {
            let value = value.split('#').next().unwrap_or_default();
            config.model = Some(value.trim().trim_matches(['"', '\'']).to_owned());
        }
    }
    config
}

/// `"a.b".env` → `a.b`, `name.env` → `name`.
fn table_name(rest: &str) -> String {
    match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or_default().to_owned(),
        None => rest.split('.').next().unwrap_or_default().trim().to_owned(),
    }
}

/// 설정의 `hooks`에 걸린 훅 수. 없으면 None.
fn hook_count(value: &Value) -> Option<usize> {
    let hooks = value["hooks"].as_object()?;
    Some(
        hooks
            .values()
            .filter_map(Value::as_array)
            .flatten()
            .map(|m| m["hooks"].as_array().map_or(1, Vec::len))
            .sum(),
    )
}

fn sorted_entries(dir: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .take(MAX_ENTRIES)
        .map(|e| e.path())
        .collect();
    entries.sort();
    entries
}

fn head(path: &Path) -> String {
    let mut bytes = Vec::new();
    if let Ok(file) = File::open(path) {
        let _ = file.take(HEAD_BYTES).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn read_text(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let mut text = String::new();
    File::open(path)
        .ok()?
        .take(MAX_JSON)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// A JSON file, with comments allowed as several agents do.
fn read_json(path: &Path) -> Option<Value> {
    let text = read_text(path)?;
    serde_json::from_str(&text)
        .ok()
        .or_else(|| crate::settings::parse_jsonc(&text).ok())
}

fn keys(value: &Value) -> Vec<String> {
    value.as_object().into_iter().flat_map(|o| o.keys().cloned()).collect()
}

/// The names under `extensions:` in Goose's YAML settings: the keys one level in.
fn goose_extensions(text: &str) -> Vec<String> {
    text.lines()
        .skip_while(|l| l.trim_end() != "extensions:")
        .skip(1)
        .take_while(|l| l.starts_with(' ') || l.trim().is_empty())
        .filter_map(|l| l.strip_prefix("  ")?.strip_suffix(':'))
        .filter(|name| !name.starts_with([' ', '-', '#']))
        .map(|name| name.trim_matches(['"', '\'']).to_owned())
        .collect()
}

/// `description = "..."` (TOML) or `"description": "..."` (JSON), when it is on one line.
fn described(text: &str) -> String {
    text.lines()
        .find_map(|l| {
            let rest = l.trim().trim_start_matches('"').strip_prefix("description")?;
            let value = rest.trim_start_matches('"').trim_start().strip_prefix(['=', ':'])?;
            Some(value.trim().trim_end_matches(',').trim_matches(['"', '\'']).to_owned())
        })
        .unwrap_or_default()
}

/// Whether this item shows that its agent is used here, not only that a shared file exists.
/// `AGENTS.md` and `.agents` belong to no single agent, and skill installers fill the home folders of
/// agents the user does not have.
fn is_evidence(item: &Item) -> bool {
    let shared_name = item
        .path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with("AGENTS"));
    let shared = item.path.iter().any(|part| part == ".agents");
    !(shared && item.scope != Scope::User)
        && !(shared_name && item.scope != Scope::User)
        && !(item.kind == Kind::Skill && item.scope == Scope::User)
}

/// The agents the panel shows: allowed ones that run now, wrote a session on this computer, or have
/// files of their own in the project or the home folder. Running agents come first, then the last
/// used, then the table's order.
pub fn tabs(
    items: &[Item],
    used: &[(Tool, SystemTime)],
    running: &[Tool],
    allowed: impl Fn(&str) -> bool,
) -> Vec<Tool> {
    let last = |tool: Tool| used.iter().find(|(t, _)| *t == tool).map(|(_, at)| *at);
    let mut tabs: Vec<Tool> = agent_cli::ALL
        .iter()
        .map(|cli| Tool(cli.id))
        .filter(|t| allowed(t.0))
        .filter(|t| {
            running.contains(t)
                || last(*t).is_some()
                || items.iter().any(|i| i.tool == *t && is_evidence(i))
        })
        .collect();
    tabs.sort_by_key(|t| (!running.contains(t), std::cmp::Reverse(last(*t))));
    tabs
}

/// What `cozzle agent config` prints: the items of the agents with a tab, or of `only` one agent.
pub fn load_for_cli(root: &Path, only: Option<&str>, running: &[Tool]) -> Vec<Item> {
    let mut items = load(root);
    let used = Homes::new().map(|h| crate::agent_files::last_used(&h, root)).unwrap_or_default();
    let shown = tabs(&items, &used, running, |id| crate::policy::current().agent_allowed(id));
    items.retain(|i| only.map_or(shown.contains(&i.tool), |id| i.tool.0 == id));
    items
}

/// 머리말(`---`로 감싼 YAML)의 한 줄 값. `>`·`|`로 여러 줄에 쓴 값은 이어 붙인다.
fn front_field(text: &str, key: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let body: Vec<&str> = lines.take_while(|l| l.trim() != "---").collect();
    let index = body.iter().position(|l| {
        l.strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with(':'))
    })?;
    let value = body[index].split_once(':')?.1.trim();
    let value = if matches!(value, "" | ">" | "|" | ">-" | "|-") {
        body[index + 1..]
            .iter()
            .take_while(|l| l.starts_with(' ') || l.starts_with('\t'))
            .map(|l| l.trim())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        value.trim_matches(['"', '\'']).to_owned()
    };
    (!value.is_empty()).then_some(value)
}

/// 머리말 뒤 처음 나오는 글 한 줄. 제목 기호는 뗀다.
fn first_line(text: &str) -> String {
    let body = match text.strip_prefix("---") {
        Some(rest) => rest.split_once("\n---").map_or("", |(_, after)| after),
        None => text,
    };
    let line = body
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty() && *l != "---")
        .unwrap_or_default();
    short(line)
}

fn short(text: &str) -> String {
    if text.chars().count() <= DETAIL_CHARS {
        return text.to_owned();
    }
    let cut: String = text.chars().take(DETAIL_CHARS).collect();
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cozzle-agent-config-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn reads_front_matter() {
        let text = "---\nname: pr\ndescription: >\n  PR을 만든다.\n  라벨도 붙인다.\n---\n# 본문";
        assert_eq!(front_field(text, "name").as_deref(), Some("pr"));
        assert_eq!(
            front_field(text, "description").as_deref(),
            Some("PR을 만든다. 라벨도 붙인다.")
        );
        assert_eq!(first_line(text), "본문");
        assert_eq!(front_field("# 머리말 없음", "name"), None);
    }

    #[test]
    fn reads_codex_config_names_only() {
        let text = "model = \"gpt-x\" # 주석\nmodel_reasoning_effort = \"low\"\n\
            [mcp_servers.docs]\ncommand = \"npx\"\n[mcp_servers.docs.env]\nTOKEN = \"secret\"\n\
            [mcp_servers.\"a.b\"]\n[plugins.\"x@y\"]\nenabled = true\n[profiles.p]\nmodel = \"other\"\n";
        let config = parse_codex_config(text);
        assert_eq!(config.model.as_deref(), Some("gpt-x"));
        assert_eq!(config.mcp, ["docs", "a.b"]);
        assert_eq!(config.plugins, ["x@y"]);
    }

    #[test]
    fn finds_project_parent_and_user_items_without_secrets() {
        let base = temp("scan");
        // 홈 아래의 워크스페이스. 홈의 `.claude`가 위 폴더로 잘못 잡히지 않아야 한다.
        let home = base.join("home");
        let parent = home.join("work");
        let root = parent.join("repo");
        write(parent.join("CLAUDE.md"), "# 위 폴더 지침");
        write(root.join("AGENTS.md"), "# 레포 지침");
        write(root.join("sub/CLAUDE.md"), "# 하위");
        write(root.join("node_modules/x/CLAUDE.md"), "# 건너뜀");
        write(
            root.join(".claude/settings.json"),
            r#"{"permissions":{"allow":["Bash(ls)"]},"env":{"API_TOKEN":"sk-very-secret"},
               "hooks":{"Stop":[{"hooks":[{"command":"a"},{"command":"b"}]}]}}"#,
        );
        write(
            root.join(".claude/skills/pr/SKILL.md"),
            "---\nname: pr\ndescription: PR 만들기\n---\n",
        );
        write(root.join(".claude/commands/fix.md"), "고친다");
        write(
            root.join(".claude/rules/lock-in.mdc"),
            "---\ndescription: 내보내기 금지\n---\n",
        );
        write(
            root.join(".mcp.json"),
            r#"{"mcpServers":{"linear":{"env":{"KEY":"sk-mcp-secret"}}}}"#,
        );
        write(home.join(".claude/CLAUDE.md"), "# 전역");
        write(
            home.join(".claude/agents/reviewer.md"),
            "---\nname: reviewer\n---\n",
        );
        write(
            home.join(".claude/plugins/installed_plugins.json"),
            r#"{"version":2,"plugins":{"ponytail@ponytail":[]}}"#,
        );
        write(
            home.join(".codex/config.toml"),
            "model = \"m\"\n[mcp_servers.s]\n",
        );
        write(home.join(".codex/prompts/plan.md"), "계획");
        write(home.join(".codex/fast.config.toml"), "model = \"mini\"\n");
        write(
            home.join(".codex/hooks.json"),
            r#"{"hooks":{"Stop":[{"hooks":[{"command":"x"}]}]}}"#,
        );
        write(
            home.join(".claude/output-styles/brief.md"),
            "---\ndescription: 짧게\n---\n",
        );
        write(
            home.join(".claude/workflows/ship.js"),
            "// 배포한다\nexport default 1;\n",
        );
        write(
            home.join(".claude/agent-memory/reviewer/MEMORY.md"),
            "# 리뷰 기억",
        );
        write(
            home.join(".claude.json"),
            &format!(
                r#"{{"oauthAccount":{{"emailAddress":"secret@x"}},"mcpServers":{{"global":{{"env":{{"K":"sk-json-secret"}}}}}},
                    "projects":{{{}:{{"mcpServers":{{"local-one":{{}}}}}}}}}}"#,
                serde_json::Value::from(root.display().to_string())
            ),
        );

        let items = load_with_home(&root, Some(&home), false);
        let find = |kind: Kind, name: &str| {
            items
                .iter()
                .find(|i| i.kind == kind && i.name == name)
                .unwrap_or_else(|| panic!("{name} 없음: {items:#?}"))
        };
        assert_eq!(find(Kind::Instructions, "AGENTS.md").scope, Scope::Project);
        assert_eq!(
            find(Kind::Instructions, "sub/CLAUDE.md").scope,
            Scope::Project
        );
        assert_eq!(
            find(Kind::Instructions, "~/work/CLAUDE.md").scope,
            Scope::Parent
        );
        assert_eq!(
            find(Kind::Instructions, "~/.claude/CLAUDE.md").scope,
            Scope::User
        );
        let settings = find(Kind::Settings, ".claude/settings.json");
        assert!(settings.detail.contains("허용 1") && settings.detail.contains("훅 2개"));
        assert!(settings.detail.contains("API_TOKEN"));
        assert_eq!(find(Kind::Skill, "pr").detail, "PR 만들기");
        assert_eq!(find(Kind::Command, "fix").detail, "고친다");
        assert_eq!(find(Kind::Rule, "lock-in.mdc").detail, "내보내기 금지");
        assert_eq!(find(Kind::Mcp, "linear").tool, Tool::CLAUDE);
        assert_eq!(find(Kind::Agent, "reviewer").scope, Scope::User);
        assert_eq!(find(Kind::Plugin, "ponytail@ponytail").scope, Scope::User);
        assert_eq!(
            find(Kind::Settings, "~/.codex/config.toml").detail,
            "모델 m · MCP 1개"
        );
        assert_eq!(find(Kind::Prompt, "plan").tool, Tool::CODEX);
        assert_eq!(
            find(Kind::Settings, "~/.codex/fast.config.toml").detail,
            "프로필 fast · 모델 mini"
        );
        assert_eq!(find(Kind::Settings, "~/.codex/hooks.json").detail, "훅 1개");
        assert_eq!(find(Kind::OutputStyle, "brief").detail, "짧게");
        assert_eq!(find(Kind::Workflow, "ship").detail, "배포한다");
        assert_eq!(find(Kind::Memory, "reviewer").detail, "리뷰 기억");
        assert_eq!(find(Kind::Mcp, "global").scope, Scope::User);
        assert_eq!(find(Kind::Mcp, "local-one").scope, Scope::Project);
        assert!(
            !items
                .iter()
                .any(|i| i.path.starts_with(root.join("node_modules")))
        );
        let all = format!("{items:?}");
        assert!(!all.contains("secret"), "비밀값이 새어 나왔다");
        let _ = fs::remove_dir_all(base);
    }

    /// https://code.claude.com/docs/en/memory#agents-md
    #[test]
    fn claude_code_reads_agents_md_by_its_own_rules() {
        let base = temp("agents-md");
        let home = base.join("home");
        let root = home.join("work/shop");
        for file in ["work/AGENTS.md", "work/shop/AGENTS.md", "work/shop/.claude/AGENTS.md"] {
            write(home.join(file), "# Rules");
        }
        write(root.join("AGENTS.override.md"), "# Codex only");
        write(root.join("web/AGENTS.md"), "# Web");
        write(root.join("api/AGENTS.md"), "# API");
        write(root.join("api/CLAUDE.md"), "# API for Claude");
        // Neither counts as a project's `CLAUDE.md`.
        write(home.join(".claude/CLAUDE.md"), "# Mine");
        let read = |dirs: &UserDirs| -> Vec<String> {
            let items = load_with(&root, Some(dirs), false);
            let is_agents_md = |i: &&Item| i.tool == Tool::CLAUDE && i.path.file_name().is_some_and(|n| n != "CLAUDE.md");
            let items = items.iter().filter(|i| i.kind == Kind::Instructions).filter(is_agents_md);
            items.map(|i| i.name.clone()).collect()
        };
        let plain = UserDirs::plain(&home);
        let all = [".claude/AGENTS.md", "AGENTS.md", "web/AGENTS.md", "~/work/AGENTS.md"];
        assert_eq!(read(&plain), all, "not the one beside a CLAUDE.md");
        assert!(read(&UserDirs { is_claude_old: true, ..UserDirs::plain(&home) }).is_empty());

        // The setting, under both names, and the plugin turned off by the project.
        let settings = home.join(".claude/settings.json");
        let choose = |id: &str, choice: &str| {
            let options = json!({"pluginConfigs": {id: {"options": {"instructionFiles": choice}}}});
            write(settings.clone(), &options.to_string());
        };
        choose("cc-plugin-agents-md@builtin", "claude-md");
        assert!(read(&plain).is_empty());
        choose("agents-md@builtin", "claude-md-and-agents-md");
        assert_eq!(read(&plain).len(), 5, "api/AGENTS.md too");
        write(root.join(".claude/settings.json"), r#"{"enabledPlugins":{"cc-plugin-agents-md@builtin":false}}"#);
        assert!(read(&plain).is_empty());
        // The administrator's files come before the project's, and the last of them first.
        let managed = ["managed-settings.json", "managed-settings.d/20.json"].map(|name| base.join(name));
        write(managed[0].clone(), r#"{"enabledPlugins":{"cc-plugin-agents-md@builtin":false}}"#);
        write(managed[1].clone(), r#"{"enabledPlugins":{"cc-plugin-agents-md@builtin":true}}"#);
        assert_eq!(read(&UserDirs { managed: managed.to_vec(), ..UserDirs::plain(&home) }).len(), 5);
        fs::remove_file(root.join(".claude/settings.json")).unwrap();
        fs::remove_file(&settings).unwrap();

        // One `CLAUDE.md` above is enough to read none, except what it imports.
        write(home.join("work/CLAUDE.md"), "# Work");
        assert!(read(&plain).is_empty());
        write(root.join("CLAUDE.md"), "See `@web/AGENTS.md`.\n@AGENTS.md\n");
        assert_eq!(read(&plain), ["AGENTS.md"]);
        let _ = fs::remove_dir_all(base);
    }

    /// The target does not exist, and one path reaches it only through a link: neither is looked up.
    #[test]
    fn an_import_is_told_from_its_text() {
        let base = temp("import");
        let from = base.join("shop/.claude/CLAUDE.md");
        let imports = |text: &str| {
            write(from.clone(), text);
            super::imports(&from, &base.join("shop/AGENTS.md"))
        };
        assert!(imports("Rules: @../AGENTS.md"));
        assert!(imports("@.././web/../AGENTS.md"));
        assert!(imports(&format!("@{}", base.join("shop/AGENTS.md").display())));
        write(base.join("shop/AGENTS.md"), "# Rules");
        #[cfg(unix)]
        std::os::unix::fs::symlink(base.join("shop"), base.join("link")).unwrap();
        for other in ["@../../link/AGENTS.md", r"@\\host\share\AGENTS.md", "@//host/share/AGENTS.md", "../AGENTS.md"] {
            assert!(!imports(other), "{other}");
        }
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn panel_shows_effective_items_hooks_and_plugins() {
        let base = temp("panel");
        let home = base.join("home");
        let root = base.join("repo");
        write(
            root.join(".claude/skills/pr/SKILL.md"),
            "---\nname: pr\n---\n",
        );
        write(
            home.join(".claude/skills/pr/SKILL.md"),
            "---\nname: pr\n---\n",
        );
        write(root.join(".claude/agents/rev.md"), "---\nname: rev\n---\n");
        write(home.join(".claude/agents/rev.md"), "---\nname: rev\n---\n");
        write(
            root.join(".claude/settings.json"),
            r#"{"hooks":{"PostToolUse":[{"matcher":"Edit","hooks":[{"command":"sk-secret"}]}]}}"#,
        );
        let plugin = home.join("plug");
        write(
            plugin.join("skills/tidy/SKILL.md"),
            "---\nname: tidy\n---\n",
        );
        write(
            home.join(".claude/plugins/installed_plugins.json"),
            &format!(
                r#"{{"plugins":{{"p@m":[{{"installPath":{0}}}],"off@m":[{{"installPath":{0}}}]}}}}"#,
                serde_json::Value::from(plugin.display().to_string())
            ),
        );
        write(
            home.join(".claude/settings.json"),
            r#"{"enabledPlugins":{"off@m":false}}"#,
        );

        // CLI 목록은 그대로: 훅·플러그인 내용이 끼지 않는다.
        let cli = load_with_home(&root, Some(&home), false);
        assert!(
            !cli.iter()
                .any(|i| i.kind == Kind::Hook || i.scope == Scope::Plugin)
        );

        let items = load_with_home(&root, Some(&home), true);
        let rows = |section| section_rows(&items, Tool::CLAUDE, section, "");
        let skills = rows(Section::Skills);
        assert_eq!(skills.len(), 2, "one pr + p:tidy");
        assert_eq!(skills[0].item.scope, Scope::User);
        assert_eq!(skills[0].shadowed[0].scope, Scope::Project);
        assert_eq!(skills[1].item.name, "p:tidy");
        assert_eq!(rows(Section::Subagents)[0].item.scope, Scope::Project);
        let hooks = rows(Section::Hooks);
        let hook = hooks
            .iter()
            .find(|r| r.item.kind == Kind::Hook)
            .expect("the hook row")
            .item;
        assert_eq!(
            (hook.name.as_str(), hook.detail.as_str()),
            ("PostToolUse", "Edit")
        );
        // The search keeps only matching names or details, in any case.
        let found = section_rows(&items, Tool::CLAUDE, Section::Skills, "TIDY");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].item.name, "p:tidy");
        assert!(section_rows(&items, Tool::CLAUDE, Section::Skills, "nothing-like-this").is_empty());
        assert!(!format!("{items:?}").contains("sk-secret"));
        assert!(
            Section::ALL
                .iter()
                .all(|&s| section_rows(&items, Tool::CODEX, s, "").is_empty())
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn reads_the_other_agents_by_name_only() {
        let base = temp("others");
        let home = base.join("home");
        let root = home.join("shop");
        write(root.join("AGENTS.md"), "# Shared");
        write(root.join("GEMINI.md"), "# Gemini rules");
        write(root.join("web/GEMINI.md"), "# Nested");
        write(
            root.join("opencode.jsonc"),
            "{ // servers\n\"mcp\": {\"docs\": {\"environment\": {\"K\": \"sk-secret\"}},}}",
        );
        write(root.join(".cursor/rules/ui.mdc"), "---\ndescription: UI rules\n---\n");
        write(root.join(".github/copilot-instructions.md"), "# Copilot rules");
        write(
            home.join(".gemini/settings.json"),
            r#"{"hooks":{"AfterAgent":[{"hooks":[{"command":"sk-secret"}]}]},"mcpServers":{"files":{"env":{"K":"sk-secret"}}}}"#,
        );
        write(home.join(".gemini/commands/plan.toml"), "description = \"Plans\"\nprompt = \"x\"");
        write(
            home.join(".config/goose/config.yaml"),
            "GOOSE_MODEL: x\nextensions:\n  developer:\n    enabled: true\n  docs:\n    envs:\n      K: sk-secret\nother: 1\n",
        );
        write(home.join(".kiro/agents/rev.json"), "{\n  \"description\": \"Reviews\",\n  \"prompt\": \"x\"\n}");
        // A skill installer fills folders of agents the user does not have.
        write(home.join(".config/crush/skills/pr/SKILL.md"), "---\nname: pr\n---\n");

        let items = load_with_home(&root, Some(&home), true);
        let find = |tool: &str, kind: Kind, name: &str| {
            items
                .iter()
                .find(|i| i.tool.0 == tool && i.kind == kind && i.name == name)
                .unwrap_or_else(|| panic!("no {tool} {name}: {items:#?}"))
                .detail
                .clone()
        };
        find("gemini", Kind::Instructions, "web/GEMINI.md");
        find("gemini", Kind::Hook, "AfterAgent");
        find("gemini", Kind::Mcp, "files");
        assert_eq!(find("gemini", Kind::Command, "plan"), "Plans");
        find("opencode", Kind::Mcp, "docs");
        find("opencode", Kind::Instructions, "AGENTS.md");
        assert_eq!(find("cursor-agent", Kind::Rule, "ui.mdc"), "UI rules");
        find("goose", Kind::Mcp, "developer");
        find("goose", Kind::Mcp, "docs");
        assert_eq!(items.iter().filter(|i| i.tool.0 == "goose" && i.kind == Kind::Mcp).count(), 2);
        assert_eq!(find("kiro-cli", Kind::Agent, "rev"), "Reviews");
        assert!(!format!("{items:?}").contains("sk-secret"));

        // `AGENTS.md` (Codex, Amp, Qwen Code…) and Crush's installed skill give no tab.
        let ids = |running: &[Tool], used: &[(Tool, SystemTime)], deny: &str| {
            tabs(&items, used, running, |id| id != deny).iter().map(|t| t.0).collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&[], &[], ""),
            ["gemini", "opencode", "cursor-agent", "copilot", "goose", "kiro-cli"]
        );
        // Running first, then the last used; a forbidden agent has no tab.
        let (old, new) = (SystemTime::UNIX_EPOCH, SystemTime::now());
        assert_eq!(
            ids(&[Tool("goose")], &[(Tool::CLAUDE, old), (Tool("copilot"), new)], "gemini"),
            ["goose", "copilot", "claude", "opencode", "cursor-agent", "kiro-cli"]
        );
        assert!(tabs(&[], &[], &[], |_| true).is_empty());
        let _ = fs::remove_dir_all(base);
    }

    /// 실제 홈의 전역 구성을 이름만 찍는다. 폴더는 `COZZLE_SCAN_ROOT`(없으면 지금 폴더).
    /// `cargo test -- --ignored --nocapture real_home`.
    #[test]
    #[ignore]
    fn real_home() {
        let root = std::env::var_os("COZZLE_SCAN_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap());
        for item in load(&root) {
            println!(
                "{} · {} · {} · {}",
                item.tool.label(),
                item.kind.key(),
                item.scope.key(),
                item.name
            );
        }
    }
}
