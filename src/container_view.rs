//! "New Agent in Container": menu entries and the launch of a container tab. The run arguments and the
//! devcontainer reading are in `crate::container`.

use super::*;
use crate::container::{self, Runtime};

/// Agents offered in a container: the two cozzle integrates deeply.
const AGENTS: [&str; 2] = [crate::agent_cli::CLAUDE, crate::agent_cli::CODEX];

/// What the repository's devcontainer file asks to run, which the user confirms first.
enum RepoImage {
    Image(String),
    Build(container::Build),
}

impl CozzleApp {
    /// Workspace menu entries, disabled with the reason when containers cannot run here.
    pub(super) fn container_entries(&self, workspace: usize) -> Vec<menu::Entry<Self>> {
        let reason = if !crate::policy::current().containers_allowed() {
            Some(tr("policy.off"))
        } else if self.workspaces[workspace].remote.is_some() {
            Some(tr("container.error.remote"))
        } else if container::detect().is_none() {
            Some(tr("container.error.no_runtime"))
        } else {
            None
        };
        let mut entries = vec![separator()];
        for agent in AGENTS {
            let label = crate::agent_cli::by_id(agent).map_or(agent, |c| c.label);
            let entry = item(
                tr_args("container.menu.new", &[("agent", &label)]),
                move |this: &mut Self, window, cx| this.open_container_agent(workspace, agent, window, cx),
            );
            entries.push(menu::disabled_for(entry, reason));
        }
        entries
    }

    /// Opens a tab whose terminal runs `agent` in a container on workspace `w`. Problems show as alerts.
    pub(super) fn open_container_agent(
        &mut self,
        w: usize,
        agent: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(key) = self.try_container_agent(w, agent, window, cx) {
            self.alert(tr("container.failed"), tr(key), true);
        }
        cx.notify();
    }

    /// The user's earlier answer for this repository's image or build command, this run of the app.
    fn container_answer(&self, root: &Path, what: &str) -> Option<bool> {
        self.container_consent
            .iter()
            .find(|(r, w, _)| r == root && w == what)
            .map(|(_, _, yes)| *yes)
    }

