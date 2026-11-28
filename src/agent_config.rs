//! 워크스페이스에 걸린 Claude Code·Codex 구성(지침·설정·스킬·명령·규칙·MCP·플러그인)을 찾는다.
//!
//! 이름·설명·개수만 읽는다. 설정의 env 값, MCP 서버의 env·headers 같은 비밀값은 읽어도 내보내지 않는다.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// 설명으로 보일 글자 수.
const DETAIL_CHARS: usize = 140;
/// 앞부분만 읽는다. 머리말(frontmatter)과 첫 줄이면 충분하다.
const HEAD_BYTES: u64 = 8 * 1024;
/// 하위 폴더의 지침 파일을 찾을 깊이와 살펴볼 폴더 수.
const WALK_DEPTH: usize = 3;
const WALK_DIRS: usize = 2000;
const SKIP_DIRS: &[&str] = &["node_modules", "target", "dist", "build", "vendor", "out"];

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Tool {
    Claude,
    Codex,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::Codex => "Codex",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
        }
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
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Instructions => "지침",
            Kind::Settings => "설정",
            Kind::Skill => "스킬",
            Kind::Command => "명령",
            Kind::Prompt => "프롬프트",
            Kind::Agent => "에이전트",
            Kind::OutputStyle => "출력 스타일",
            Kind::Workflow => "워크플로",
            Kind::Memory => "에이전트 메모리",
            Kind::Rule => "규칙",
            Kind::Mcp => "MCP 서버",
            Kind::Plugin => "플러그인",
        }
    }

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
}

impl Scope {
    pub fn label(self) -> &'static str {
        match self {
            Scope::Project => "프로젝트",
            Scope::Parent => "상위 폴더",
            Scope::User => "사용자 전역",
            Scope::Managed => "관리 정책",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Scope::Project => "project",
            Scope::Parent => "parent",
            Scope::User => "user",
            Scope::Managed => "managed",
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
            "tool": self.tool.key(),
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
        }
    }
}

pub fn load(root: &Path) -> Vec<Item> {
    let dirs = crate::sessions::home_dir().map(|home| {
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
            home,
        }
    });
    load_with(root, dirs.as_ref())
}

#[cfg(test)]
fn load_with_home(root: &Path, home: Option<&Path>) -> Vec<Item> {
    load_with(root, home.map(UserDirs::plain).as_ref())
}

