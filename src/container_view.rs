//! "New Agent in Container": menu entries and the launch of a container tab. The run arguments and the
//! devcontainer reading are in `crate::container`.

use super::approval::Caller;
use super::commands::Answer;
use super::*;
use crate::container::{self, Runtime};

/// Agents offered in a container: the two cozzle integrates deeply.
const AGENTS: [&str; 2] = [crate::agent_cli::CLAUDE, crate::agent_cli::CODEX];

/// What the repository's devcontainer file asks to run, which the user confirms first.
enum RepoImage {
    Image(String),
    /// The real Dockerfile and its text.
    Build(container::Build, PathBuf, Vec<u8>),
}

/// That, as the user is asked about it.
struct Offer {
    /// The image, or the build command with the repository's own Dockerfile.
    shown: String,
    /// Of the Dockerfile: the same command builds something else once the file has changed.
    hash: String,
    what: RepoImage,
}

impl Offer {
    fn of(found: &container::Found, root: &Path) -> Result<Option<Self>, String> {
        let dev = container::devcontainer(root).unwrap_or_default();
        Ok(match (dev.image, dev.build) {
            (Some(image), _) => Some(Self { shown: image.clone(), hash: String::new(), what: RepoImage::Image(image) }),
            (None, Some(build)) => {
                let shown = container::script(&found.program, &[container::build_args(&build, &built_tag(root), None)]);
                let (file, hash, text) = build.recipe(root)?;
                let shown = shown.trim_start_matches("exec ").to_owned();
                Some(Self { shown, hash, what: RepoImage::Build(build, file, text) })
            }
            (None, None) => None,
        })
    }

    /// What the user's answer to it is kept under.
    fn key(&self) -> String {
        format!("{}\n{}", self.shown, self.hash)
    }
}