    fn try_container_agent(
        &mut self,
        w: usize,
        agent: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if !crate::policy::current().containers_allowed() {
            return Err("policy.off");
        }
        let found = container::detect().ok_or("container.error.no_runtime")?;
        let ws = self.workspaces.get(w).ok_or("container.error.path")?;
        if ws.remote.is_some() {
            return Err("container.error.remote");
        }
        let root = ws.root.clone();
        let origin = ws.worktree_of.clone();
        let repo = origin.clone().unwrap_or_else(|| root.clone());
        // The devcontainer file is repository content: its image or build runs only after the user
        // sees the exact reference or command and agrees. Otherwise the user's own image.
        let dev = container::devcontainer(&root).unwrap_or_default();
        let tag = format!("cozzle-dev-{}", container::key(&root.to_string_lossy()));
        let offer = match (dev.image, dev.build) {
            (Some(image), _) => Some((image.clone(), RepoImage::Image(image))),
            (None, Some(build)) => {
                let args = container::build_args(&build, &tag);
                let shown = container::script(&found.program, std::slice::from_ref(&args));
                Some((shown.trim_start_matches("exec ").to_owned(), RepoImage::Build(build)))
            }
            (None, None) => None,
        };
        let mut steps = Vec::new();
        let repo_image = match offer {
            Some((shown, what)) => match self.container_answer(&root, &shown) {
                None => {
                    self.ask_container_repo(w, agent, root, shown, matches!(what, RepoImage::Build(_)), window, cx);
                    return Ok(());
                }
                Some(true) => Some(match what {
                    RepoImage::Image(image) => image,
                    RepoImage::Build(build) => {
                        steps.push(container::build_args(&build, &tag));
                        tag
                    }
                }),
                Some(false) => None,
            },
            None => None,
        };
        let image = match repo_image {
            Some(image) => image,
            None => self.user_settings.container_image.clone().ok_or("container.error.no_image")?,
        };
        let git = container::git_mounts(&root, origin.as_deref())?;
        container::prepare_git(&git)?;
        let network = self.user_settings.container_network != "off";
        let mut tab = crate::workspace::Tab::new(TabKind::Shell, root.clone());
        let name = format!("cozzle-{}-{}", tab.id, std::process::id());
        let tcp = self
            .ipc_env
            .iter()
            .find(|(k, _)| k == "COZZLE_ADDR")
            .map(|(_, v)| v.clone());
        // The hook channel. Linux: a per-tab Unix socket mounted into this container only, which works
        // without a network. macOS: the runtime VM cannot pass a host socket through, so the loopback
        // port through the runtime's host alias. Either way the token speaks only for this tab.
        let socket = tcp.as_deref().and_then(|tcp| tab_socket(tab.id, tcp));
        let addr = match (&socket, &tcp) {
            (Some(_), _) => Some(format!("unix:{}", container::SOCKET)),
            (None, Some(tcp)) if network && cfg!(target_os = "macos") => tcp
                .rsplit_once(':')
                .map(|(_, port)| format!("{}:{port}", found.runtime.host_alias())),
            _ => None,
        };
        let hook = container::hook_binary().filter(|_| addr.is_some());
        let token = addr.as_ref().map(|_| crate::ipc::scoped_token(tab.id));
        let mut env = Vec::new();
        if let (Some(addr), Some(token)) = (&addr, &token) {
            env.extend([
                ("COZZLE_ADDR".to_owned(), addr.clone()),
                ("COZZLE_TOKEN".to_owned(), token.clone()),
                ("COZZLE_TAB".to_owned(), tab.id.to_string()),
            ]);
        }
        #[cfg(unix)]
        // SAFETY: getgid cannot fail.
        let (uid, gid) = (crate::pty_proto::my_uid(), unsafe { libc::getgid() });
        #[cfg(not(unix))]
        let (uid, gid) = (1000, 1000);
        let volume = container::volume_name(&repo);
        let home = crate::sessions::home_dir();
        let line = container::agent_line(agent, hook.is_some());
        let spec = container::Spec {
            runtime: found.runtime,
            name: &name,
            image: &image,
            workspace: &root,
            home: home.as_deref(),
            volume: &volume,
            uid,
            gid,
            network,
            env: &env,
            hook: hook.as_deref(),
            socket: socket.as_ref().map(|(p, _)| p.as_path()),
            git: &git,
            command: &line,
        };
        let run = container::run_args(&spec);
        let state = container::state_dir(tab.id);
        if let Some(dir) = &state {
            let _ = std::fs::remove_dir_all(dir);
        }
        // The Running value owns the token, socket and records, and drops them on any error below.
        let mut running = container::Running {
            script: String::new(),
            program: found.program.clone(),
            name: name.clone(),
            token,
            state,
            socket,
        };
        let run = run?;
        if found.runtime == Runtime::Docker {
            steps.push(container::chown_args(&volume, &image, uid, gid));
        }
        steps.push(run);
        running.script = container::script(&found.program, &steps);
        tab.title = crate::agent_cli::by_id(agent).map(|c| c.label.to_owned());
        tab.container = Some(running);
        let ws = &mut self.workspaces[w];
        ws.tabs.push(tab);
        ws.open = true;
        let index = ws.tabs.len() - 1;
        self.select_tab(w, index);
        self.focus_active(window, cx);
        Ok(())
    }

    /// The devcontainer image or build comes from the repository, so it waits for the user, who sees the
    /// exact image reference or build command. The answer lasts until the app quits; "No" uses the
    /// image from Settings.
    #[allow(clippy::too_many_arguments)]
    fn ask_container_repo(
        &mut self,
        w: usize,
        agent: &'static str,
        root: PathBuf,
        shown: String,
        build: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, yes) = if build {
            (tr("container.build_confirm"), tr("container.build"))
        } else {
            (tr("container.image_confirm"), tr("container.use_image"))
        };
        let answers = [
            PromptButton::ok(yes),
            PromptButton::new(tr("container.use_settings_image")),
            PromptButton::cancel(tr("common.cancel")),
        ];
        let answer = window.prompt(PromptLevel::Warning, title, Some(&shown), &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let yes = match answer.await {
                Ok(0) => true,
                Ok(1) => false,
                _ => return,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                // Workspaces may have moved while the prompt was open.
                let w = this.ws_index(&root).unwrap_or(w);
                this.container_consent.push((root, shown, yes));
                this.open_container_agent(w, agent, window, cx);
            });
        })
        .detach();
    }
}

/// The tab's app socket in the private runtime folder (Linux only; see `ipc::tab_socket`).
#[cfg(target_os = "linux")]
fn tab_socket(tab: usize, tcp: &str) -> Option<(PathBuf, std::sync::Arc<std::sync::atomic::AtomicBool>)> {
    let path = crate::pty_proto::private_dir().ok()?.join(format!("ct-{tab}.sock"));
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    crate::ipc::tab_socket(&path, tcp.to_owned(), stop.clone()).ok()?;
    Some((path, stop))
}

#[cfg(not(target_os = "linux"))]
fn tab_socket(_: usize, _: &str) -> Option<(PathBuf, std::sync::Arc<std::sync::atomic::AtomicBool>)> {
    None
}