fn load_with(root: &Path, dirs: Option<&UserDirs>) -> Vec<Item> {
    let home = dirs.map(|d| d.home.as_path());
    let mut out = Out {
        root: root.to_owned(),
        home: home.map(Path::to_owned),
        items: Vec::new(),
    };
    // 워크스페이스와 그 위 폴더들. 홈 폴더의 `.claude`·`.codex`는 사용자 전역으로 따로 읽는다.
    for dir in root.ancestors() {
        let scope = if dir == root {
            Scope::Project
        } else {
            Scope::Parent
        };
        for name in ["CLAUDE.md", "CLAUDE.local.md"] {
            out.instructions(Tool::Claude, scope, dir.join(name));
        }
        // 홈의 `.claude/CLAUDE.md`는 아래에서 사용자 전역으로 읽는다.
        if Some(dir) != home {
            out.instructions(Tool::Claude, scope, dir.join(".claude/CLAUDE.md"));
        }
        for name in ["AGENTS.md", "AGENTS.override.md"] {
            out.instructions(Tool::Codex, scope, dir.join(name));
        }
        if Some(dir) == home {
            continue;
        }
        out.claude_dir(scope, &dir.join(".claude"));
        out.mcp_json(scope, &dir.join(".mcp.json"));
        out.codex_dir(scope, &dir.join(".codex"));
        out.skills(Tool::Codex, scope, &dir.join(".agents/skills"));
    }
    out.walk_instructions();
    if let Some(dirs) = dirs {
        let claude = &dirs.claude;
        out.instructions(Tool::Claude, Scope::User, claude.join("CLAUDE.md"));
        out.claude_dir(Scope::User, claude);
        out.plugins(&claude.join("plugins/installed_plugins.json"));
        out.claude_json(&dirs.claude_json, root);
        for path in &dirs.managed {
            out.settings(Scope::Managed, path.clone());
        }
        let codex = &dirs.codex;
        out.instructions(Tool::Codex, Scope::User, codex.join("AGENTS.md"));
        out.codex_dir(Scope::User, codex);
        out.codex_profiles(codex);
        out.skills(Tool::Codex, Scope::User, &dirs.home.join(".agents/skills"));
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

struct Out {
    root: PathBuf,
    home: Option<PathBuf>,
    items: Vec<Item>,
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
            return rel.display().to_string();
        }
        if let Some(rel) = self.home.as_ref().and_then(|h| path.strip_prefix(h).ok()) {
            return format!("~/{}", rel.display());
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
                    self.instructions(Tool::Claude, Scope::Project, dir.join(name));
                }
                for name in ["AGENTS.md", "AGENTS.override.md"] {
                    self.instructions(Tool::Codex, Scope::Project, dir.join(name));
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

    fn claude_dir(&mut self, scope: Scope, dir: &Path) {
        if !dir.is_dir() {
            return;
        }
        for name in ["settings.json", "settings.local.json"] {
            self.settings(scope, dir.join(name));
        }
        self.skills(Tool::Claude, scope, &dir.join("skills"));
        self.markdown_files(Tool::Claude, Kind::Command, scope, &dir.join("commands"));
        self.markdown_files(Tool::Claude, Kind::Agent, scope, &dir.join("agents"));
        self.markdown_files(
            Tool::Claude,
            Kind::OutputStyle,
            scope,
            &dir.join("output-styles"),
        );
        self.workflows(scope, &dir.join("workflows"));
        self.agent_memory(scope, &dir.join("agent-memory"));
        self.rules(Tool::Claude, scope, &dir.join("rules"));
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
            self.push(Tool::Claude, Kind::Workflow, scope, name, detail, file);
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
            self.push(Tool::Claude, Kind::Memory, scope, name, detail, file);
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
            (Scope::Project, local, format!("{shown} · 로컬")),
        ] {
            for name in servers.as_object().into_iter().flat_map(|o| o.keys()) {
                self.push(
                    Tool::Claude,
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
                Some(model) => format!("프로필 {name} · 모델 {model}"),
                None => format!("프로필 {name}"),
            };
            let shown = self.shown(&file);
            self.push(
                Tool::Codex,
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
        self.markdown_files(Tool::Codex, Kind::Prompt, scope, &dir.join("prompts"));
        self.skills(Tool::Codex, scope, &dir.join("skills"));
        self.rules(Tool::Codex, scope, &dir.join("rules"));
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
            parts.push(format!("권한 허용 {allow}·확인 {ask}·거부 {deny}"));
        }
        if let Some(mode) = perms["defaultMode"].as_str() {
            parts.push(format!("기본 모드 {mode}"));
        }
        if let Some(total) = hook_count(&value) {
            parts.push(format!("훅 {total}개"));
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
            parts.push(format!("플러그인 {}개", plugins.len()));
        }
        let name = self.shown(&path);
        self.push(
            Tool::Claude,
            Kind::Settings,
            scope,
            name,
            parts.join(" · "),
            path,
        );
    }

    /// Codex `hooks.json`. Claude Code 설정과 같은 `{"hooks":{"<사건>":[{"hooks":[…]}]}}` 모양이다.
    fn codex_hooks(&mut self, scope: Scope, path: PathBuf) {
        let Some(total) = read_json(&path).and_then(|v| hook_count(&v)) else {
            return;
        };
        let name = self.shown(&path);
        self.push(
            Tool::Codex,
            Kind::Settings,
            scope,
            name,
            format!("훅 {total}개"),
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
                Tool::Claude,
                Kind::Mcp,
                scope,
                name.clone(),
                shown.clone(),
                path.to_owned(),
            );
        }
    }

    fn plugins(&mut self, path: &Path) {
        let Some(value) = read_json(path) else {
            return;
        };
        let shown = self.shown(path);
        for name in value["plugins"]
            .as_object()
            .into_iter()
            .flat_map(|o| o.keys())
        {
            self.push(
                Tool::Claude,
                Kind::Plugin,
                Scope::User,
                name.clone(),
                shown.clone(),
                path.to_owned(),
            );
        }
    }

    /// config.toml은 맨 위 `model`과 `[mcp_servers.이름]`·`[plugins."이름"]`의 이름만 읽는다.
    fn codex_config(&mut self, scope: Scope, path: PathBuf) {
        let Ok(text) = fs::read_to_string(&path) else {
            return;
        };
        let config = parse_codex_config(&text);
        let shown = self.shown(&path);
        let mut parts = Vec::new();
        if let Some(model) = &config.model {
            parts.push(format!("모델 {model}"));
        }
        if !config.mcp.is_empty() {
            parts.push(format!("MCP {}개", config.mcp.len()));
        }
        self.push(
            Tool::Codex,
            Kind::Settings,
            scope,
            shown.clone(),
            parts.join(" · "),
            path.clone(),
        );
        for name in config.mcp {
            self.push(
                Tool::Codex,
                Kind::Mcp,
                scope,
                name,
                shown.clone(),
                path.clone(),
            );
        }
        for name in config.plugins {
            self.push(
                Tool::Codex,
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
        for file in sorted_entries(dir) {
            if file.extension().and_then(|e| e.to_str()) != Some("md") || !file.is_file() {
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
            let detail = front_field(&text, "description").unwrap_or_else(|| first_line(&text));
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

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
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
                    "projects":{{"{}":{{"mcpServers":{{"local-one":{{}}}}}}}}}}"#,
                root.display()
            ),
        );

        let items = load_with_home(&root, Some(&home));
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
        assert_eq!(find(Kind::Mcp, "linear").tool, Tool::Claude);
        assert_eq!(find(Kind::Agent, "reviewer").scope, Scope::User);
        assert_eq!(find(Kind::Plugin, "ponytail@ponytail").scope, Scope::User);
        assert_eq!(
            find(Kind::Settings, "~/.codex/config.toml").detail,
            "모델 m · MCP 1개"
        );
        assert_eq!(find(Kind::Prompt, "plan").tool, Tool::Codex);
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
                item.kind.label(),
                item.scope.label(),
                item.name
            );
        }
    }
}