/// The name of the image that is built for `root`.
fn built_tag(root: &Path) -> String {
    format!("cozzle-dev-{}", container::key(&root.to_string_lossy()))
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

    /// `tab new --container <agent>`, after the user allows it. They are asked about the repository's own
    /// image apart, as from the menu.
    pub(super) fn container_command(
        &mut self,
        args: &super::commands::Args,
        me: Option<(usize, usize)>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let Some((w, _)) = me else {
            return Answer::Now(Err(super::cli_access::NO_TAB.into()));
        };
        let named = args.flags.get("--container").map(String::as_str);
        let agent = AGENTS.into_iter().find(|a| Some(*a) == named);
        let (Some(agent), 2, 1) = (agent, args.words.len(), args.flags.len()) else {
            return Answer::Now(Err(format!("tab new --container {}", AGENTS.join("|"))));
        };
        if !crate::policy::current().containers_allowed() {
            return Answer::Now(Err(tr("policy.off").into()));
        }
        let Some(found) = container::detect() else {
            return Answer::Now(Err(tr("container.error.no_runtime").into()));
        };
        let caller = Caller::now(self.caller_id(me));
        let title = tr_args("app.ask.card_action", &[("agent", &self.asker(caller.tab(), cx))]);
        // What they said about the repository's image before.
        let said = self.container_consent.clone();
        let answers = said.clone();
        let (root, own) = (self.workspaces[w].root.clone(), self.user_settings.container_image.clone());
        let own_image = own.clone();
        // The image it starts from, as `try_container_agent` picks it.
        let look = move || {
            let mut lines = vec![format!("tab new --container {agent}"), root.display().to_string()];
            let is_refused = |offer: &Offer| said.iter().any(|(at, what, yes)| !yes && *at == root && *what == offer.key());
            let hash = match Offer::of(&found, &root)?.filter(|offer| !is_refused(offer)) {
                Some(Offer { what: RepoImage::Image(image), .. }) => {
                    lines.push(image);
                    String::new()
                }
                Some(Offer { what: RepoImage::Build(build, file, _), hash, .. }) => {
                    lines.extend([format!("build {}", file.display()), format!("context {}", build.context.display())]);
                    hash
                }
                None => {
                    lines.push(own_image.clone().ok_or_else(|| tr("container.error.no_image").to_owned())?);
                    String::new()
                }
            };
            Ok((lines, hash.into_bytes()))
        };
        let tab = caller.tab();
        self.ask_about("tab new --container".into(), title, caller, reply, window, cx, look, move |this, _, _, window, cx| {
            if this.user_settings.container_image != own || this.container_consent != answers {
                return Answer::Now(Err("the image changed while the user was asked; try again".into()));
            }
            let Some((w, _)) = tab.and_then(|id| this.find_tab(id)) else {
                return Answer::Now(Err("the tab is gone".into()));
            };
            let before: Vec<usize> = this.workspaces[w].tabs.iter().map(|t| t.id).collect();
            if let Err(key) = this.try_container_agent(w, agent, window, cx) {
                return Answer::Now(Err(tr(key).to_owned()));
            }
            cx.notify();
            let made = this.workspaces[w].tabs.iter().map(|t| t.id).find(|id| !before.contains(id));
            Answer::Now(Ok(serde_json::json!({ "id": made, "asks_user": made.is_none() })))
        })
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
        let offer = Offer::of(&found, &root).map_err(|_| "container.error.path")?;
        let mut build = None;
        let repo_image = match offer {
            Some(offer) => match self.container_answer(&root, &offer.key()) {
                None => {
                    self.ask_container_repo(agent, root, offer, window, cx);
                    return Ok(());
                }
                Some(true) => Some(match offer.what {
                    RepoImage::Image(image) => image,
                    RepoImage::Build(plan, _, text) => {
                        build = Some((plan, text));
                        built_tag(&root)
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
        container::sweep_state();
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
        let mut steps = Vec::new();
        if let Some((plan, text)) = build {
            // From the text the user agreed to: the terminal starts later, and the file can change until then. The
            // copy goes with the tab.
            let dir = running.state.as_deref().ok_or("container.error.path")?;
            let (copy, ignore) = plan.with_copy(&text, dir, &root, found.runtime)?;
            steps.push(container::build_args(&copy, &image, ignore.as_deref()));
        }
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
    fn ask_container_repo(
        &mut self,
        agent: &'static str,
        root: PathBuf,
        offer: Offer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, yes) = if matches!(offer.what, RepoImage::Build(..)) {
            (tr("container.build_confirm"), tr("container.build"))
        } else {
            (tr("container.image_confirm"), tr("container.use_image"))
        };
        let answers = [
            PromptButton::ok(yes),
            PromptButton::new(tr("container.use_settings_image")),
            PromptButton::cancel(tr("common.cancel")),
        ];
        let answer = window.prompt(PromptLevel::Warning, title, Some(&offer.shown), &answers, cx);
        let caller = self.calling_tab;
        cx.spawn_in(window, async move |this, cx| {
            let yes = match answer.await {
                Ok(0) => true,
                Ok(1) => false,
                _ => return,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                // Workspaces may have moved while the prompt was open.
                let Some(w) = this.ws_index(&root) else { return };
                this.container_consent.push((root, offer.key(), yes));
                this.run_for(caller, |this| this.open_container_agent(w, agent, window, cx));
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

/// The container menu and launch with a pretend runtime (`container::TEST_RUNTIME`): nothing is
/// started, the test reads the script the tab's terminal would run. Each test has its own home,
/// because a launch writes the tab's hook record folder there.
#[cfg(all(test, unix))]
mod tests {
    use std::path::{Path, PathBuf};

    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, AppWindow};
    use crate::container::{self, Found, Runtime};
    use crate::i18n::tr;
    use crate::menu::Entry;

    fn pretend(runtime: Option<Runtime>) {
        let found = runtime.map(|runtime| Found { runtime, program: PathBuf::from("/opt/fake/bin/podman") });
        container::TEST_RUNTIME.with_borrow_mut(|r| *r = Some(found));
    }

    fn open(cx: &mut TestAppContext, root: &Path, image: Option<&str>) -> AppWindow {
        let settings = match image {
            Some(image) => format!(r#"{{ "systemNotifications": false, "keepAwake": false, "containerImage": "{image}" }}"#),
            None => test_ui::QUIET_SETTINGS.to_owned(),
        };
        test_ui::open_app_with(cx, &[root], &settings)
    }

    /// The container script of the active tab, if it is a container tab.
    fn script(app: &AppWindow, cx: &mut TestAppContext) -> Option<String> {
        app.read(cx, |a, _| {
            a.workspaces[0].tabs[a.active_tab].container.as_ref().map(|c| c.script.clone())
        })
    }

    fn newest_alert(app: &AppWindow, cx: &mut TestAppContext) -> Option<String> {
        app.read(cx, |a, _| a.alerts.first().map(|al| al.body.clone()))
    }

    fn reasons(app: &AppWindow, cx: &mut TestAppContext) -> Vec<Option<String>> {
        app.read(cx, |a, _| {
            a.container_entries(0)
                .into_iter()
                .filter_map(|e| match e {
                    Entry::Item { disabled, reason, .. } => Some(disabled.then(|| reason.map(|r| r.to_string()).unwrap_or_default())),
                    Entry::Separator => None,
                })
                .collect()
        })
    }

    #[gpui_kit::test]
    fn the_menu_says_why_containers_cannot_start(cx: &mut TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(module_path!(), "::the_menu_says_why_containers_cannot_start")) else {
            return;
        };
        let app = open(cx, &home, None);
        pretend(None);
        let no_runtime = Some(tr("container.error.no_runtime").to_owned());
        assert_eq!(reasons(&app, cx), [no_runtime.clone(), no_runtime]);
        app.act(cx, |a, window, cx| a.open_container_agent(0, crate::agent_cli::CLAUDE, window, cx));
        assert_eq!(newest_alert(&app, cx).as_deref(), Some(tr("container.error.no_runtime")));
        // With a runtime both agents are offered; without an image in Settings the launch says so.
        pretend(Some(Runtime::Podman));
        assert_eq!(reasons(&app, cx), [None, None]);
        app.act(cx, |a, window, cx| a.open_container_agent(0, crate::agent_cli::CODEX, window, cx));
        assert_eq!(newest_alert(&app, cx).as_deref(), Some(tr("container.error.no_image")));
        assert_eq!(script(&app, cx), None);
    }

    #[gpui_kit::test]
    fn the_settings_image_runs_the_agent_in_a_new_tab(cx: &mut TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(module_path!(), "::the_settings_image_runs_the_agent_in_a_new_tab")) else {
            return;
        };
        let repo = home.join("repo");
        std::fs::create_dir_all(repo.join(".git")).expect("temp home is writable");
        let app = open(cx, &repo, Some("ghcr.io/acme/dev:1"));
        pretend(Some(Runtime::Docker));
        let before = app.read(cx, |a, _| a.workspaces[0].tabs.len());
        app.act(cx, |a, window, cx| a.open_container_agent(0, crate::agent_cli::CLAUDE, window, cx));
        assert_eq!(app.read(cx, |a, _| a.workspaces[0].tabs.len()), before + 1);
        let script = script(&app, cx).expect("a container tab is in front");
        assert!(script.contains("ghcr.io/acme/dev:1") && script.contains("/opt/fake/bin/podman"), "{script}");
        // Docker gets the volume handed to the user first.
        assert!(script.matches("/opt/fake/bin/podman").count() >= 2, "{script}");
        let title = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].title.clone());
        assert_eq!(title.as_deref(), crate::agent_cli::by_id(crate::agent_cli::CLAUDE).map(|c| c.label));
    }

    #[gpui_kit::test]
    fn a_devcontainer_image_or_build_runs_only_after_the_user_agrees(cx: &mut TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::a_devcontainer_image_or_build_runs_only_after_the_user_agrees"
        )) else {
            return;
        };
        let repo = home.join("repo");
        std::fs::create_dir_all(repo.join(".devcontainer")).expect("temp home is writable");
        std::fs::write(repo.join(".devcontainer/devcontainer.json"), r#"{ "image": "repo/image:2" }"#).expect("writable");
        let app = open(cx, &repo, Some("mine:1"));
        pretend(Some(Runtime::Podman));
        let launch = |app: &AppWindow, cx: &mut TestAppContext| {
            app.act(cx, |a, window, cx| a.open_container_agent(0, crate::agent_cli::CODEX, window, cx));
        };
        launch(&app, cx);
        assert!(cx.has_pending_prompt(), "the repository's image is shown first");
        assert_eq!(script(&app, cx), None);
        cx.simulate_prompt_answer(tr("container.use_settings_image"));
        test_ui::settle(cx, app.window);
        let mine = script(&app, cx).expect("started with the Settings image");
        assert!(mine.contains("mine:1") && !mine.contains("repo/image:2"), "{mine}");
        // The answer is kept: the next launch asks nothing.
        launch(&app, cx);
        assert!(!cx.has_pending_prompt());
        // The card of the command shows the image that this answer leads to.
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let rx = app.command_later(cx, Some(tab), &["tab", "new", "--container", crate::agent_cli::CODEX]);
        let card = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, format!("{:?}", a.ask))));
        let (seq, card) = card.unwrap_or_else(|| panic!("no card: {:?}", rx.try_recv()));
        assert!(card.contains("mine:1") && !card.contains("repo/image:2"), "{card}");
        app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Deny, cx));
        test_ui::settle(cx, app.window);
        // A build is shown as its command, and Cancel starts nothing.
        std::fs::write(
            repo.join(".devcontainer/devcontainer.json"),
            r#"{ "build": { "dockerfile": "Dockerfile", "context": ".." } }"#,
        )
        .expect("writable");
        std::fs::write(repo.join(".devcontainer/Dockerfile"), "FROM scratch\n").expect("writable");
        let tabs = app.read(cx, |a, _| a.workspaces[0].tabs.len());
        launch(&app, cx);
        let (_, shown) = cx.pending_prompt().expect("the build is asked about");
        assert!(shown.contains("build"), "{shown}");
        cx.simulate_prompt_answer(tr("common.cancel"));
        test_ui::settle(cx, app.window);
        assert_eq!(app.read(cx, |a, _| a.workspaces[0].tabs.len()), tabs);
        launch(&app, cx);
        cx.simulate_prompt_answer(tr("container.build"));
        test_ui::settle(cx, app.window);
        let built = script(&app, cx).expect("started with the built image");
        assert!(built.contains("build") && built.contains("cozzle-dev-"), "{built}");
        // It builds from the text that was shown, whatever the repository's file holds by then, until the tab closes.
        std::fs::write(repo.join(".devcontainer/Dockerfile"), "FROM other\n").expect("writable");
        let id = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].id);
        let copy = container::state_dir(id).expect("a home").join("Dockerfile");
        assert!(built.contains(&format!("--file={}", copy.display())), "{built}");
        assert_eq!(std::fs::read_to_string(&copy).expect("reads"), "FROM scratch\n");
        drop(app.act(cx, |a, _, _| a.workspaces[0].tabs[a.active_tab].container.take()));
        assert!(!copy.exists());
    }

    #[gpui_kit::test]
    fn a_container_an_agent_asked_for_joins_its_sub_workspace(cx: &mut TestAppContext) {
        let Some(home) =
            crate::test_home::isolated(concat!(module_path!(), "::a_container_an_agent_asked_for_joins_its_sub_workspace"))
        else {
            return;
        };
        let repo = home.join("repo");
        std::fs::create_dir_all(repo.join(".devcontainer")).expect("temp home is writable");
        std::fs::write(repo.join(".devcontainer/devcontainer.json"), r#"{ "image": "repo/image:2" }"#).expect("writable");
        let app = open(cx, &repo, Some("mine:1"));
        pretend(Some(Runtime::Podman));
        let caller = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let id = caller.to_string();
        let run = |cx: &mut TestAppContext, args: &[&str]| {
            app.command(cx, Some(caller), args).unwrap_or_else(|e| panic!("{args:?}: {e}"))
        };
        run(cx, &["workspace", "sub", "new", "web"]);
        run(cx, &["tab", "move", &id, "--sub", "web"]);
        let elsewhere = run(cx, &["tab", "new", "terminal", "--new", "--no-sub"])["id"].to_string();
        // The first one also waits for the answer about the repository's image.
        for asks_about_image in [true, false] {
            run(cx, &["tab", "select", &elsewhere]);
            let rx = app.command_later(cx, Some(caller), &["tab", "new", "--container", crate::agent_cli::CODEX]);
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq));
            let seq = seq.unwrap_or_else(|| panic!("no card: {:?}", rx.try_recv()));
            app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Allow, cx));
            test_ui::settle(cx, app.window);
            assert_eq!(cx.has_pending_prompt(), asks_about_image);
            if asks_about_image {
                cx.simulate_prompt_answer(tr("container.use_settings_image"));
                test_ui::settle(cx, app.window);
            }
        }
        let subs = app.read(cx, |a, _| {
            let containers = a.workspaces[0].tabs.iter().filter(|tab| tab.container.is_some());
            containers.map(|tab| tab.sub.clone()).collect::<Vec<_>>()
        });
        assert_eq!(subs, vec![Some("web".to_owned()); 2]);
    }

    #[gpui_kit::test]
    fn the_answer_starts_nothing_once_its_workspace_is_closed(cx: &mut TestAppContext) {
        let Some(home) =
            crate::test_home::isolated(concat!(module_path!(), "::the_answer_starts_nothing_once_its_workspace_is_closed"))
        else {
            return;
        };
        let (repo, other) = (home.join("repo"), home.join("other"));
        std::fs::create_dir_all(repo.join(".devcontainer")).expect("temp home is writable");
        std::fs::create_dir_all(&other).expect("temp home is writable");
        std::fs::write(repo.join(".devcontainer/devcontainer.json"), r#"{ "image": "repo/image:2" }"#).expect("writable");
        let settings = r#"{ "systemNotifications": false, "keepAwake": false, "containerImage": "mine:1" }"#;
        let app = test_ui::open_app_with(cx, &[&repo, &other], settings);
        pretend(Some(Runtime::Podman));
        app.act(cx, |a, window, cx| a.open_container_agent(0, crate::agent_cli::CODEX, window, cx));
        assert!(cx.has_pending_prompt());
        app.act(cx, |a, _, cx| a.remove_workspace_now(0, cx));
        cx.simulate_prompt_answer(tr("container.use_settings_image"));
        test_ui::settle(cx, app.window);
        let left = app.read(cx, |a, _| {
            let tabs = a.workspaces.iter().flat_map(|w| &w.tabs);
            (a.workspaces.len(), tabs.filter(|t| t.container.is_some()).count())
        });
        assert_eq!(left, (1, 0));
    }
}
