---
type: Guide
title: "Agents in containers"
description: "How to run Claude Code or Codex in an isolated docker or podman container that sees only the workspace folder, what is isolated, how to log in once, and what does not work there."
tags: [agents, containers, security]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-03T12:00:00Z" }
sources:
  - id: container
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/container.rs
    title: "src/container.rs"
  - id: container-view
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/container_view.rs
    title: "src/container_view.rs"
  - id: ipc
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ipc.rs
    title: "src/ipc.rs"
  - id: policy
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/policy.rs
    title: "src/policy.rs"
---

English | [한국어](Agent-Containers-ko.md)

# Agents in containers

This page is for people who want an agent to work on one project without reading the rest of their computer. An agent in a container sees the workspace folder and nothing else: not your home folder, SSH keys, browser data or other repositories.

Example: right-click a workspace in the sidebar and choose **New Agent in Container: Claude Code**. A new tab opens with a container badge, and Claude Code starts inside the container in `/workspace`.

## What you need

- `docker` or `podman` on your computer (cozzle looks on `PATH` and in `/opt/homebrew/bin` and `/usr/local/bin`). When both exist, cozzle uses `podman`, which runs rootless as your user.
- An image with the agent installed. cozzle uses, in this order:
  1. `image` from the workspace's `.devcontainer/devcontainer.json`, used only after you confirm the exact image reference cozzle shows;
  2. `build.dockerfile` from that file, built only after you confirm the exact `build` command cozzle shows;
  3. **Settings › Agent › Containers › Container image** (`containerImage`, your settings file only; a project file cannot set it).

  cozzle remembers your answer for that workspace and that exact image or command until you quit cozzle. **Use Settings Image** skips the repository's choice and uses option 3.

Without a runtime the menu entries are disabled with **Needs docker or podman**. Without an image cozzle says **Set a container image in Settings**.

## Start and stop

1. Right-click a workspace (or a worktree) in the sidebar.
2. Choose **New Agent in Container: Claude Code** or **New Agent in Container: Codex**.
3. The tab runs the container. When the agent exits, a shell stays open in the container.
4. Closing the tab stops and removes the container. Quitting cozzle does the same. Container tabs are not restored at the next start.

When the organization policy requires containers, **New Worktree: Claude Code** and **New Worktree: Codex** also start the agent in a container.

If the runtime cannot start the container (for example the image does not exist or the runtime is not running), a notification says **Container failed to start** with the exit code; the runtime's own message is in the terminal.

## What is isolated

| | In the container |
|---|---|
| Workspace folder (or the worktree) | Mounted read-write at `/workspace` |
| Git settings that can run programs on your computer | Read-only (see below) |
| Your home folder, SSH keys, SSH agent | Not mounted, not forwarded |
| docker or podman socket | Not mounted |
| User | Your user id and group id, so files you create keep their owner |
| Privileges | All capabilities dropped, `no-new-privileges` |
| Network | On by default (agents need their API). **Container network › Off** turns it off |

cozzle refuses a workspace that is your home folder or contains it.

Allowing only the agent's API hosts is not offered: the runtimes have no built-in host allowlist.

## Logging in once

cozzle never copies your credential files into the container. The first time, log in inside the container as you would on a new computer (Claude Code asks on its first start). The login is kept in a named volume, `cozzle-home-<id>`, mounted as the container's home (`/home/cozzle`). There is one volume per repository; its worktrees share it. Closing the tab keeps the volume.

To remove a login, delete the volume with your runtime, for example `docker volume ls` and `docker volume rm cozzle-home-<id>`.

## devcontainer.json is not trusted

A repository's `.devcontainer/devcontainer.json` is read only for `image`, `build.dockerfile` and `build.context`. cozzle never uses lifecycle commands (`initializeCommand`, `postCreateCommand` and the others), `mounts`, `runArgs`, `privileged`, `capAdd`, `securityOpt`, `features`, `containerEnv` or `build.args`. A Dockerfile or build context outside the repository, also through a link, is ignored.

## Git inside the container

The agent can read the repository's history in the container (`git log`, `git diff`, `git status`), but the `.git` folder is read-only there, so it cannot commit, switch branches or stash. Commit from your computer: in the Changes panel, or by asking an agent outside the container.

Why: your computer's `git` trusts everything in `.git`. A container that could write there could plant a setting, a hook, a `commondir` pointer or submodule metadata that runs a program the next time you use `git` on your computer. In a worktree, the main repository's `.git` folder is also mounted read-only at its own path. cozzle's own background `git` calls never run hooks, fsmonitor or transport helpers.

The working files themselves are repository content the agent can change, the same as an agent on your computer.

## Working, waiting and permission cards

Claude Code in a container reports its state through hooks, as on your computer: the tab shows working, waiting, done and the [background work left after a turn](AI-Agents.md#background-commands-and-monitors), and permission requests appear as cards. cozzle mounts a small forwarder program (`/opt/cozzle/cozzle-hook`, a static Linux program that works in any image) and passes it to Claude Code with `--settings`. Hook settings in the repository are not used for this.

- On Linux, the forwarder talks to cozzle through a socket file mounted only into that container (`/run/cozzle.sock`), so it works with the network off too.
- On macOS, docker and podman run containers in a virtual machine that cannot pass a socket file through, so the forwarder uses cozzle's local port through the runtime's host name. This needs **Container network › On**.
- Either way, the container gets a token that works only for that tab and only for hook events. It cannot control the browser, other tabs, files or settings. The token ends when the tab closes.
- cozzle drops paths (transcript, working folder) from the events, since they name files inside the container.
- Codex in a container shows activity, bells and terminal notifications, like any terminal tab.

## Limits

- macOS and Linux only.
- Container tabs are not restored after quitting.
- The `cozzle` command is not available inside the container.
- On macOS with the network off, the states and cards are not shown.
- Skip permission prompts (**Run without permission prompts**) is not applied inside the container, and every permission request there gets the card.

## Policy

Organizations can turn containers off or require them with the `agentContainers` key. See [For organizations](For-Organizations.md).
