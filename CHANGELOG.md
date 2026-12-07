# Changelog

All notable changes to cozzle. Generated from commit messages.

Releases after v0.21.2 are listed with their notes on [GitHub Releases](https://github.com/teamBuzzle/cozzle/releases); the release workflow no longer commits this file. Regenerate it with `git cliff -o CHANGELOG.md` in a pull request.

## [0.21.2](https://github.com/teamBuzzle/cozzle/releases/tag/v0.21.2) - 2026-12-07

### Bug fixes

- **deps:** Update serde_json to 1.0.157 for RUSTSEC-2026-0649 (#25) ([6eeaaa3](https://github.com/teamBuzzle/cozzle/commit/6eeaaa3896d99bb48ce52db0decf0cab56692850))
- **agents:** Show a subagent as working only when it really is (#27) ([4c27df8](https://github.com/teamBuzzle/cozzle/commit/4c27df8fa8d87e70231744a7fae7c8291849a940))
- **agents:** Leave Crush's new --normal alone and record checked agent CLI versions (#30) ([e8ebdf9](https://github.com/teamBuzzle/cozzle/commit/e8ebdf9a5a829cbadb630fbcaed00ccb3475cbe2))
- **agents:** Keep last known plan limits and make agent panel rows clickable (#33) ([b0404e1](https://github.com/teamBuzzle/cozzle/commit/b0404e180073ffededd4c66dd10d51fa2f88b73a))

### Documentation

- **readme:** Rewrite the README with a feature table, feature GIFs and supported agents (#23) ([5356bd4](https://github.com/teamBuzzle/cozzle/commit/5356bd44f3272cd0d3d065729aada9982825072d))
- **readme:** Show the icon and the name on one line (#31) ([85243be](https://github.com/teamBuzzle/cozzle/commit/85243be4cae3869d005c717c38ed9a2e0adf51bd))

## [0.21.1](https://github.com/teamBuzzle/cozzle/releases/tag/v0.21.1) - 2026-12-07

### Bug fixes

- **ci:** Pass Clippy on Linux and Windows, where macOS-only code is unused ([f217e2a](https://github.com/teamBuzzle/cozzle/commit/f217e2af642b3039c4fa547c18ff9ba8f03ebb5e))
- **repo:** Drop the broken external pull request workflow and fix the winget manifest (#13) ([00b4eab](https://github.com/teamBuzzle/cozzle/commit/00b4eab19045324add3f07d859f1e2cd21bfd263))

### Documentation

- Show the OpenSSF Best Practices passing badge ([8276e1e](https://github.com/teamBuzzle/cozzle/commit/8276e1e4db6611ccaed942ec9db20ad1f29de45b))
- **agents:** Add branch, commit, pull request and review skills and a code quality rule (#7) ([10b90c9](https://github.com/teamBuzzle/cozzle/commit/10b90c9a47d9f955b8e75298021bb5a557434e05))
- Add governance, code of conduct, roadmap, architecture and assurance case (#8) ([3a30c11](https://github.com/teamBuzzle/cozzle/commit/3a30c115da5da01f852b29d0eaf5701ed7dd4f25))
- Accept pull requests from outside the team (#15) ([a619606](https://github.com/teamBuzzle/cozzle/commit/a619606a2e1267b82cd506d00940183291ab7baa))
- Add the REUSE compliance badge (#18) ([4d7aed9](https://github.com/teamBuzzle/cozzle/commit/4d7aed9cd478b63caf472766ee075f5dcae732d4))
- Add an enterprise security review page and OpenChain and Secure by Design self-assessments (#20) ([6f61e94](https://github.com/teamBuzzle/cozzle/commit/6f61e949fe245b2943913644e7bc02d2c94ee08c))

## [0.21.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.21.0) - 2026-12-07

### Features

- **app:** Keep local crash and hang reports and tell the user at the next launch ([d8ef3f5](https://github.com/teamBuzzle/cozzle/commit/d8ef3f5d3bf5903110f5d7b9dfef4d345309bc54))

### Bug fixes

- **lint:** Fix Clippy warnings across the code ([3d87a66](https://github.com/teamBuzzle/cozzle/commit/3d87a665c2c04d3f7426d9b21b8d3c06993393f6))
- **browser:** End a page press whose release never came so app clicks keep working ([4dd0463](https://github.com/teamBuzzle/cozzle/commit/4dd04630ee4ec64dc7e999a7b520fc36d4b4feb4))
- **editor:** Stop panics on multi-byte text and backwards server ranges ([01d67a0](https://github.com/teamBuzzle/cozzle/commit/01d67a0cb92c3fe11bca41438e11b23fd0748aaa))

### Documentation

- **readme:** Replace the demo GIF with one that also shows agents side by side and the permission card ([ef2a942](https://github.com/teamBuzzle/cozzle/commit/ef2a94274efcfcf96f1beb77a416b50011299434))
- Show CI, Scorecard and license badges and how cozzle is checked ([e9ffe8e](https://github.com/teamBuzzle/cozzle/commit/e9ffe8ef98ef1f219048bf79f5c58b2fe9b7815d))

## [0.20.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.20.0) - 2026-12-07

### Features

- **git:** Support GitLab, Gitea, Forgejo and Bitbucket hosts ([e70227c](https://github.com/teamBuzzle/cozzle/commit/e70227cd689b97a4247bb9d40a886b9f8ce30fbf))

### Bug fixes

- **git:** Never guess a self-hosted host that runs gh, glab or tea from the remote name ([5d9f2e9](https://github.com/teamBuzzle/cozzle/commit/5d9f2e9a4fab32810565381ea24bc5e3d5c32fe5))
- **browser:** Keep the save bar with the error when saving fails and stop pointing to a signed release for passkeys ([a7abc52](https://github.com/teamBuzzle/cozzle/commit/a7abc52255cfcf8c29be16256ae632bd6c092b20))

## [0.19.2](https://github.com/teamBuzzle/cozzle/releases/tag/v0.19.2) - 2026-12-03

### Bug fixes

- **agents:** Drop the yellow border around a tab that waits for you ([4a76d6d](https://github.com/teamBuzzle/cozzle/commit/4a76d6debcdaf39adf008ec423d74ec7c186943d))

## [0.19.1](https://github.com/teamBuzzle/cozzle/releases/tag/v0.19.1) - 2026-12-03

### Bug fixes

- **editor:** No crash when typing Korean and other multi-byte text in a file with a language server ([6fc2af8](https://github.com/teamBuzzle/cozzle/commit/6fc2af806a82323126847211ec5cd36315ce1a7f))

## [0.19.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.19.0) - 2026-12-03

### Features

- **agents:** Exact state for Gemini CLI, Qwen Code, Copilot CLI and OpenCode ([e9cc3f5](https://github.com/teamBuzzle/cozzle/commit/e9cc3f50021470eae43a09acca5c40f339abd774))
- **agents:** Aider rings the bell when it waits for you ([9a3a160](https://github.com/teamBuzzle/cozzle/commit/9a3a16009ee1a5b18fbc90e6b3c22d35e457c5a4))
- **editor:** Highlight 35 languages, adding SCSS, Dockerfile, Lua, Dart, Scala, Elixir, Zig, Vue and more ([3edb8cb](https://github.com/teamBuzzle/cozzle/commit/3edb8cbbe6ccaa45af4d20b7bdc04b4f78f0e664))
- **editor:** Find references, go to implementation, rename with preview, format and workspace symbols ([564650f](https://github.com/teamBuzzle/cozzle/commit/564650f4c3ca2d2b9ecf0ca2d4eaea8ca9c7c456))
- **editor:** Expand and shrink selection by syntax, bracket pair frame, soft wrap and whitespace toggles ([af9b9c4](https://github.com/teamBuzzle/cozzle/commit/af9b9c4210cffdb8f34748771f0c81c6c62bc6a0))
- **editor:** Go to file by fuzzy name, go to symbol in file, and go back and forward between jumps ([3fa5ec6](https://github.com/teamBuzzle/cozzle/commit/3fa5ec65a69cfbb3535150e37ce4ef1f8bd182e7))
- **editor:** Problems list, signature card while typing a call, and format on save ([475d9c0](https://github.com/teamBuzzle/cozzle/commit/475d9c07e9a322e64f430ed341a510346a08f9ff))
- **remote:** Run git, file reads and search on the server over the shared ssh connection ([72a52c7](https://github.com/teamBuzzle/cozzle/commit/72a52c72d2fc52042f260f83a45bb2a98b54d07c))
- **remote:** Files, editor, search and Git panels on remote workspaces ([cc8146c](https://github.com/teamBuzzle/cozzle/commit/cc8146c87481e061d4596225f9f9ae2ae84747a9))
- **agents:** Checkpoint the workspace at each agent turn and restore files ([8f5d697](https://github.com/teamBuzzle/cozzle/commit/8f5d697391aa243f8bfcf58a96b9f8c4f1a88354))
- **git:** Read GitHub pull requests, checks and issues through gh ([58f258f](https://github.com/teamBuzzle/cozzle/commit/58f258f8e6d5162e5129a829692d88e5bed82f37))
- **git:** Pull request card, issues list and issue agents in the Git panel ([6c2a1ef](https://github.com/teamBuzzle/cozzle/commit/6c2a1ef7d1e4c06320b89421cdc3473d21e6d793))
- **editor:** Change bars against the last commit and Revert Change ([3ca32e6](https://github.com/teamBuzzle/cozzle/commit/3ca32e6dda820315f33d41b21e7a1a52576f25dc))
- **agents:** Run an agent in an isolated docker or podman container ([f7050ee](https://github.com/teamBuzzle/cozzle/commit/f7050ee9b30b7da23e7b8387924292cab18f7491))
- **platform:** Keep Windows awake while agents work and send deletions to the Recycle Bin ([0b7b833](https://github.com/teamBuzzle/cozzle/commit/0b7b833982eef225ef36526ffa9493be880d3d63))
- **update:** Replace the binaries in place on Linux and Windows ([b67ea8a](https://github.com/teamBuzzle/cozzle/commit/b67ea8a89bb20e364d8e1c2329597bb387f9e497))
- **settings:** Show the notification sound switch only on macOS ([018c19b](https://github.com/teamBuzzle/cozzle/commit/018c19ba03cf37d4d97b7f9f9ea95459498836de))
- **platform:** Saved logins in an encrypted vault, safe rendering and a browser retry on Linux and Windows ([43fd656](https://github.com/teamBuzzle/cozzle/commit/43fd656343f48f29a7b0fa58c66864d9383148b7))
- **notify:** Click-through and Allow/Deny buttons on Linux notifications ([15e5a9f](https://github.com/teamBuzzle/cozzle/commit/15e5a9f2b391b0c0220c9da6f7a55d614aac4ca4))
- **agents:** Answer Qwen Code, Copilot CLI and OpenCode permission requests on the card ([5cc46f7](https://github.com/teamBuzzle/cozzle/commit/5cc46f782451cda90ba0c7e5b195c7401db571d0))
- **policy:** Add agentTabInput to forbid agent input into tabs they did not create ([778efde](https://github.com/teamBuzzle/cozzle/commit/778efded1006cd09b5303209a60cef47d0509e38))
- **tabs:** Copy Tab ID and agent control of any tab with per-tab approval ([f07431f](https://github.com/teamBuzzle/cozzle/commit/f07431f11284257e45fbccd9128f23b6ae2021f3))
- **browser:** Offer to save or update a password after the user signs in by hand ([97ee4ff](https://github.com/teamBuzzle/cozzle/commit/97ee4ffccfadf64a2b5b07e72affa374473a0a42))
- **editor:** Vim keys in file editor tabs, off by default ([70da62c](https://github.com/teamBuzzle/cozzle/commit/70da62ccf432cdfe0c1f841af6bbdedebf92bcfe))
- **editor:** Edit files up to 20 MB and show files up to 50 MB read-only ([a8f51e9](https://github.com/teamBuzzle/cozzle/commit/a8f51e9f71d168a1412c2931754be0a96a83852d))
- **graph:** Resizable graph columns and sideways scrolling in narrow tabs ([6ec5680](https://github.com/teamBuzzle/cozzle/commit/6ec568076857ad7714a0407140f018651d25d6e8))
- **debug:** Debug Adapter Protocol client, launch configurations and breakpoint state ([b34aa6b](https://github.com/teamBuzzle/cozzle/commit/b34aa6bd17228583ce63809a914674778e6b579b))
- **debug:** Debug panel, F5/F9/F10/F11 controls, gutter breakpoints and cozzle debug ([b4953fd](https://github.com/teamBuzzle/cozzle/commit/b4953fd7655b695a736619666799a453ff9942de))

### Bug fixes

- **agents:** Raise no alert for idle reminders, dialogs, unprompted turns or output-only busy ([17269ef](https://github.com/teamBuzzle/cozzle/commit/17269efb3022dc6a1f7ac2c33d5174ddc4b8d15b))
- **agents:** Say the agent, not Claude Code, when any agent waits for an answer ([50362c9](https://github.com/teamBuzzle/cozzle/commit/50362c90bb52526305103e6df8752bf85ef54bac))
- **i18n:** Restore the Japanese and Chinese strings dropped while merging checkpoints ([07f0330](https://github.com/teamBuzzle/cozzle/commit/07f03307b00451232bae10e8d1d497c26931abad))
- **remote:** Refuse saves through links that leave the root and use a fresh temp file ([308861f](https://github.com/teamBuzzle/cozzle/commit/308861f8a0d95e20e1c68af607c7f0f5fe6c626e))
- **containers:** Guard git metadata, confirm devcontainer images, forward hook state ([2249604](https://github.com/teamBuzzle/cozzle/commit/224960458d63d89a1d44eefd01bdef67e47df00a))
- **agents:** Key checkpoints by a stable tab key, name the asking agent, never sign ([dcfaf8e](https://github.com/teamBuzzle/cozzle/commit/dcfaf8e3861c47a55a4c7d1e48412653c4bb020d))
- **containers:** Mount the git dir read-only so nothing the container writes runs in the host's git ([1f3e8a6](https://github.com/teamBuzzle/cozzle/commit/1f3e8a64fbdbff9170c074dcced9aa4b6e704034))
- **editor:** Stop a deeply nested file from crashing the app while finding fold ranges ([bc9c0e1](https://github.com/teamBuzzle/cozzle/commit/bc9c0e1ddeda4ded0f74f3102f831e7699c2bc7f))
- **platform:** Use real paths without the Windows verbatim prefix, slash relative paths and detect rotated edit logs on Windows ([6f3c5a8](https://github.com/teamBuzzle/cozzle/commit/6f3c5a8241841a7c52b437d92c85a3b8b6b3b5da))
- **platform:** Match diff comment owners by real paths on Windows and find cozzle-cli in the target dir in tests ([3f7f5bb](https://github.com/teamBuzzle/cozzle/commit/3f7f5bb900c76ee35eb9fa450b06a64443649bc2))
- **logins:** Fail closed on Linux and Windows fills and harden the process before any secret ([696f79d](https://github.com/teamBuzzle/cozzle/commit/696f79dbf478fa5e0bc3647bb9b291ddcaf7d018))
- **logins:** Silence unreachable code warnings where agents cannot be asked ([bad620c](https://github.com/teamBuzzle/cozzle/commit/bad620c61700a7234c8ea7f3ecf6378dc02fc684))
- **browser:** Keep the eval mark across back/forward moves so a cached page an agent scripted gets no fill ([e825b86](https://github.com/teamBuzzle/cozzle/commit/e825b86358bd2cc781d4ae8808653e47f7c5697d))
- **tabs:** Prove the calling tab with a per-tab key and gate tab new --run reruns ([bfc7fb6](https://github.com/teamBuzzle/cozzle/commit/bfc7fb688dc928c752b1bdce2331e9d960b3d342))
- **tabs:** Never apply a grant to an unknown caller ([e2872ca](https://github.com/teamBuzzle/cozzle/commit/e2872ca56acf691e2ca336eab4d5697d173b3d9a))
- **tabs:** Agent team commands need a proven caller from that team ([8b94fb8](https://github.com/teamBuzzle/cozzle/commit/8b94fb8f5811f95758024c610a9ecd5ef8cf5800))
- **editor:** Move Expand and Shrink Selection off the editor's select keys outside macOS ([2daaa2e](https://github.com/teamBuzzle/cozzle/commit/2daaa2e2ab51d33122c42f65f194b6a2c308c4ea))
- **settings:** Keep the settings JSON under the macro recursion limit ([3b81b39](https://github.com/teamBuzzle/cozzle/commit/3b81b3991cc0b9508787bff0fd352cec0d5bd6c3))
- **debug:** Approval summary shows exactly what is sent, with control characters escaped ([6722fd5](https://github.com/teamBuzzle/cozzle/commit/6722fd5d53f33fdc733c1596fe616829acf11179))
- **debug:** Escape every control, format and separator character in the approval prompt ([a4aaf04](https://github.com/teamBuzzle/cozzle/commit/a4aaf048f7092e25824c88a6bd1314dac9e60b84))
- **debug:** Eval grants need a proven caller tab, end with the tab or session, and are audited ([7ac3b1f](https://github.com/teamBuzzle/cozzle/commit/7ac3b1f0f1c40538a3b82553bf1c004f7a2db39c))

### Performance

- **editor:** Keep bracket matching, change bars and expand selection bounded on large files ([41b49ac](https://github.com/teamBuzzle/cozzle/commit/41b49acac8f6a8363ba799ddd4eb6073df03cffa))
- **editor:** Scan only the text around the cursor for word completion in big files ([ad19acc](https://github.com/teamBuzzle/cozzle/commit/ad19acc308a70f982198434e7e55815167bb8295))

### Documentation

- Explain why cozzle takes changes through issues and not outside pull requests ([13ba082](https://github.com/teamBuzzle/cozzle/commit/13ba082e72281a01bef037e2312e1ef9a2ced92b))
- Add a maintainer guide for upgrades, agent format changes, dependency PRs and releases ([0f64e4e](https://github.com/teamBuzzle/cozzle/commit/0f64e4efc7e4a2abbb0563d5aaf5ccd12f2f7b76))
- **readme:** Name MDM in the organization policy line ([48d720f](https://github.com/teamBuzzle/cozzle/commit/48d720f89e9bd7ea53ee4b6b25d28e83828783d2))
- Say what can be added to cozzle and record the debugger design ([423372b](https://github.com/teamBuzzle/cozzle/commit/423372bf3bfa938dd5f8f98cb20f4c2b410dc003))
- Say what the editor does and that larger changes go through the agent ([1dae118](https://github.com/teamBuzzle/cozzle/commit/1dae11883f371d3c31df298b0b8aa6f36e846789))
- **readme:** Drop the stale 12-language and old language-server lines and describe the editor as it is now ([f6a7d58](https://github.com/teamBuzzle/cozzle/commit/f6a7d58d925ead7502ae7dd3df15888578ab2cc3))
- **security:** Say who maintains cozzle, since when, and how fixes reach users ([841d90f](https://github.com/teamBuzzle/cozzle/commit/841d90fa5a3dc73728c577e08d48d99f0f4e4430))
- State that cozzle has no remote control from phones, by design ([17f0c1b](https://github.com/teamBuzzle/cozzle/commit/17f0c1bd142770e357eaa1acabb3c6cf9cf41c85))
- Explain why saved logins stay macOS-only and describe platform CI ([b6dbc2a](https://github.com/teamBuzzle/cozzle/commit/b6dbc2aa7bf32cae75e78010b74dca3c4be4837a))
- **readme:** Say who maintains cozzle and since when, in all languages ([daeeab7](https://github.com/teamBuzzle/cozzle/commit/daeeab7717bded4ed073485c79ea4f65443e33dd))
- **readme:** Large-file limits and notification buttons on Linux ([98c85e0](https://github.com/teamBuzzle/cozzle/commit/98c85e0a5ffefdb8832d27c711c5b8bff91cd85b))

## [0.18.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.18.0) - 2026-12-03

### Features

- **settings:** Pick Save for all or Save to project once at the top of Settings ([22c937b](https://github.com/teamBuzzle/cozzle/commit/22c937bcb14c9181e831226707f4a98a71739a6e))

### Documentation

- **readme:** Cover remote folders, request card, subagent states, notification switches and signed updates ([4a7a567](https://github.com/teamBuzzle/cozzle/commit/4a7a5670d4efd07458ca60f402902d46cefc21ed))
- **wiki:** Point terminal scroll speed at its new Settings row ([5179260](https://github.com/teamBuzzle/cozzle/commit/5179260a10bc80243fcbb3c27e7a6389806a8294))

## [0.17.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.17.0) - 2026-12-03

### Features

- **settings:** Add a Scroll speed row for terminalScrollMultiplier ([1c0dcd8](https://github.com/teamBuzzle/cozzle/commit/1c0dcd837084feb29719dea7be02b348775e8fd2))
- **notifications:** Add per-kind switches and a sound switch under system notifications ([d41b334](https://github.com/teamBuzzle/cozzle/commit/d41b3341d0fa86f8836628397c51a32eec9eea3e))
- **editor:** Add editorAgentTimeout for one-shot Fix with Agent / Ask Agent runs ([3830717](https://github.com/teamBuzzle/cozzle/commit/3830717994143bdde05905995f80a6f958808c5d))
- **policy:** Add off-only remoteWorkspaces and designMode keys ([23dd4d9](https://github.com/teamBuzzle/cozzle/commit/23dd4d9801a1177ceb5b0428708f2892b3e18937))
- **policy:** Add on-only agentLoginConfirm key that locks the saved-login prompt on ([ab2b1ce](https://github.com/teamBuzzle/cozzle/commit/ab2b1ced070244393e9608877cfb643b363a11ec))
- **settings:** Edit your own settings by default and make project overrides an explicit choice ([d90f505](https://github.com/teamBuzzle/cozzle/commit/d90f5055eb6b4eb8adf93f2360af62125b6a0336))

### Bug fixes

- **agent:** Show only the state on sidebar subagent rows, not a ticking time ([c5ce9df](https://github.com/teamBuzzle/cozzle/commit/c5ce9df57323751c354e85cc50203c49ce8a96a7))
- **agent:** Drop the running time from the subagent tab header too ([6844aa9](https://github.com/teamBuzzle/cozzle/commit/6844aa9eefcda0fff62f71f7408de674a74d5e3e))
- **permissions:** Ask for camera and microphone before sending users to an empty settings pane ([215c3f1](https://github.com/teamBuzzle/cozzle/commit/215c3f1886c6e57e00368166fbc453ecca6e0da4))
- **settings:** Keep current values when the user file does not parse and never overwrite it ([ca25e24](https://github.com/teamBuzzle/cozzle/commit/ca25e246a874501aa499f18a81f7c3c7c132e666))
- **browser:** Ask before agents use saved logins by default ([c8de908](https://github.com/teamBuzzle/cozzle/commit/c8de908773712a01ce31385252126a1c2c730853))
- **settings:** Hide the per-kind notification switches while system notifications are off ([ccfa623](https://github.com/teamBuzzle/cozzle/commit/ccfa62363855ed0b9088d7a258ca5d89753612c9))
- **agent:** Give a shared Claude Code session's events only to the owner's tab ([351c3f0](https://github.com/teamBuzzle/cozzle/commit/351c3f0175b7cff2e653a1f9f7d18fb87b0a43e4))

## [0.16.1](https://github.com/teamBuzzle/cozzle/releases/tag/v0.16.1) - 2026-12-03

### Bug fixes

- **browser:** Scroll the device preset row sideways instead of clipping it in a narrow pane ([561054b](https://github.com/teamBuzzle/cozzle/commit/561054b1873292dcf7b2417747f4a06cf884b3f0))

## [0.16.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.16.0) - 2026-12-03

### Features

- **git:** Comment on diff lines and send the comments to the agent ([0e049c3](https://github.com/teamBuzzle/cozzle/commit/0e049c303546b898d035695c3fe54e63ebdef692))
- **workspace:** Open remote folders over SSH ([7348bcf](https://github.com/teamBuzzle/cozzle/commit/7348bcfb003b216beea994b3447824b9918aab84))
- **agents:** Clear requests on hook events and redesign the request card ([6f4d8d5](https://github.com/teamBuzzle/cozzle/commit/6f4d8d5e49cc13431b6a8f3cd57ce39ca96c52b1))
- **browser:** Add Design Mode to pick a page element and send it to the agent ([7a69b35](https://github.com/teamBuzzle/cozzle/commit/7a69b35a3f61577e25967ecd805c0f9c12547e2d))
- **update:** Sign release checksums and verify them before installing ([995c96e](https://github.com/teamBuzzle/cozzle/commit/995c96e0283bc2f9df95d69f74d4a937ed854c62))

### Bug fixes

- **agent:** Give a shared session to only the newest Claude Code process ([471b1b8](https://github.com/teamBuzzle/cozzle/commit/471b1b8d0fea62f33d090058a961482f92bb271b))
- **agent:** Take subagent states only from explicit records ([de44ace](https://github.com/teamBuzzle/cozzle/commit/de44ace415976da419bd3b751de32d1a4bab7fa7))
- **agent:** Clear the ask card once the request resolves, add close and Go to Terminal ([b3b4808](https://github.com/teamBuzzle/cozzle/commit/b3b48083bacedaab1e70d6eeb63b1785aca02ee3))
- **browser:** Keep page text and source values out of Design Mode notes for non-local pages ([cdbf7ac](https://github.com/teamBuzzle/cozzle/commit/cdbf7ac4e5591685a3afb6229c9bb55e8a68a679))
- **update:** Refuse an older signed release served as the latest ([440d5cb](https://github.com/teamBuzzle/cozzle/commit/440d5cb17bbbd70968cdcd8f7201d8a15beac5a2))

## [0.15.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.15.0) - 2026-12-03

### Features

- **network:** Pass the macOS system proxy to the app's own curl calls ([e8ef9b6](https://github.com/teamBuzzle/cozzle/commit/e8ef9b65a3d40b1e79039d6d27f94a8f1606459d))
- **policy:** Add managed policy and a local audit log for organizations ([ecd8c81](https://github.com/teamBuzzle/cozzle/commit/ecd8c81ee3d7d17bd88385ca71acf8a10c97ba14))

### Bug fixes

- **policy:** Redact audit arguments by allowlist and honor the extensions policy for every new web view ([71df469](https://github.com/teamBuzzle/cozzle/commit/71df46969bd96e53360c989a785fff125c45f3dc))
- **policy:** Redact numeric text typed or sent through the CLI in the audit log ([03cb844](https://github.com/teamBuzzle/cozzle/commit/03cb844058d0e9ebabe64f9965d2360c78e36967))
- **alerts:** Name the source tab in agent and terminal notification titles ([6b21406](https://github.com/teamBuzzle/cozzle/commit/6b214069f3a5cf1a5f93f43496995c92ba17d82c))
- **dev:** Clean-dev.sh stopped at an unbound variable before cleaning anything ([684326b](https://github.com/teamBuzzle/cozzle/commit/684326b1263b57d05f7904c0d8df37a67f3fa3ef))

## [0.14.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.14.0) - 2026-11-30

### Features

- **worktree:** Run several agents on one task and compare their worktrees ([0cc4c95](https://github.com/teamBuzzle/cozzle/commit/0cc4c95f62b1c133e4ab335cb2da948ceef5a880))
- **editor:** Show commit info for the cursor line ([85e2c47](https://github.com/teamBuzzle/cozzle/commit/85e2c470514d4b57da2defbaac0b18563f8c14d6))
- **editor:** Explain problems and file errors in plain words ([88e65a7](https://github.com/teamBuzzle/cozzle/commit/88e65a7710a8674578d16dd67b7b2a118b319879))
- **editor:** Redesign the hover card and problem display ([0645ef0](https://github.com/teamBuzzle/cozzle/commit/0645ef05145f8e3c9462949ae58712eaf6951b4a))
- **editor:** Fix problems and ask about code with an agent ([487ec9a](https://github.com/teamBuzzle/cozzle/commit/487ec9a00f74ca7caabf16d60cff63645cdbc805))
- **agents:** Support other terminal coding agents from one table ([3ada89e](https://github.com/teamBuzzle/cozzle/commit/3ada89e583a04380879c4990b958d7612d48c6ae))

### Bug fixes

- **worktree:** Check the fan-out count before sizing the agent list ([69d216b](https://github.com/teamBuzzle/cozzle/commit/69d216bb7f5672a9aa8a2c6b6753dd53bcfd74eb))
- **git:** Stop repository config from running signature programs and odd-named drivers in background reads ([6690797](https://github.com/teamBuzzle/cozzle/commit/66907976ae4f6d338dd99a312d6f3762b75fa109))
- **update:** Keep downloads in a private per-user cache folder ([4f0393f](https://github.com/teamBuzzle/cozzle/commit/4f0393f9039a1ee09c1aad6582e78d801284cc1f))
- **files:** Skip links when copying folders outside unix ([880e0da](https://github.com/teamBuzzle/cozzle/commit/880e0da1c441b2bbb8ac90c1597932cb16837915))
- **worktree:** Treat a failed status as unknown and keep ignored files on take ([786c98e](https://github.com/teamBuzzle/cozzle/commit/786c98e4ec2001f6a0b01bb1ced9db297aafe2e7))
- **git:** Keep background status reads out of submodule worktrees ([f539d3b](https://github.com/teamBuzzle/cozzle/commit/f539d3b5fbee8444f8ca722a0affaadfb77093f1))
- **git:** Read numstat and grep output NUL-separated ([70482c6](https://github.com/teamBuzzle/cozzle/commit/70482c603eb16ea4949a085719165d7cf9364280))
- **graph:** Drop a commit detail that arrives for another commit ([479dce1](https://github.com/teamBuzzle/cozzle/commit/479dce18bd73b047387cb179346da5259bc18c53))
- **browser:** Set the page dialog button hover style once ([be11d89](https://github.com/teamBuzzle/cozzle/commit/be11d896f95395973055b1fcca3273413463c2c5))
- **cli:** Keep options inside free text and honor -- ([e57daf5](https://github.com/teamBuzzle/cozzle/commit/e57daf5823ac7416748b57047fe09f8e8b36da39))
- **terminal:** End dead shells, never stall the host on a slow app, and start one host ([2c76433](https://github.com/teamBuzzle/cozzle/commit/2c76433c35a7b817337ebb755270bb357ecb6354))
- **security:** Answer OSC 7501 only when Claude Code is in front ([e49999e](https://github.com/teamBuzzle/cozzle/commit/e49999e6c9a8e483c8a757c0d37d23691000349d))
- **terminal:** Do not panic on a non-ASCII shell name ([e6b09dd](https://github.com/teamBuzzle/cozzle/commit/e6b09dd56d8911c354e01a06ee4d61c3aad3c2e8))
- **security:** Limit unauthenticated CLI connections and compare tokens in constant time ([857c219](https://github.com/teamBuzzle/cozzle/commit/857c219a43d55eefbb273a7b3f3bf2b20b578107))
- **security:** Bound the unauthenticated CLI read by a total deadline ([2c94d10](https://github.com/teamBuzzle/cozzle/commit/2c94d103248881aaca0eea4871cf9389791f8207))
- **agents:** Notice a rotated edit record by its file id ([bb2b951](https://github.com/teamBuzzle/cozzle/commit/bb2b9516cc6e1dd2c9f4d9c621b1d8860f06e524))
- **agents:** Stop a user status line command that leaves a job holding stdout ([5ee44c4](https://github.com/teamBuzzle/cozzle/commit/5ee44c461308dfedafd11a938657689f2c3d5a65))
- **browser:** Forget a closed tab's dialog auto answers and records ([aa7f9ef](https://github.com/teamBuzzle/cozzle/commit/aa7f9eff62bb6a2464e6a195f651ac792701bdd9))
- **browser:** Give every screenshot its own file ([5480c54](https://github.com/teamBuzzle/cozzle/commit/5480c5491dd968aac607fed2dcda78283579024c))
- **browser:** Check only file navigations and honor user script excludes ([3daa140](https://github.com/teamBuzzle/cozzle/commit/3daa140ecc367d429aa349ede7405989de799ce1))
- **browser:** Decide navigations deny by default with frame info ([99b30fa](https://github.com/teamBuzzle/cozzle/commit/99b30fa7bfae106c88f526ea421d833fa3020f70))
- **browser:** Move cozzle's page messages into a separate script world ([7e67465](https://github.com/teamBuzzle/cozzle/commit/7e6746571bb9e40860e8946dc6a059c903b3d7c6))
- **browser:** Do not re-attach a ref after the page address changed ([529f192](https://github.com/teamBuzzle/cozzle/commit/529f192aa45b066e77d0d062704c2261403a41dc))
- **browser:** Report an open dialog instead of hanging while polling the page ([e04e9c5](https://github.com/teamBuzzle/cozzle/commit/e04e9c5cea4fa69562d34235c5061eed9eecf1d3))
- **browser:** Lock filled documents with one allowlist checked at command entry ([3c02e05](https://github.com/teamBuzzle/cozzle/commit/3c02e05ac060516d95487ebdaf3fc01e9c8f6ea1))
- **browser:** Give a background tab's page a usable size ([94d2a86](https://github.com/teamBuzzle/cozzle/commit/94d2a8677c20bd2a623ea5657e995ddd8c53070c))
- **git:** Keep blame and its message lookup from running repository-configured programs ([3e48a29](https://github.com/teamBuzzle/cozzle/commit/3e48a29f741d47ce7fe930650e5dc278b596347d))
- **lsp:** Start TypeScript 7 servers and show language server problems in the editor ([af4f381](https://github.com/teamBuzzle/cozzle/commit/af4f38146ee15020e51aa93f51be80682270d393))
- **editor:** Keep repository settings and web tools out of one-shot agent runs ([36a990d](https://github.com/teamBuzzle/cozzle/commit/36a990d69538126263c653ad92ec662d44ab653e))
- **update:** Match restore data to saved tabs by tab id ([519d1e1](https://github.com/teamBuzzle/cozzle/commit/519d1e171c166ad9e85dfef1a1cc69cd65da5fd1))
- **workspace:** Find the workspace by folder after a wait ([33dcd23](https://github.com/teamBuzzle/cozzle/commit/33dcd23fb4d5af25e1fcb04f19c4e2cfff1aabc1))
- **session:** Restore the viewed tab past tabs that do not come back ([83ed5f6](https://github.com/teamBuzzle/cozzle/commit/83ed5f664d292814f066ead3e63bf14a4c309990))
- **agent:** Ignore late session lists and overlapping config reads ([080d545](https://github.com/teamBuzzle/cozzle/commit/080d5459deb6e9460f13b7d20a9faffc07ee972d))
- **sidebar:** Fold a workspace to the real height of its subagent rows ([09b5195](https://github.com/teamBuzzle/cozzle/commit/09b519583c64e489975c713bdaa62fb9d5cc8643))
- **tabs:** Forget per-tab records when tabs and panes close ([3f2e48a](https://github.com/teamBuzzle/cozzle/commit/3f2e48a59f1b7f7b4b646a638157bb3a66414a20))
- **agent:** End the Linux sleep inhibitor with the app ([e455263](https://github.com/teamBuzzle/cozzle/commit/e455263cfe394eb27cea16059a4871f94542b1f0))

### Performance

- **git:** Cache the driver list and read at most four repositories at once ([3355e1f](https://github.com/teamBuzzle/cozzle/commit/3355e1f4e742dfbd51748c05336bdd9a83c78500))
- **graph:** Ask for each avatar once and wait after a failed lookup ([9b1161c](https://github.com/teamBuzzle/cozzle/commit/9b1161c49e542f85f313329f44924231636b0e78))
- **graph:** Fetch first only before actions that talk to the remote ([e18ec10](https://github.com/teamBuzzle/cozzle/commit/e18ec104302afd76d046279f4536bfeb2618f72e))
- **cli:** Run search, git, agents and upload reads off the main thread ([8d91e1d](https://github.com/teamBuzzle/cozzle/commit/8d91e1d28ee54cf0ffcd8f9334289bf95b9b4351))
- **sessions:** Count Codex messages once per record version ([347359b](https://github.com/teamBuzzle/cozzle/commit/347359b06ace24b4898d548b32a5dcded0be09c2))
- **agents:** Reuse reads of unchanged records and cache Codex record lookups ([9b3d4f4](https://github.com/teamBuzzle/cozzle/commit/9b3d4f4ba4b3e73a0943ba551b3f4940642af6b6))
- **browser:** Save session cookies once per burst of page commits ([9811785](https://github.com/teamBuzzle/cozzle/commit/98117850746da40301f239db2120dab974a463a6))
- **browser:** Stop re-finding a lost drawing target every frame ([fc93f66](https://github.com/teamBuzzle/cozzle/commit/fc93f6601804c6a321f678cb6dea6909a9c3fb2e))
- **session:** Save the session off the UI thread ([a0f93bc](https://github.com/teamBuzzle/cozzle/commit/a0f93bc74adec6f89ad555922185684b377b17aa))
- **app:** Skip per-frame and periodic work when nothing changed ([551978a](https://github.com/teamBuzzle/cozzle/commit/551978a17f68a6ee8f77fd63dded2d0fd959e551))

### Refactoring

- Share one shell quoting helper ([f998494](https://github.com/teamBuzzle/cozzle/commit/f998494185367854d6c9514b5818c64092386fbd))

### Documentation

- **readme:** 데모 GIF에서 끝 화면을 빼고 스크린샷 두 장을 가로로 나란히 둔다 ([7874910](https://github.com/teamBuzzle/cozzle/commit/7874910c32a8789b7c3b7a430bf18845971c880f))
- **readme:** 데모 GIF 이름을 바꿔 끝 화면이 든 옛 이미지 캐시를 피한다 ([2880cc4](https://github.com/teamBuzzle/cozzle/commit/2880cc47c861a419bf91d3b9748b3c265afb3c24))
- **wiki:** Use English UI labels and drop Korean text from English pages ([ebaf004](https://github.com/teamBuzzle/cozzle/commit/ebaf0049f516924c8f8cbde58dea7f059d146839))
- Translate project rules to English and make English the default ([2cc73c6](https://github.com/teamBuzzle/cozzle/commit/2cc73c6b1fbafc51b4e71f237e4d84040de100e7))
- **readme:** Surface parallel-agent features and refresh shortcuts ([3e7a9b6](https://github.com/teamBuzzle/cozzle/commit/3e7a9b6f5c7a69ef684764eeda2119360a83901b))
- **wiki:** Point Duplicate Tab to the command palette ([bb859ec](https://github.com/teamBuzzle/cozzle/commit/bb859ecf6a8e8f498e7cbd2bb625c425c86d096f))
- **readme:** Add parallel agents with worktrees to the features ([1631899](https://github.com/teamBuzzle/cozzle/commit/163189994b11ba66a57a33de66d2b7964d438819))
- **agent:** Rewrite the injected guide and skills per prompting best practices ([a47f03c](https://github.com/teamBuzzle/cozzle/commit/a47f03cc1e380ab34c5a3657a15426ed381fe1a8))
- **wiki:** Separate the agent sections on the security page ([6e15be7](https://github.com/teamBuzzle/cozzle/commit/6e15be71c97c610c1cdb48e5cbf15f7706d202bf))
- **readme:** List every feature in plain words and move technical detail to the wiki ([117b331](https://github.com/teamBuzzle/cozzle/commit/117b33171f5fc489da98dc6cb78ccfefa9b1da94))

## [0.13.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.13.0) - 2026-11-30

### Features

- **browser:** 검색 엔진에 다음·네이트·Yahoo! JAPAN·Baidu·Qwant·WEB.DE·UOL을 더한다 ([eac7d9b](https://github.com/teamBuzzle/cozzle/commit/eac7d9b686a27c8a3a8c950119203af395b97b0b))
- **browser:** 로컬 파일 주소(file://)를 연다 ([674c0ec](https://github.com/teamBuzzle/cozzle/commit/674c0ecf0d46485f08d4293f8588b78da8d15879))

### Bug fixes

- **browser:** 홈 폴더·맨 위 폴더의 로컬 파일은 그 파일만 읽게 연다 ([2007272](https://github.com/teamBuzzle/cozzle/commit/2007272ffb9489524c3bc1edbe8d86a6c00656de))

### Documentation

- **readme:** 첫 실행 안내·검색 엔진·화면 언어·Git 동작 설명을 실제 동작에 맞춘다 ([0d8d615](https://github.com/teamBuzzle/cozzle/commit/0d8d615ed834e7de5e64236f2e30476349899211))
- **install:** Homebrew 탭으로 설치하는 방법을 더하고 옛 cask 초안을 지운다 ([6daf831](https://github.com/teamBuzzle/cozzle/commit/6daf831243d1c0dee4a499b6c0737027a9323c32))
- **readme:** 소스 빌드의 설치 명령 요청을 네트워크 표에 적고 외부 PR을 닫는 이유를 밝힌다 ([ec628e7](https://github.com/teamBuzzle/cozzle/commit/ec628e7d78ee3e794658c73b796f5c845fc7389e))
- **readme:** 에이전트가 페이지에 표시하고 고치는 데모 GIF를 맨 위에 넣는다 ([05b6d00](https://github.com/teamBuzzle/cozzle/commit/05b6d001f5da447464da1b817e25aeab525b818b))

## [0.12.1](https://github.com/teamBuzzle/cozzle/releases/tag/v0.12.1) - 2026-11-30

### Bug fixes

- **browser:** MacOS가 아닌 빌드에서 웹 대화상자 카드 알림을 건너뛰어 Linux·Windows 빌드가 되게 한다 ([3feb41c](https://github.com/teamBuzzle/cozzle/commit/3feb41c8af3898e839b546518514301a3855be1b))

## [0.12.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.12.0) - 2026-11-30

### Features

- **agents:** 사이드바 서브에이전트를 끝난 뒤 5분·열린 기록 탭까지 남기고 오른쪽 클릭으로 기록 탭을 열고 닫는다 ([972f5db](https://github.com/teamBuzzle/cozzle/commit/972f5dba6b74cbb810d30d525e322e4c86220f8e))
- **worktree:** 에이전트마다 git worktree를 만들어 워크스페이스로 열고 병합·닫기를 한다 ([933c0bc](https://github.com/teamBuzzle/cozzle/commit/933c0bca80c94167cfdaa72a9e96e5fb51c7f9b8))
- **agents:** 차례 완료·권한 요청을 알리고 앱에서 답하며, OSC 7501과 훅으로 상태를 더 정확히 읽는다 ([3c74b70](https://github.com/teamBuzzle/cozzle/commit/3c74b7034e97c1ef557517ae67f888325dabbf53))
- **terminal:** 일하는 터미널이 있으면 종료 때 모두 끝내기·백그라운드에서 계속을 묻고, 권한 확인 생략을 기본 끔·터미널 직접 실행에만 붙이고, 잠자기 막기는 일하는 동안만(멈춘 뒤 30초) 하며 백그라운드에선 터미널 호스트가 이어 맡는다 ([55625a5](https://github.com/teamBuzzle/cozzle/commit/55625a51c6d748f13bd50fd56595a610c5176f27))
- **agent:** 안내를 플러그인 스킬로 옮기고 에이전트 팀 칸을 cozzle 탭으로 연다 ([4673054](https://github.com/teamBuzzle/cozzle/commit/4673054ef9793efd763cba36b24e64e88801f2e5))
- **split:** 가운데 영역을 워크스페이스마다 칸 트리로 나누고 에이전트가 여는 탭의 자리를 정한다 ([8ea3d42](https://github.com/teamBuzzle/cozzle/commit/8ea3d424b0959afc4b968c932a9b40bbc69566e0))

### Bug fixes

- **release:** Developer ID가 없으면 고정된 자체 서명 인증서로 서명해 업데이트 뒤에도 권한을 다시 묻지 않게 한다 ([c50e034](https://github.com/teamBuzzle/cozzle/commit/c50e034e85a2c8028bbfc92778621343b3841ad5))
- **git:** 같은 내용으로 다시 쓴 파일이 있어도 병합·리베이스 그만두기·건너뛰기·이어 가기가 되게 인덱스를 먼저 새로 고친다 ([b28ab9b](https://github.com/teamBuzzle/cozzle/commit/b28ab9b2af66fcb9f58570a73a1993a9b07b5ae8))
- **agents:** 풀리거나 끊긴 권한 요청에는 터미널에 답 키를 보내지 않는다 ([4088243](https://github.com/teamBuzzle/cozzle/commit/40882433d070c5e93746ce77362023cb2091bb3e))
- **terminal,browser:** 셸에 Ctrl+V를 보내지 않고, $BROWSER 링크를 링크 메뉴로 받고, 보지 않는 브라우저 탭을 창 밖에 둔다 ([25ce93b](https://github.com/teamBuzzle/cozzle/commit/25ce93b9d05a554ab9187d4083985bba7721b688))
- **browser:** 전체 페이지 스크린샷의 너비도 자르고 그림 넓이 상한을 두어 페이지가 정한 크기로 메모리를 다 쓰지 않게 한다 ([e67541f](https://github.com/teamBuzzle/cozzle/commit/e67541fc73641f75cd826df2f7634d9919385271))
- **split:** 칸이 하나뿐이면 좁은 창에서도 에이전트가 옆 칸 하나는 만들게 한다 ([65f8d5b](https://github.com/teamBuzzle/cozzle/commit/65f8d5bd8c4221850efa9972e42ef71f6c1adf90))
- **input:** 입력기를 켜도 ⌥+숫자가 돌고, 조합 끝의 ⌫가 앞 글자를 지우지 않으며, 웹 대화상자는 탭 위 카드로 띄운다 ([ff889cc](https://github.com/teamBuzzle/cozzle/commit/ff889ccdb8c5c85ddb98730107ba65519eed3013))

### Documentation

- MacOS 15 이상에서 막힌 우클릭 → 열기 대신 설치 스크립트와 그래도 열기를 안내한다 ([fd7ed8c](https://github.com/teamBuzzle/cozzle/commit/fd7ed8c5e08918d78fb2de42248883cdb93ae9d0))

## [0.11.1](https://github.com/teamBuzzle/cozzle/releases/tag/v0.11.1) - 2026-11-29

### Bug fixes

- **ui:** 브라우저 칸 위로 끌어도 경계·탭 끌기가 이어지고, 브라우저 칸을 눌러 옮기거나 탭을 놓을 수 있게 한다 ([b8673dd](https://github.com/teamBuzzle/cozzle/commit/b8673ddf4b3cab5bc50883debeb494989fae220a))

## [0.11.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.11.0) - 2026-11-29

### Features

- **settings:** 설정 화면을 왼쪽 분류·찾기·고급 접기로 다시 짠다 ([5d668c2](https://github.com/teamBuzzle/cozzle/commit/5d668c2e92f2b42389207a3e087a33e85039be68))

## [0.10.3](https://github.com/teamBuzzle/cozzle/releases/tag/v0.10.3) - 2026-11-29

### Bug fixes

- **browser:** 다른 창에 가려져도 보이는 탭의 페이지가 hidden이 되어 rAF·CSS 전환이 멈추지 않게 한다 ([c8df5e0](https://github.com/teamBuzzle/cozzle/commit/c8df5e0e23ec146e62ec4cf53a004e41fccacc33))
- **browser:** Browser call의 큰 결과를 잘라 버리지 않고 전체를 파일로 주며 --max로 길이를 고른다 ([c4b36ba](https://github.com/teamBuzzle/cozzle/commit/c4b36ba325c06c6db30d860b267f96fc28acfb0f))

## [0.10.2](https://github.com/teamBuzzle/cozzle/releases/tag/v0.10.2) - 2026-11-29

### Bug fixes

- **cli:** 앱을 다시 켠 뒤 살아남은 터미널에서도 cozzle 명령이 새 앱을 찾는다 ([0229fba](https://github.com/teamBuzzle/cozzle/commit/0229fba45de2a9abf04db239e50f0646f79866c8))
- **sidebar:** 보고 있는 워크스페이스에 닫기 단추를 늘 보이고 마지막 하나는 흐리게 까닭을 알린다 ([ebf60b8](https://github.com/teamBuzzle/cozzle/commit/ebf60b82b5d01216be51ae96be36a15f868b9312))
- **browser:** Draw 상자가 안쪽 스크롤·iframe·고정 요소·확대에서도 요소에 붙어 있게 한다 ([c96d532](https://github.com/teamBuzzle/cozzle/commit/c96d5320c51363619c8ead565931b6fd1df2302f))
- **browser:** 뒤에서 여는 탭과 에이전트 브라우저 명령이 사용자 화면·키 입력을 빼앗지 않게 하고 메뉴가 열려도 페이지를 숨기지 않는다 ([b56c674](https://github.com/teamBuzzle/cozzle/commit/b56c6743c3623b1a22b561f72bb308351007dae1))
- **browser:** 주소는 실제로 연 문서 주소로 보이고 open이 취소·실패한 이동을 오류로 답한다 ([66233e9](https://github.com/teamBuzzle/cozzle/commit/66233e93f499ec2e4c871d50508267df6ed24b90))
- **ui:** 나눠 보기 경계를 브라우저 옆에서도 끌고, 넘치는 탭 줄은 아이콘으로 줄인 뒤 가로로 굴린다 ([2821323](https://github.com/teamBuzzle/cozzle/commit/2821323d43a07eb5d83b1ceed3eed5c85d902e6a))

## [0.10.1](https://github.com/teamBuzzle/cozzle/releases/tag/v0.10.1) - 2026-11-29

### Bug fixes

- **browser:** JSON으로 못 바꾸는 eval 결과에 앱이 패닉으로 꺼지지 않게 결과를 직접 받는다 ([5ff8600](https://github.com/teamBuzzle/cozzle/commit/5ff86001ca33a473b84c0ec1f67af60298460826))

## [0.10.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.10.0) - 2026-11-29

### Features

- **graph:** 상세 칸 해시 옆에 복사 단추를 단다 ([0599e62](https://github.com/teamBuzzle/cozzle/commit/0599e62e4a21911182a8e5dce630d876c401d5dd))
- **notify:** 에이전트 알림을 화면 언어로 바꾸고 쉬는 알림을 마침으로 가름 ([a8a953c](https://github.com/teamBuzzle/cozzle/commit/a8a953c100b2406de588c1809a2c777491309063))

## [0.9.1](https://github.com/teamBuzzle/cozzle/releases/tag/v0.9.1) - 2026-11-29

### Bug fixes

- **graph:** 받아 둔 프로필 이미지를 7일마다 다시 묻고 예전 캐시를 버려 GitHub 사진을 먼저 보인다 ([5e3f222](https://github.com/teamBuzzle/cozzle/commit/5e3f2223568a59e35c97ff3ede098c90377341d0))

## [0.9.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.9.0) - 2026-11-29

### Features

- **agent:** Codex 하위 에이전트와 서브에이전트가 띄운 것을 사이드바에 보이고, 표시 없는 Claude Code 세션을 시작 시각으로 찾는다 ([2441fa3](https://github.com/teamBuzzle/cozzle/commit/2441fa332550ecb15a5659322d9522901bd6c952))

## [0.8.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.8.0) - 2026-11-29

### Features

- **graph:** 충돌을 읽고 확실한 덩어리는 AI 없이 저절로 푼다 ([02b1347](https://github.com/teamBuzzle/cozzle/commit/02b1347cc938360d5fc47b4238f09ce0131a23dd))
- **graph:** 그래프에서 충돌을 보고 이어 가기·건너뛰기·중단과 덩어리별 해결을 한다 ([b9e9f3b](https://github.com/teamBuzzle/cozzle/commit/b9e9f3b6c926cc1867f0b01bc95a5a936a43aed4))
- **graph:** 커밋 합치기·지우기·메시지 고치기, stash 이름표 메뉴, 흐린 항목의 까닭 ([87a0b4a](https://github.com/teamBuzzle/cozzle/commit/87a0b4af2b55158d328f5ac4e387bb9e4f12fe3a))

### Documentation

- **agent:** 사용자가 브라우저를 말하면 cozzle 브라우저를 쓰게 안내한다 ([6f95fbc](https://github.com/teamBuzzle/cozzle/commit/6f95fbcbe6db34e5526fde790e5ac96fd4bbdd78))

## [0.7.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.7.0) - 2026-11-29

### Features

- **graph:** 그래프 우클릭 메뉴를 무리별로 정리하고 빠진 동작을 채운다 ([c13cedb](https://github.com/teamBuzzle/cozzle/commit/c13cedbc94d9e08d34862f86394a9d223ddfb96e))

### Bug fixes

- **graph:** 접힌 라벨이 상세 칸 위로 겹치지 않게 하고 상세 칸의 체크아웃·브랜치 입력을 뺀다 ([28ac3db](https://github.com/teamBuzzle/cozzle/commit/28ac3db31b80849a641a0a03a76449db272a00e6))
- **agents:** 상태를 알리지 않는 에이전트 탭도 출력 흐름으로 작업 중을 보인다 ([bc9420c](https://github.com/teamBuzzle/cozzle/commit/bc9420c503bb898f1400cf73d08b0f69cca723f3))
- **agents:** 폴더의 최근 기록으로 짐작하지 않고 훅이 적은 세션으로 탭의 서브에이전트를 찾는다 ([0bd61bb](https://github.com/teamBuzzle/cozzle/commit/0bd61bb511c57b87a46b1cd2aebd1504523f6f06))
- **terminal:** 마우스를 쓰는 프로그램이 돌 때도 주소를 누르면 메뉴를 연다 ([bd125e3](https://github.com/teamBuzzle/cozzle/commit/bd125e3486f05573b041facb8cd9a8bbe1f71512))
- **ui:** 나눠 보기 경계를 양쪽으로 끌고, 업데이트 카드 단추를 오른쪽 아래로, 알림 읽음을 누를 때만 바꾼다 ([e87842c](https://github.com/teamBuzzle/cozzle/commit/e87842cb5b6d655ffda73af741f14b7b3bf35408))

## [0.6.1](https://github.com/teamBuzzle/cozzle/releases/tag/v0.6.1) - 2026-11-29

### Bug fixes

- **browser:** 로그인 저장 허락과 채우기 허락을 따로 묻는다 ([803c9a1](https://github.com/teamBuzzle/cozzle/commit/803c9a12ce69f177f47889c012a36a60147802a9))

## [0.6.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.6.0) - 2026-11-29

### Features

- **browser:** WebMCP 페이지 도구를 에이전트가 쓰게 한다 ([123eb0a](https://github.com/teamBuzzle/cozzle/commit/123eb0ac06f1ba6ec34de119c8859419b2e713fe))
- **browser:** 에이전트가 받은 로그인을 저장하고 여러 단계 로그인을 한 번에 끝낸다 ([2497b2c](https://github.com/teamBuzzle/cozzle/commit/2497b2cb1454eaf1cfaa26324a4323be12b6fc43))

### Bug fixes

- **graph:** 저절로 도는 가져오기는 https·ssh만 쓰고 git 프록시 명령을 막는다 ([b27c938](https://github.com/teamBuzzle/cozzle/commit/b27c938f7effa55e8f4e528b982dad4f9451c9e5))
- 창 자리·크기·모양을 세션에 적어 다시 켤 때(업데이트 뒤 포함) 그대로 연다 ([471b974](https://github.com/teamBuzzle/cozzle/commit/471b974bf714502d252e3c980376466a4af58b6d))
- **agents:** Claude·codex를 띄울 때 셸이 물려받은 세션 표시 변수를 지운다 ([071278b](https://github.com/teamBuzzle/cozzle/commit/071278b06adabec62b9ac090acbc04f121a06284))
- **agents:** 서브에이전트 보기 머리 줄을 앱 글꼴로 다시 짜고 기록 파일이 없을 때 알린다 ([93c75d6](https://github.com/teamBuzzle/cozzle/commit/93c75d6e6be83eb39ad60736b9f568389a7c4c33))
- **browser:** 페이지 도구를 부른 문서에는 로그인 정보를 채우지 않는다 ([896a65e](https://github.com/teamBuzzle/cozzle/commit/896a65e3ca9dab07fb0a4ca84e1d528f4b08fff2))
- **files:** AI 편집 중 목록이 Claude Code 훅의 편집 기록도 읽는다 ([6b926ce](https://github.com/teamBuzzle/cozzle/commit/6b926ce27c06f78617ea137e31ae9c73105be6df))

### Documentation

- **agent:** 페이지 도구를 부른 뒤에는 로그인을 채우지 않는다고 안내한다 ([d358a91](https://github.com/teamBuzzle/cozzle/commit/d358a91113cd23db379b8655e220ecfe0f28ca41))

## [0.5.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.5.0) - 2026-11-29

### Features

- **graph:** 하위 저장소가 여럿이면 그래프 탭 이름에 보고 있는 저장소를 붙인다 ([a192f86](https://github.com/teamBuzzle/cozzle/commit/a192f86669e795c5a4f969c59b8c74f43cb3296d))
- **notify:** 알림을 누르면 알림이 나온 화면으로 간다 ([818d3d2](https://github.com/teamBuzzle/cozzle/commit/818d3d2ee0928566ad7299388e3bec6122c00929))
- **graph:** 그래프가 보일 때와 바꾸는 동작 전에 fetch하고 새로고침 단추를 뺀다 ([370bf6b](https://github.com/teamBuzzle/cozzle/commit/370bf6b10e90d2b66dd5d3442cbfdf50f184156b))
- **update:** MacOS 업데이트는 이 아키텍처만 든 zip을 받는다 ([3e9ce99](https://github.com/teamBuzzle/cozzle/commit/3e9ce994c45bcf7b38c02eba73b46cb896b710a1))
- **agents:** 사이드바 탭 줄에 에이전트 상태·브랜치를 보이고 탭·워크스페이스 닫기 단추를 단다 ([854904e](https://github.com/teamBuzzle/cozzle/commit/854904eb425e4d12f7fe46eafefae1b8fbeac182))
- **scm:** 소스 제어 패널에서 파일별로 올리고 내리고 버리고 변경을 본다 ([5cce6b8](https://github.com/teamBuzzle/cozzle/commit/5cce6b8c42791cc358d05324ddb1644b9e91dcfd))
- **search:** 검색 패널을 입력 즉시 찾기·바꾸기·포함/제외 glob·파일별 묶음 결과로 바꾼다 ([b6fc7be](https://github.com/teamBuzzle/cozzle/commit/b6fc7bee24846782c52332b0c13267dd449a6f12))

### Bug fixes

- **agents:** 세션 정보 파일이 없으면 실행 인자의 세션 번호로 기록을 찾는다 ([743fde8](https://github.com/teamBuzzle/cozzle/commit/743fde86be4742e2c7b56491fe3a660e5eb5f06b))
- **graph:** 로그인한 gh로 작성자 프로필 이미지를 물어 비공개 저장소도 계정 사진을 보인다 ([d1fde60](https://github.com/teamBuzzle/cozzle/commit/d1fde6048e6896f4f921adcd78ead86fb11b77ef))
- 다른 에이전트 세션에서 물려받은 세션 표시 환경 변수를 시작할 때 지운다 ([87a2a81](https://github.com/teamBuzzle/cozzle/commit/87a2a81f9dd203446959ac2377fa1bb3bfbeefac))
- **agents:** 기록이 아직 없는 서브에이전트도 보이고 도는 동안 실행 중으로 둔다 ([ab1e939](https://github.com/teamBuzzle/cozzle/commit/ab1e93977f1599830d06ec82c23d27b6050f98fc))
- **editor:** 보지 않는 터미널이 편집 탭의 입력과 스크롤을 가져가지 않게 한다 ([4d3b27f](https://github.com/teamBuzzle/cozzle/commit/4d3b27f0b1835fcc49a50f2a8eb78ddf5907963c))
- **search:** 바꾸기 임시 파일을 새 파일로만 만들어 링크를 따라 쓰지 않는다 ([fab2ae1](https://github.com/teamBuzzle/cozzle/commit/fab2ae11294f28af63fbdb020ca101b58bce99bb))

### Documentation

- 저장소 CLAUDE.md와 .claude/rules 규칙을 둔다 ([aff35a2](https://github.com/teamBuzzle/cozzle/commit/aff35a22963f570f7d19071443ed08132142b9ea))

## [0.4.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.4.0) - 2026-11-28

### Features

- **usage:** 배터리 안에 비율 숫자를 넣고 남은 양·사용한 양 표시 설정 추가 ([b625304](https://github.com/teamBuzzle/cozzle/commit/b6253043f0a793c881208654d4bcab74c70ae634))
- **files:** 파일 목록 우클릭 메뉴로 파일을 만들고 옮기고 지운다 ([ab2a0e8](https://github.com/teamBuzzle/cozzle/commit/ab2a0e8193b987595d8f9d8cc214fa3d6bc18167))

### Bug fixes

- **terminal:** 프롬프트에서 기다리는 셸을 실행 중으로 보지 않는다 ([1323196](https://github.com/teamBuzzle/cozzle/commit/13231964dbfd5fb478742517d72437540df6b75a))

### Documentation

- **readme:** 앱이 그린 화면 사진을 README에 넣는다 ([f3a3133](https://github.com/teamBuzzle/cozzle/commit/f3a3133c4db493fcf5827b3546e39b02a145c9c7))

## [0.3.2](https://github.com/teamBuzzle/cozzle/releases/tag/v0.3.2) - 2026-11-28

### Bug fixes

- **update:** 업데이트 카드를 오른쪽 아래 상태 줄 위에 띄운다 ([b3a2652](https://github.com/teamBuzzle/cozzle/commit/b3a26523502e44083a0af3209605087c97fb9f57))

## [0.3.1](https://github.com/teamBuzzle/cozzle/releases/tag/v0.3.1) - 2026-11-28

### Bug fixes

- 설치 스크립트 출력을 영어로 바꾸고 폴더 상태를 점 대신 글자로 보인다 ([e628e90](https://github.com/teamBuzzle/cozzle/commit/e628e906f7f9520921ee708a1249c5fda68c3e06))
- **files:** 셸 명령으로 고친 파일도 AI 편집 중 목록에 보인다 ([4f47de1](https://github.com/teamBuzzle/cozzle/commit/4f47de19d80de74af3bf2b556ba2b5ae6c77387b))

## [0.3.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.3.0) - 2026-11-28

### Features

- **terminal:** Ghostty 설정의 글꼴·색·커서를 터미널에 따른다 ([466d85e](https://github.com/teamBuzzle/cozzle/commit/466d85eef705366efb6b2fda7c2e4d9f2e3ab3a5))
- **files:** 파일 패널 아래에 AI가 방금 고친 파일 목록을 보인다 ([dda76c2](https://github.com/teamBuzzle/cozzle/commit/dda76c213306533923f03b1e330c3fde715ad681))
- **agent:** 서브에이전트를 새 탭에서 터미널처럼 실시간으로 보고, tmux 팀원은 그 창에 붙는다 ([7557f0c](https://github.com/teamBuzzle/cozzle/commit/7557f0c74f972a78c5a1b288fbeaa9401623731b))
- **usage:** 상태 줄 한도를 모두 읽고 남은 양을 배터리로 보인다 ([e389c65](https://github.com/teamBuzzle/cozzle/commit/e389c653f28946f329fab72ffea135a9ed035d4a))
- **graph:** +N 이름표 칸에 마우스를 올리면 그 자리에서 모두 펼친다 ([2934c76](https://github.com/teamBuzzle/cozzle/commit/2934c765b63d4b1ef25a93f2121e3acd827955c0))
- **graph:** Git 그래프 툴바와 커밋·이름표 우클릭 메뉴로 git 동작을 한다 ([206d76e](https://github.com/teamBuzzle/cozzle/commit/206d76ebe8637a9f6e7b1d318102c89aac748551))
- **update:** Linux·Windows는 제 운영체제·아키텍처의 릴리스 파일을 받게 연다 ([b804906](https://github.com/teamBuzzle/cozzle/commit/b8049067ece6bd458926d00aad83bb05ce692dc1))
- **install:** 설치 스크립트가 Linux에서 ~/.local/bin과 메뉴 항목에 설치한다 ([65f90fb](https://github.com/teamBuzzle/cozzle/commit/65f90fb24d4d7feaddbfa4b7884b5d3107d50c7d))
- **update:** 업데이트를 뒤에서 받아 두고 다시 켜도 하던 작업을 이어 연다 ([87c8a90](https://github.com/teamBuzzle/cozzle/commit/87c8a90a1b8baa31d225f5afdc7a8e42ed07a120))
- **terminal:** 터미널을 따로 도는 호스트에 띄워 업데이트·충돌 뒤에도 셸과 프로그램이 살아 있게 한다 ([464da81](https://github.com/teamBuzzle/cozzle/commit/464da81c3fdc23a175634a418cc2e63aa2509c96))
- **files:** 파일 목록의 Git 상태를 글자와 도움말로 보인다 ([7d95a59](https://github.com/teamBuzzle/cozzle/commit/7d95a59552a2ce8866027ba647f663c371fdff15))
- **files:** AI 편집 중 묶음 높이를 끌어서 바꾸고 Codex 세션을 탭마다 따라간다 ([e1d59c9](https://github.com/teamBuzzle/cozzle/commit/e1d59c9ab6f6540d3572d669b54f13f46bd83530))

### Bug fixes

- **agent:** 끝난 서브에이전트는 좌측 사이드바 목록에서 뺀다 ([983a749](https://github.com/teamBuzzle/cozzle/commit/983a7493145a00ed76cabd4046c2978f8731abbf))
- **window:** 사이드바 앱 이름을 두 번 눌러도 창을 확대한다 ([4eb2fae](https://github.com/teamBuzzle/cozzle/commit/4eb2faeefb3ffd03fce761a4bfb85f7984df9bfe))
- **terminal:** 이미지·파일이 든 클립보드도 ⌘V로 붙인다 ([36dc6b5](https://github.com/teamBuzzle/cozzle/commit/36dc6b5a138087161891ed7d34e9b2013e0ff17b))
- **update:** 옛 이름 Cozzle.app을 cozzle.app으로 바꿔 설치한다 ([047c645](https://github.com/teamBuzzle/cozzle/commit/047c645075b79097446556bd234ce82e48f9a1f5))
- **graph:** GitHub 저장소 작성자 프로필 이미지를 받고 작성자가 바뀌는 커밋에만 넣는다 ([b097951](https://github.com/teamBuzzle/cozzle/commit/b09795177af8b1ecb0f0894d482f9a30a64a482d))
- **graph:** 올리는 이름을 refs/heads·refs/tags refspec으로 못 박아 '+'·':' 이름을 막는다 ([e15e807](https://github.com/teamBuzzle/cozzle/commit/e15e8073f3af723186b73f3f933b494e0fe521a8))
- **platform:** Linux·Windows 빌드에서 macOS 전용 코드 경고를 없애고 Windows는 콘솔 창 없이 띄운다 ([0903773](https://github.com/teamBuzzle/cozzle/commit/09037731575b1e4377d73a05c79904a1746bb3c8))
- **terminal:** 터미널 호스트에 닿기 전마다 폴더와 건너편 사용자를 확인하고 안전한 자리가 없으면 앱 안에서 돌린다 ([737747e](https://github.com/teamBuzzle/cozzle/commit/737747e6debf579fcd50427b535365a9240394a6))
- **terminal:** 마우스를 쓰는 프로그램에서도 우클릭 메뉴를 연다 ([7bf00c6](https://github.com/teamBuzzle/cozzle/commit/7bf00c65473f82199e312883b8ca7d5d45e42c3b))
- **terminal:** 트랙패드 스크롤을 글자 칸 높이로 나눠 넘긴다 ([56ca6f8](https://github.com/teamBuzzle/cozzle/commit/56ca6f8835d539dfd86b9e609c2f78594a185f07))

### Refactoring

- 화면·번들·릴리스의 제품 이름을 소문자 cozzle로 쓴다 ([47a8135](https://github.com/teamBuzzle/cozzle/commit/47a813537feb386897d677ecf0cf309d26d989b4))
- Ghostty 설정 문구·주석의 제품 이름도 소문자 cozzle로 쓴다 ([a9efa10](https://github.com/teamBuzzle/cozzle/commit/a9efa106660b800b55df0565459b5e1b9d31006c))

### Documentation

- **wiki:** 터미널 문서에 Ghostty 설정 따르기를 적는다 ([0443b0b](https://github.com/teamBuzzle/cozzle/commit/0443b0b5ad33564c7b9318d2e40a740ef3f72879))
- README·위키·기여 문서의 제품 이름을 소문자 cozzle로 쓴다 ([82f6255](https://github.com/teamBuzzle/cozzle/commit/82f62555ee7b5866d686528ee79e8b534c2e8ee8))
- **wiki:** 상태 줄 배터리와 모든 한도 표시를 AI 에이전트 문서에 적는다 ([f251886](https://github.com/teamBuzzle/cozzle/commit/f25188665f1dbf2ab0a0fcb4654a21a5a485a92c))
- README와 위키에 Linux·Windows 설치 방법을 적는다 ([8dba58e](https://github.com/teamBuzzle/cozzle/commit/8dba58e6f34a8464d121fa226b533d0ee47a56ad))
- **wiki:** 업데이트 뒤 이어 열기와 다시 켜도 살아 있는 터미널을 적는다 ([2aac354](https://github.com/teamBuzzle/cozzle/commit/2aac354a7e3bb46bd7b75469fcb73a71d558eae0))
- **wiki:** 터미널 우클릭 메뉴·스크롤과 파일 목록 상태 글자를 적는다 ([f2002b6](https://github.com/teamBuzzle/cozzle/commit/f2002b691ab3aeeabd8abba6a4fe2ab64c71f623))

## [0.2.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.2.0) - 2026-11-28

### Features

- **i18n:** 화면 언어 설정과 번역 모듈을 더한다 ([fc57405](https://github.com/teamBuzzle/cozzle/commit/fc574051891adc1a3dcad34b3b6f2aea939925c9))
- **macos:** 권한 사용 목적 문구를 8개 언어로 둔다 ([8c36701](https://github.com/teamBuzzle/cozzle/commit/8c367010e25e2eec8be6b4471f031b35e3d4d5db))
- **i18n:** 일본어·중국어(간체)·스페인어·포르투갈어(브라질)·독일어·프랑스어 화면 글을 더한다 ([c84e1d9](https://github.com/teamBuzzle/cozzle/commit/c84e1d97b215ea05200740eb907cc057b03ace5d))

### Bug fixes

- **i18n:** 동의 창·로그인 정보 안내에서 줄였던 보안 사실을 되살린다 ([04b4825](https://github.com/teamBuzzle/cozzle/commit/04b482565471e54d13e4f26260ca8076b822e696))
- **cli:** Cozzle --help·guide는 Cozzle 밖에서도 안내를 보인다 ([4c36e35](https://github.com/teamBuzzle/cozzle/commit/4c36e35f01037ebbe0646541fe271d1594367e44))
- **terminal:** 터미널에서도 ⌥+숫자로 워크스페이스를 고른다 ([33b638b](https://github.com/teamBuzzle/cozzle/commit/33b638bc8ba2ce558dd76093a9c5a5f9da440345))

### Refactoring

- **i18n:** 앱 본체 화면 글을 번역 키로 옮기고 설명 문구를 줄인다 ([f302a1b](https://github.com/teamBuzzle/cozzle/commit/f302a1bb876e13315fe859342c785fd952036aba))
- **i18n:** 메뉴 막대·단축키·권한·업데이트 글을 번역 키로 옮긴다 ([35b6bae](https://github.com/teamBuzzle/cozzle/commit/35b6baed4b862f10cfe462f16373130ca74d2bf9))
- **i18n:** 브라우저·웹 대화상자·로그인 정보·확장 글을 번역 키로 옮긴다 ([ec4357c](https://github.com/teamBuzzle/cozzle/commit/ec4357c48c78455f947e4592ccbd368b9abd9eb5))
- **i18n:** Git 그래프·편집기·에이전트·터미널 글을 번역 키로 옮긴다 ([b8ff46b](https://github.com/teamBuzzle/cozzle/commit/b8ff46b92dbb16fa3f15d0cbd138776b6df6cf52))
- **i18n:** 로그인 정보 사용 확인 창 글을 번역 키로 옮기고 남은 키를 정리한다 ([df5116b](https://github.com/teamBuzzle/cozzle/commit/df5116bb273baa7553428a03dd3cd9dc9869f934))

### Documentation

- **skill:** 에이전트 주입 프롬프트 작성법을 프로젝트 스킬로 둔다 ([6fa1f9e](https://github.com/teamBuzzle/cozzle/commit/6fa1f9e0ae3eacca038a744195908ca4fd1eee4f))
- **wiki:** 화면 언어 설정을 설정 문서에 적는다 ([c69181a](https://github.com/teamBuzzle/cozzle/commit/c69181ae0087de33c2323913f258cd4eb7315db6))
- **agent:** 에이전트 안내를 영어로 다시 쓰고 XML 구획으로 나눈다 ([838fcc6](https://github.com/teamBuzzle/cozzle/commit/838fcc60ee4f43047cb110197d2c2eb11ff7de5f))
- **readme:** 8개 언어 README에 설치 스크립트 절을 더한다 ([6ed5eb2](https://github.com/teamBuzzle/cozzle/commit/6ed5eb25a7afa8b906c23ea3568ae5cf6ad82802))

## [0.1.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.1.0) - 2026-11-28

### Features

- 워크스페이스·탭·우측 패널·하단 상태 줄 앱 뼈대 추가 ([99123e3](https://github.com/teamBuzzle/cozzle/commit/99123e36c079061ace201a313cb4c015396ac47d))
- **terminal:** 탭에 libghostty-vt 터미널 연결 ([b121127](https://github.com/teamBuzzle/cozzle/commit/b1211278806c2e9dcfa8201b676e053c06a5ea6e))
- **status:** 하단 상태 줄에 Claude·Codex 모델과 사용량 표시 ([c4fda64](https://github.com/teamBuzzle/cozzle/commit/c4fda64b4c3e47c70823393f4e1ca267235f5f59))
- **graph:** Git 그래프 탭에 커밋 줄기와 브랜치 이름표 표시 ([3a68c30](https://github.com/teamBuzzle/cozzle/commit/3a68c305114366264c10b20b868a8c7874fe8d3c))
- **inspector:** 검색 패널과 소스 제어 커밋·올리기 버튼 추가 ([53d39e9](https://github.com/teamBuzzle/cozzle/commit/53d39e9ac533cf3d8e6329c99b87d63704e64e5d))
- 브라우저 탭과 알림·설정 패널 추가, 새 탭 종류 정리 ([2e5b094](https://github.com/teamBuzzle/cozzle/commit/2e5b0947f9ef10ff80afe874d302a1172d29cac5))
- **shortcuts:** 탭·패널·브라우저 단축키 추가 ([e35a078](https://github.com/teamBuzzle/cozzle/commit/e35a07824a0ae389bc7606f97bd8bf4d3b930a41))
- 화면별 우클릭 메뉴, 탭 끌어 옮기기, 탭 이름 바꾸기 ([282a5aa](https://github.com/teamBuzzle/cozzle/commit/282a5aaf1092e0deb1ec17fb40ce1cca82446c93))
- 모든 버튼 단축키·명령 팔레트·⌘ 누름 키 표시, 브라우저 화면 크기와 포커스 ([373a687](https://github.com/teamBuzzle/cozzle/commit/373a6879d6cec69b6c961ba53b21cdcb7182729c))
- **cli:** 에이전트용 Cozzle CLI와 Claude Code·Codex 자동 안내 ([7cc8902](https://github.com/teamBuzzle/cozzle/commit/7cc890247c3a89f33f39752e1ba3f034e8e13d32))
- 세션 복원, 페이지 위 그리기 도구, 설정 토글 ([151ae07](https://github.com/teamBuzzle/cozzle/commit/151ae0741deefbfe8850403109410022bba54e08))
- Cozzle 앱 아이콘 적용 ([5790aa7](https://github.com/teamBuzzle/cozzle/commit/5790aa7dc0e38dbba968c4360aebd5160843322f))
- **editor:** 파일 목록에서 여는 편집 탭, 파일 아이콘, 숨김 파일 흐리게 ([7f586b0](https://github.com/teamBuzzle/cozzle/commit/7f586b024bd7daccf7f9547fef789f84c984c5f5))
- 탭 아이콘을 브라우저 파비콘과 터미널 앞 프로그램으로 바꾼다 ([134f6e6](https://github.com/teamBuzzle/cozzle/commit/134f6e6a89f62f48ddf6ee4c1789e733de9ced17))
- **graph:** Git 그래프 탭을 보기 좋게 다듬고 커밋 상세·체크아웃·검색 추가 ([59ea537](https://github.com/teamBuzzle/cozzle/commit/59ea5371b0d9665f8b21602462e863035b3c2ae6))
- **files,notify:** 파일 목록에 Git 무시·상태 색을 칠하고 알림을 운영체제 알림으로도 띄운다 ([c1cb0b7](https://github.com/teamBuzzle/cozzle/commit/c1cb0b7dc5d8daa7044a5e1e1578d7628e43c298))
- 탭 나눠 보기와 에이전트 탭 재사용 ([6761118](https://github.com/teamBuzzle/cozzle/commit/6761118922709b6964522b254fd4a89e94ed4197))
- **inspector:** 우측 패널 구역 탭을 아이콘과 툴팁으로 바꾼다 ([2c38821](https://github.com/teamBuzzle/cozzle/commit/2c38821d3b7947163c3c4283e0bf3edd976837db))
- **layout:** 좌우 사이드바 넓이를 끌어 바꾸고 접기 상태를 세션에 저장 ([7d481ec](https://github.com/teamBuzzle/cozzle/commit/7d481ecc1146d1bddc68145496c5c062ff957f47))
- **browser:** 확장 프로그램과 사용자 스크립트 설치 ([b54b496](https://github.com/teamBuzzle/cozzle/commit/b54b496329c7da9670b1f172966f32dc17a37313))
- **settings:** 터미널 설정을 글꼴·모양·동작·셸 묶음으로 넓힌다 ([82c5d5d](https://github.com/teamBuzzle/cozzle/commit/82c5d5df65ca66b4949e1cfa49c5a4120e02c3ff))
- **sidebar:** 탭 아래에 서브에이전트 목록과 진행 보기 탭을 둔다 ([0d52438](https://github.com/teamBuzzle/cozzle/commit/0d52438ceaf3d792665ed9f4fff69a56cfe9db5a))
- **agent:** 우측 세션 탭을 에이전트 탭으로 바꾸고 Claude Code·Codex 구성 목록 추가 ([3fb72bb](https://github.com/teamBuzzle/cozzle/commit/3fb72bbecd5cd4cc1d7c589f63ba725c5ca439ae))
- **menubar:** MacOS 메뉴 막대를 Cozzle 메뉴로 채운다 ([24b8406](https://github.com/teamBuzzle/cozzle/commit/24b84060e4d51aaecd291764f204a9f5fb1ed900))
- **browser:** 로그인 유지, 주소 칸 포커스, 대화상자 막기, 브라우저 설정 ([c1c076b](https://github.com/teamBuzzle/cozzle/commit/c1c076b6003df121e0cd2195c36456d46651830e))
- **terminal:** 터미널 안에서 ⌘F로 스크롤백까지 찾는다 ([bf14bc9](https://github.com/teamBuzzle/cozzle/commit/bf14bc92a5c515475ba3d5b1becc83da13b62746))
- **ui:** 메뉴·패널·사이드바에 짧고 은은한 움직임을 넣는다 ([6925ef5](https://github.com/teamBuzzle/cozzle/commit/6925ef5ca4e525fbf0328d7fdd577fd04eccac23))
- **notify:** 운영체제 알림을 늘 띄우고 설정에 알림 테스트 버튼을 둔다 ([5307b45](https://github.com/teamBuzzle/cozzle/commit/5307b45c56a48ee9a25155de4d96fd64cf331832))
- **settings:** 설정을 사용자와 워크스페이스(.cozzle/settings.json)로 나눠 저장한다 ([5be35a7](https://github.com/teamBuzzle/cozzle/commit/5be35a7b47c6bd6df51b5a6060d9da8eef977df3))
- **tabs:** 탭 끌기에 비켜 주기 애니메이션을 넣고 끌어 놓아 나눠 본다 ([15c8892](https://github.com/teamBuzzle/cozzle/commit/15c8892a14ee87d47baed17d879a98bc071c8389))
- **split:** 나눠 보면 칸마다 탭 줄을 두고 끌어서 나누고 옮긴다 ([a9ae1e2](https://github.com/teamBuzzle/cozzle/commit/a9ae1e2ee86f7a005ef78935572baa5076638706))
- **permissions:** MacOS 권한 문구·요청·상태 화면을 정리하고 서명이 있으면 공증까지 한다 ([756bd1a](https://github.com/teamBuzzle/cozzle/commit/756bd1a86057566eba968ca7adb6f93c90e54502))
- **editor:** 파일 편집 탭을 코드 편집기답게 고친다 ([51f8f81](https://github.com/teamBuzzle/cozzle/commit/51f8f81334c9efa42cf0a41232968c50bf74e2f7))
- **editor:** 마크다운 문서 보기와 미리보기 탭 ([e7da331](https://github.com/teamBuzzle/cozzle/commit/e7da331716756e9f62671a55a731d263286222db))
- **editor:** 고친 파일을 닫을 때 저장할지 묻는다 ([7c8c78b](https://github.com/teamBuzzle/cozzle/commit/7c8c78bd709f99d46ca0d5ee6c5800980a3441e1))
- **editor:** 디스크에서 바뀐 파일을 다시 읽는다 ([7c8891a](https://github.com/teamBuzzle/cozzle/commit/7c8891a6425a85f4e81c91560e18edc302f2d944))
- **git:** 저장소가 아닌 폴더에서 하위 저장소를 찾아 그래프·소스 제어를 저장소별로 다룬다 ([b52cf9f](https://github.com/teamBuzzle/cozzle/commit/b52cf9f16899526cc518b2dc61c6a4767a4a27e3))
- **permissions:** 첫 실행 권한 안내를 강조색 카드와 주 버튼으로 눈에 띄게 한다 ([4cd5487](https://github.com/teamBuzzle/cozzle/commit/4cd54875666c85dbc571b7792af898ae5d071d80))
- **agents:** Claude Code·Codex 최신 변경에 맞춰 연결을 바로잡는다 ([fccd47c](https://github.com/teamBuzzle/cozzle/commit/fccd47c50d63945fba217995569a20ced9031a65))
- **editor:** 언어 서버로 함수·메서드·변수·키워드를 자동완성한다 ([dab657d](https://github.com/teamBuzzle/cozzle/commit/dab657d125a22a40045bfbc16ae58637359bb377))
- **terminal:** 터미널 웹 주소를 누르면 열 곳을 고르는 메뉴를 띄운다 ([5d5fd50](https://github.com/teamBuzzle/cozzle/commit/5d5fd5071011a7df19b5dfc487c7bad06d762936))
- **settings:** 워크스페이스가 열려 있으면 설정을 기본으로 .cozzle/settings.json에 저장한다 ([a29504d](https://github.com/teamBuzzle/cozzle/commit/a29504dac22dc1507794bbb044ceda70452cc2f0))
- **update:** 새 버전이 나오면 업데이트 카드를 띄우고 설치 방식대로 자동 업데이트한다 ([e0e1a0f](https://github.com/teamBuzzle/cozzle/commit/e0e1a0f0ca8e5e4bb27d7001a19c2bad18f1bb34))
- **usage:** Claude 한도·컨텍스트를 키체인 대신 상태 줄 명령으로 받는다 ([85bb7c8](https://github.com/teamBuzzle/cozzle/commit/85bb7c8b46141df0b5e346f9be4e62cc0f8f1bb4))
- **browser:** 사이트별 로그인 정보를 키체인에 두고 에이전트 브라우저 조작을 넓힌다 ([fc4a7e1](https://github.com/teamBuzzle/cozzle/commit/fc4a7e1b903fa19d5e7b8ee93e0893b0ab987c3e))
- **settings:** 설정 범위를 '이 프로젝트 | 모든 프로젝트'로 바꾸고 뜻과 파일을 두 줄로 보인다 ([ec3d13e](https://github.com/teamBuzzle/cozzle/commit/ec3d13eb3265a1e0d41b8efd24219bb2f7bfb530))
- **motion:** 켜기·끄기 스위치의 손잡이가 미끄러지고 바탕색이 차오르게 한다 ([f5ef7ae](https://github.com/teamBuzzle/cozzle/commit/f5ef7ae89aea91d4494c28742b730fd806706377))
- **browser:** Gate passkey requests and explain unsigned builds ([a908348](https://github.com/teamBuzzle/cozzle/commit/a908348838def203c67eaafef698bac83527968b))
- **editor:** 마크다운 보기에서 YAML 머리말을 이름·값 표로 보인다 ([18901d4](https://github.com/teamBuzzle/cozzle/commit/18901d4b3162f179efcdc34b4a534afc3c52146a))
- **lsp:** 언어 서버 설정 탭에 설치 단추를 둔다 ([3248bdd](https://github.com/teamBuzzle/cozzle/commit/3248bdd452c45be41107fdf446ac50f7cb878d0c))
- **settings:** 저장할 곳을 고르기 단추로 바꾸고 줄마다 실제 값과 출처를 보인다 ([e4d4051](https://github.com/teamBuzzle/cozzle/commit/e4d40514befa6b7cb80815db51d37dce9df0bf0b))
- **agent:** 구성 탭을 도구 전환과 접힌 묶음으로 단순하게 바꾼다 ([db06551](https://github.com/teamBuzzle/cozzle/commit/db06551e1a2d8eed75f304de30389662554bea33))
- **terminal:** 탭 이름이 터미널에서 도는 프로그램을 따른다 ([78235a4](https://github.com/teamBuzzle/cozzle/commit/78235a4cdf5d014a263bb88f672c1b837803cdb3))

### Bug fixes

- 웹뷰가 키보드를 쥐어도 단축키가 먹게 하고 이름표를 정리 ([9c80b26](https://github.com/teamBuzzle/cozzle/commit/9c80b268388b2d27d6432c70d92795c8a72a8220))
- 그림이 스크롤을 따라가게 하고 설정을 탭으로 나눈다 ([60d858a](https://github.com/teamBuzzle/cozzle/commit/60d858a4ee2780bb4f0b8cca26c31e8d026bbf4d))
- 탭을 끌 때 창이 딸려오지 않게, 터미널 줄 편집 키, 빈 브라우저 배경 ([a2d9aa8](https://github.com/teamBuzzle/cozzle/commit/a2d9aa8b5293cba89528d1f76816d1c1b49dd3fb))
- **cli:** CLI 링크 폴더를 사용자 전용 폴더로 옮긴다 ([1344230](https://github.com/teamBuzzle/cozzle/commit/1344230fc1dd7575a8502f81943b00ccbc70ecc1))
- **status:** 상태 줄에 에이전트의 남은 컨텍스트와 한도를 보인다 ([4a41229](https://github.com/teamBuzzle/cozzle/commit/4a41229188d16863806ff58066c4d67d90f7493b))
- **graph:** '-'로 시작하는 이름을 git 옵션으로 넘기지 않는다 ([a902b74](https://github.com/teamBuzzle/cozzle/commit/a902b74fc480918d7d5fba2e3796b4c058ca676f))
- **browser:** 페이지 소식의 비밀값을 JSON.stringify 밖에서 붙인다 ([75e712b](https://github.com/teamBuzzle/cozzle/commit/75e712b3055d56304509259773665beede8aad70))
- **shortcuts:** MacOS 밖에서 ⇧⌘와 ⌥⌘ 단축키가 겹치지 않게 한다 ([0be19b6](https://github.com/teamBuzzle/cozzle/commit/0be19b63e5befbfa4f66617163fd6c37ba62580e))
- **browser:** 주소가 아직 없는 웹뷰의 주소를 읽어도 앱이 죽지 않게 한다 ([6caf1f6](https://github.com/teamBuzzle/cozzle/commit/6caf1f606a549ae2f5eea17d5d63f0cd566b35cd))
- **browser:** 사용자 스크립트를 요청한 주소의 문서에만 넣는다 ([5c752b5](https://github.com/teamBuzzle/cozzle/commit/5c752b50a75aa7ddd1d3a8f19f98a5bcdebe7633))
- **notify:** 알림 센터가 거절하면 다른 방법으로 띄우고 권한은 앱을 켤 때 묻는다 ([5fa08f3](https://github.com/teamBuzzle/cozzle/commit/5fa08f31787907b4fa6efe64fcbd6c9be6fb4509))
- **test:** 입력 주입 훅을 릴리스 빌드에서 켜지 않는다 ([372f225](https://github.com/teamBuzzle/cozzle/commit/372f2258aa683ec19953db5039b7ad1abbe234a9))
- **editor:** 원격 이미지 허용을 문서 경로에 묶는다 ([3457b9b](https://github.com/teamBuzzle/cozzle/commit/3457b9b8448824f94957b627b2fd95dceeb959c3))
- **editor:** 스니펫 펼치기·자리 옮기기를 바로잡는다 ([c5471d2](https://github.com/teamBuzzle/cozzle/commit/c5471d2c936f77dccc6bf17542d1b474552fd75e))
- **git:** 뒤에서 도는 읽기 git이 저장소 설정의 명령을 실행하지 않게 한다 ([edcbf03](https://github.com/teamBuzzle/cozzle/commit/edcbf031e8368648a379a132b69180b0c996ac0a))
- **git:** 뒤에서 도는 git이 저장소 .gitattributes의 filter 명령도 돌리지 않게 한다 ([577b10f](https://github.com/teamBuzzle/cozzle/commit/577b10f4e642c80e5c7193c7536c72737d854019))
- **git:** 설정에 정의된 filter 드라이버를 이름마다 비우고 프록시·원격 프로토콜도 막는다 ([6d2a242](https://github.com/teamBuzzle/cozzle/commit/6d2a2429549c0e8ff9fb63185547c86ec015b2a1))
- **editor:** 언어 서버 실행 범위를 워크스페이스 경계 안으로 좁힌다 ([130d87b](https://github.com/teamBuzzle/cozzle/commit/130d87b7f19323b8aa6b094991051aba09728af6))
- **usage:** 키체인이 토큰 읽기를 거절하면 이번 실행 동안 다시 묻지 않는다 ([f7c6504](https://github.com/teamBuzzle/cozzle/commit/f7c6504726511e5c02bb3ff24c37c3da143f1f37))
- **browser:** 로그인 정보 채우기를 페이지와 떨어진 스크립트 세계에서 하고 엿보기를 막는다 ([695b874](https://github.com/teamBuzzle/cozzle/commit/695b874c11608e01865f84f44dfc4f89b29e24f1))
- **usage:** 상태 줄 대신 돌리는 원래 명령은 정책·사용자 설정에서만 찾는다 ([f10f8d2](https://github.com/teamBuzzle/cozzle/commit/f10f8d2898e8ee5512a869580bbde359f3eacd1d))
- **ui:** 새 탭 메뉴를 탭 줄 아래에 띄우고 메뉴가 열리면 브라우저 웹뷰를 잠깐 숨긴다 ([e7469d6](https://github.com/teamBuzzle/cozzle/commit/e7469d6c5f9f6af6aba70eaaa973b13791dd79eb))
- **ui:** 업데이트 카드가 떠 있어도 브라우저 페이지를 숨기지 않는다 ([81ccdcc](https://github.com/teamBuzzle/cozzle/commit/81ccdcc4008182049fdd1a5e74d13d1f8d4f2f81))
- **browser:** 로그인 정보 잠금을 문서에 묶고 주입 스크립트·인증 코드 값을 막는다 ([d3f622c](https://github.com/teamBuzzle/cozzle/commit/d3f622cb8239c97407d1a34b720e9f62425279d2))
- **browser:** Mark eval and check fill in one isolated script ([c4987ad](https://github.com/teamBuzzle/cozzle/commit/c4987ad301d8826d4dfc1a3bf4ffca771407f639))
- **permissions:** 권한 목록에서 키체인 줄을 뺀다 ([8dc7dfa](https://github.com/teamBuzzle/cozzle/commit/8dc7dfaa57a56a6f5f282b5acafaa7e036556f80))
- **window:** 빈 제목 줄을 두 번 누르면 시스템 설정대로 창을 확대한다 ([86cafff](https://github.com/teamBuzzle/cozzle/commit/86cafff83ef96c4f96d83234dfed30d650b0092c))
- **terminal:** 탭을 바꿀 때 터미널이 깜빡이지 않게 한다 ([35067ec](https://github.com/teamBuzzle/cozzle/commit/35067ec37eb3848a505af311bc05c565fc867dad))
- **notify:** 알림을 스크립트 편집기가 아닌 Cozzle 이름으로 띄운다 ([c2410de](https://github.com/teamBuzzle/cozzle/commit/c2410de1de30f617899fe897e1f589629a5eb477))
- **terminal:** 빈 인자와 겹겹이 쌓인 실행기 인자에도 탭 이름 계산이 멈추지 않게 한다 ([5bcdcdb](https://github.com/teamBuzzle/cozzle/commit/5bcdcdbc76110423207e3e3fe1f75cc69901c823))

### Refactoring

- 쓰이지 않던 창 끌기 코드를 지운다 ([f58ab94](https://github.com/teamBuzzle/cozzle/commit/f58ab94d0cd5f3c59e910b9f0b214499c81caf1b))
- **usage:** 키체인으로 요금제 한도를 읽는 실험 기능을 지운다 ([d8bcef0](https://github.com/teamBuzzle/cozzle/commit/d8bcef0c7ca277bc28b6cabe32683191a4faa71c))

### Documentation

- README를 영어 기본으로 다시 쓰고 7개 언어 번역 추가 ([e71e4be](https://github.com/teamBuzzle/cozzle/commit/e71e4bee05752a07ac628ff4f8830545aed527a6))
- README 우측 패널 설명을 에이전트 탭으로 맞춘다 ([33625da](https://github.com/teamBuzzle/cozzle/commit/33625da780f368da27a804196ae8beb2f25d8649))
- README의 디스크 저장 항목을 브라우저 로그인 유지에 맞게 고친다 ([508c3b4](https://github.com/teamBuzzle/cozzle/commit/508c3b46b64c662c330eb1b3c13eb00f5a1ec188))
- README.ko 버튼 이름을 화면과 맞춘다 ([ab94f80](https://github.com/teamBuzzle/cozzle/commit/ab94f801acca7043fa51205786e5b0afeae6ee1d))
- 기업이 믿고 쓸 수 있는 이유에 MIT 라이선스와 의존성 라이선스 설명을 더한다 ([be366e4](https://github.com/teamBuzzle/cozzle/commit/be366e4db5788677b2cf0533dcfb718d8d1378ac))
- 확인되지 않은 이름 유래 문장을 README에서 빼고 위키 검증 경고 기준을 적는다 ([076d999](https://github.com/teamBuzzle/cozzle/commit/076d9997684f12f8ad3865e296af204bba4d5959))
- **wiki:** 위키 원본을 docs/wiki OKF 번들로 옮기고 게시 스크립트를 둔다 ([8809e48](https://github.com/teamBuzzle/cozzle/commit/8809e4869350d473062ee688e607a49e3a0939b5))
- **wiki:** 위키 게시본에서 레포 파일 링크를 GitHub 주소로 바꾼다 ([b21aaf8](https://github.com/teamBuzzle/cozzle/commit/b21aaf83d806214ae688e82d2e35d9c98541c5f7))
- **agent:** 백그라운드 프로그램은 Cozzle 터미널 탭에서 실행하라는 지침을 넣는다 ([c73fa75](https://github.com/teamBuzzle/cozzle/commit/c73fa758c67d6d31ae5e32fb6c64ac1d0bc098d8))
- **browser:** Document passkeys and leave them to the user ([5157c24](https://github.com/teamBuzzle/cozzle/commit/5157c2481ad858367d31732c3e8e0994f14cc619))
- **wiki:** 상태 줄로 받는 Claude 사용량과 업데이트 확인을 문서에 반영한다 ([dcf03fc](https://github.com/teamBuzzle/cozzle/commit/dcf03fce260ee240535c397b1ea6f749f952c758))
- **usage:** 지운 사용량 API 경로 설명을 모듈 주석에서 뺀다 ([6f9f5d8](https://github.com/teamBuzzle/cozzle/commit/6f9f5d80a65452ef307d277254b9393a4e622373))
- **wiki:** 설정 범위 화면 설명을 새 저장 위치 단추에 맞춘다 ([f9588ff](https://github.com/teamBuzzle/cozzle/commit/f9588ff4a675870b90f9e1717e95f5a254d3f5fb))
- **wiki:** 단순해진 에이전트 구성 탭을 문서에 반영한다 ([cf07c92](https://github.com/teamBuzzle/cozzle/commit/cf07c928241568e589e6d4414a3f6cd940bb5e67))
- **wiki:** 프로그램을 따르는 터미널 탭 이름을 터미널 문서에 적는다 ([936ceea](https://github.com/teamBuzzle/cozzle/commit/936ceeafc023345004ac7519f63d73b7f1c70e09))

