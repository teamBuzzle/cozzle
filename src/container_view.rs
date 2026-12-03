//! "New Agent in Container": menu entries and the launch of a container tab. The run arguments and the
//! devcontainer reading are in `crate::container`.

use super::*;
use crate::container::{self, Runtime};

/// Agents offered in a container: the two cozzle integrates deeply.
const AGENTS: [&str; 2] = [crate::agent_cli::CLAUDE, crate::agent_cli::CODEX];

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
        let repo = ws.worktree_of.clone().unwrap_or_else(|| root.clone());
        // Repository settings never choose the image: only the user file or the devcontainer file,
        // whose build the user confirms with the exact command.
        let dev = container::devcontainer(&root).unwrap_or_default();
        let mut steps = Vec::new();
        let image = if let Some(image) = dev.image {
            image
        } else if let Some(build) = &dev.build {
            let tag = format!("cozzle-dev-{}", container::key(&root.to_string_lossy()));
            let args = container::build_args(build, &tag);
            let command = container::script(&found.program, std::slice::from_ref(&args));
            let command = command.trim_start_matches("exec ").to_owned();
            if !self.container_consent.contains(&(root.clone(), command.clone())) {
                self.ask_container_build(w, agent, root, command, window, cx);
                return Ok(());
            }
            steps.push(args);
            tag
        } else {
            self.user_settings
                .container_image
                .clone()
                .ok_or("container.error.no_image")?
        };
        let network = self.user_settings.container_network != "off";
        let mut tab = crate::workspace::Tab::new(TabKind::Shell, root.clone());
        let name = format!("cozzle-{}-{}", tab.id, std::process::id());
        // The hook bridge: a token that speaks only for this tab, sent to the host's loopback alias.
        let port = self
            .ipc_env
            .iter()
            .find(|(k, _)| k == "COZZLE_ADDR")
            .and_then(|(_, v)| v.rsplit_once(':'))
            .map(|(_, port)| port.to_owned());
        let token = (network && port.is_some()).then(|| crate::ipc::scoped_token(tab.id));
        let mut env = Vec::new();
        if let (Some(token), Some(port)) = (&token, &port) {
            env.extend([
                ("COZZLE_ADDR".to_owned(), format!("{}:{port}", found.runtime.host_alias())),
                ("COZZLE_TOKEN".to_owned(), token.clone()),
                ("COZZLE_TAB".to_owned(), tab.id.to_string()),
                ("COZZLE_WORKSPACE".to_owned(), container::WORKSPACE.to_owned()),
            ]);
        }
        // The host CLI runs in the container only when both are Linux.
        let cli = cfg!(target_os = "linux")
            .then(|| self.ipc_env.iter().find(|(k, _)| k == "COZZLE_CLI"))
            .flatten()
            .filter(|_| token.is_some())
            .map(|(_, v)| PathBuf::from(v));
        if cli.is_some() {
            env.push(("COZZLE_CLI".to_owned(), container::CLI.to_owned()));
        }
        #[cfg(unix)]
        // SAFETY: getgid cannot fail.
        let (uid, gid) = (crate::pty_proto::my_uid(), unsafe { libc::getgid() });
        #[cfg(not(unix))]
        let (uid, gid) = (1000, 1000);
        let volume = container::volume_name(&repo);
        let home = crate::sessions::home_dir();
        let line = container::agent_line(agent);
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
            cli: cli.as_deref(),
            command: &line,
        };
        let run = container::run_args(&spec).inspect_err(|_| {
            if let Some(token) = &token {
                crate::ipc::revoke(token);
            }
        })?;
        if found.runtime == Runtime::Docker {
            steps.push(container::chown_args(&volume, &image, uid, gid));
        }
        steps.push(run);
        tab.title = crate::agent_cli::by_id(agent).map(|c| c.label.to_owned());
        tab.container = Some(container::Running {
            script: container::script(&found.program, &steps),
            program: found.program,
            name,
            token,
        });
        let ws = &mut self.workspaces[w];
        ws.tabs.push(tab);
        ws.open = true;
        let index = ws.tabs.len() - 1;
        self.select_tab(w, index);
        self.focus_active(window, cx);
        Ok(())
    }

    /// Building a devcontainer Dockerfile runs the repository's build steps, so it waits for the user,
    /// who sees the exact command. The answer lasts until the app quits.
    fn ask_container_build(
        &mut self,
        w: usize,
        agent: &'static str,
        root: PathBuf,
        command: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answers = [
            PromptButton::ok(tr("container.build")),
            PromptButton::cancel(tr("common.cancel")),
        ];
        let answer = window.prompt(
            PromptLevel::Warning,
            tr("container.build_confirm"),
            Some(&command),
            &answers,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                // Workspaces may have moved while the prompt was open.
                let w = this.ws_index(&root).unwrap_or(w);
                this.container_consent.push((root, command));
                this.open_container_agent(w, agent, window, cx);
            });
        })
        .detach();
    }
}
