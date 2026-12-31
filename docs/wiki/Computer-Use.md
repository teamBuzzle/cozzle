---
type: Guide
title: "Computer use"
description: "How to let agents look at and use other apps on your computer: turn it on, confirm an app, stop an agent, answer its marks, what stays closed to it, and what differs on Linux and Windows."
tags: [agents, security, macos, linux, windows]
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-27T12:00:00Z" }
sources:
  - id: engine
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/computer/engine.rs
    title: "src/computer/engine.rs"
  - id: rules
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/computer/rules.rs
    title: "src/computer/rules.rs"
  - id: identity
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/computer/mac_identity.rs
    title: "src/computer/mac_identity.rs"
  - id: linux
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/computer/linux_identity.rs
    title: "src/computer/linux_identity.rs"
  - id: windows
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/computer/win_identity.rs
    title: "src/computer/win_identity.rs"
  - id: link
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/computer_link.rs
    title: "src/computer_link.rs"
---

English | [한국어](Computer-Use-ko.md)

# Computer use

This page shows how to let an agent look at and use another app on your Mac, and how to stop it. It's off until you turn it on. On Linux and Windows it's experimental: read [On Linux](#on-linux) or [On Windows](#on-windows) too.

Example: you ask Claude Code to copy a list from a notes app. The agent asks for that app, you press **Allow**, and it reads the list while you keep working.

## Turn it on

1. Open **Settings › Permissions › Computer use**.
2. Choose a value.

| Value | What happens |
|---|---|
| **Off** (default) | Agents can't see or use other apps |
| **On, ask every time** | You confirm each app for each agent |
| **On, without asking** | Agents start with apps from Apple and the App Store at once. Any other app asks the first time. Any other program that runs as you can use apps through cozzle too. cozzle shows a warning first |

3. System Settings opens at **Privacy & Security › Accessibility**. Turn on **cozzle Computer Use**, or **cozzle Computer Use (No Questions)** for the last value.

The value stays after a restart. macOS keeps the permission behind it, so no program can turn it on for you.[^identity]

To lower it, choose another value in cozzle. cozzle ends what runs and has macOS take the old permission away. In rare cases macOS keeps it. Then no agent can use other apps, and cozzle tells you at each start. Turn that entry off yourself in System Settings: cozzle remembers your choice in a file, and a program that runs as you could change that file.

With **On, without asking**, cozzle remembers an app you allowed by its name and the team that signed it, until you quit cozzle, press **Stop** or change the setting. That counts for every agent. An app you allowed only to be looked at asks again before an agent uses it. It writes that nowhere, because any program that runs as you could change such a record.

**Pictures of windows** is optional. Without it agents read text only. It needs macOS 14 and the **Screen Recording** permission.

A cozzle you built yourself has no certificate, so it offers only **On, ask every time**.

## Confirm an app

A cozzle window comes up above your apps. It says which agent wants which app and why.

- **Allow** counts for that agent and that app only.
- It ends after 30 minutes, after 10 minutes without use, when the agent, its tab or the app closes, when the screen locks, or when you press **Stop**.
- **Allow** works once the window has been in plain view for a second. While another window covers it, it doesn't count, and cozzle names the app that covers it. That can be a window you can't see. The same second counts in the settings, for everything but turning computer use off.
- Rest the pointer on **Allow** for a moment before you click. A program can move the pointer, and your click could land there when you meant another place.
- Press with your own mouse, trackpad or keyboard. Clicks that programs make don't count, so a remote control tool or a voice tool can't confirm.
- cozzle asks in every mode of the agent, also when it runs without permission prompts.

Some steps ask again each time: buttons and menu entries that send, publish, buy, delete, share, install, sign out or agree, buttons without a name, other buttons in a dialog, and Enter in a field.[^rules] They also ask with **On, without asking**.

## Stop an agent

While an agent uses an app, a cozzle bar at the top of the screen says so.

- Press **Stop** in the bar, or `⌃⌥Esc` in any app. The agent can't go on, also when cozzle hangs.
- A stopped or declined agent can't ask again until you press **Allow Again** in **Settings › Permissions**. That counts for its tab and the tabs it opened.
- With **On, ask every time** cozzle forgets this when it restarts. Each app needs your confirmation again then anyway.
- With **On, without asking** a stop holds for every agent, also after a restart: cozzle has macOS take the Accessibility permission away. Screen Recording stays, and does nothing alone. After **Allow Again** you turn the switch in System Settings on once more.
- If another program already uses `⌃⌥Esc`, the bar shows only **Stop**.
- Your own hands come first. While you use the app, the agent waits.

## Marks in your apps

Agents can point at things in a confirmed app with boxes, arrows and labels, as they do in the browser. A mark follows its window and disappears behind whatever covers it. It doesn't block clicks.

- Remove one mark with its **×**, or all of them with **Remove Marks** in the bar. The agent hears about it.
- A mark can hold a question with a text field or a few choices. The answer goes to the agent. It's never a permission: agents still ask you in the cozzle window.
- Don't type passwords there. cozzle refuses questions that ask for one, as far as it can tell.

## What stays closed

| Apps | Agents can |
|---|---|
| Password managers, Keychain, System Settings, security windows, cozzle itself | Nothing |
| Terminals, code editors, browsers, script and automation tools, remote desktops, virtual machines | Nothing |
| Any app while a terminal or a shell runs inside it, also one that opens later | Nothing |
| Apps that fill in passwords for the system | Nothing |
| Apps without a signature from an Apple certificate, such as an app you built yourself | Nothing |
| Finder, App Store, Wallet, Activity Monitor | Look only |
| Other apps | Look, and use with your confirmation |

cozzle decides by the app's signature, not its name.[^rules] Password fields are never read, filled or pictured, and no picture is taken while one is in view or when cozzle can't read the whole window.

## How it's protected

- **A helper of its own.** Programs in cozzle's terminals inherit what cozzle may do. That's why a small app inside `cozzle.app` holds the permission. It asks you itself, and it doesn't rely on cozzle for any of the limits on this page.[^identity]
- **No made-up input.** The helper uses the accessibility actions of the confirmed app. It never creates key presses, clicks or pointer moves, so it can't press buttons in other apps or in system windows.
- **Nothing stored.** Pictures are deleted when the confirmation ends. The [audit log](For-Organizations.md#audit-log) notes the app and the kind of step, not texts, names of buttons or answers.
- **Not for agents elsewhere.** Agents in containers, remote workspaces and SSH tabs can't use it.

## Limits

- A button can do more than its name says. cozzle can't tell then, so read what an agent plans to do. It knows the words for sending, buying and deleting in the eight languages of cozzle. In an app in another language it can't tell such a button either.
- cozzle finds a terminal inside an app by the programs that run in it. It can't see one that keeps running apart from its app, an SSH app that needs no program of its own, or a shell under another name.
- Text with a line break can send a message in some chat apps.
- Another program that runs as you can change cozzle itself or pose as it. It then reaches only what the helper allows: the same closed apps, confirmations, bar and **Stop**. With **On, ask every time** it still needs your **Allow**. With **On, without asking** it can use your apps like any agent, so choose that only when you trust everything you run on this Mac.
- When a password is shown in plain text, the field looks like any other field.
- Text on the screen can mislead an agent. **On, without asking** leaves you fewer chances to notice.
- An app that already has the Accessibility permission can control your Mac without cozzle. Check that list now and then.
- Agents can't use apps that offer no accessibility, such as most games and drawing surfaces.
- cozzle takes no picture of a window with parts that another process draws, such as web content. It can't tell there whether a password is in view. Agents still read the text.

## On Linux

Computer use on Linux is experimental. We test it on test machines, but nobody has checked it on a real computer yet. If you try it, [tell us](Feedback-and-Issues.md) what works and what doesn't.

The rest of this page applies here too, except for the points below.

| Desktop | Computer use |
|---|---|
| X11 | Works |
| Wayland with GNOME or KDE | Works |
| Other Wayland desktops | Can't be used. They let any program make up clicks, so a press on **Allow** would prove nothing |

**Linux itself doesn't guard your apps.** Any program that runs as you can use your apps without cozzle. The confirmation, the closed apps and **Stop** count for agents that go through cozzle.

### Turn it on in Linux

Choose the value in **Settings › Permissions › Computer use**. There's no switch in the system settings.

- **On, ask every time** needs nothing else.
- **On, without asking** asks for an administrator's password once. A stop takes that permission away, also for the next start. After **Allow Again** the administrator confirms once more.
- cozzle turns on the accessibility service of your desktop. Restart apps that were open before, or agents may not find them.

### Apps agents can use in Linux

Linux apps have no signature. cozzle goes by the program file instead.[^linux]

| App | Agents can |
|---|---|
| From an installed package (apt, dnf or pacman) | Look, and use with your confirmation. **On, without asking** starts with them at once |
| In a system folder, but from no package, such as a snap | The same, but **On, without asking** asks the first time |
| In your home folder, or anywhere you can change it without an administrator | Nothing |
| Flatpak apps, and apps that run through Python, JavaScript, Java or Wine | Nothing. cozzle can't tell for sure which app it is |
| Password managers, system settings, terminals, code editors, browsers, automation tools, remote desktops | Nothing |
| File managers, software centers, system monitors | Look only |

### What differs in Linux

- The stop key is `Ctrl+Alt+Esc`. It works on X11 only.
- On Wayland the confirmation and the bar are plain windows that another window can cover. A notification with **Stop** stands beside the bar. Closing the bar stops the agent too.
- On Wayland cozzle can't tell whether another window covers the confirmation. Programs can't place windows there either.
- If your remote control tool already may control the desktop on Wayland, it can press **Allow** too.
- There are no marks and no pictures of windows yet.
- On KDE with Wayland, an agent can't use the app you have in front. Click another window first.
- It needs `at-spi2-core`, which most desktops install. **On, without asking** also needs `pkexec`.

## On Windows

Computer use on Windows is experimental. We test it on test machines, but nobody has checked it on a real computer yet. If you try it, [tell us](Feedback-and-Issues.md) what works and what doesn't.

The rest of this page applies here too, except for the points below.

**Windows itself doesn't guard your apps.** Any program that runs as you can use your apps without cozzle. The confirmation, the closed apps and **Stop** count for agents that go through cozzle.

### Turn it on in Windows

Choose the value in **Settings › Permissions › Computer use**. There's no switch in the Windows settings.

- **On, ask every time** needs nothing else.
- **On, without asking** makes Windows ask for an administrator once. The question names Windows Command Processor, which cozzle uses to note your choice. A stop takes that permission away, also for the next start. After **Allow Again** the administrator confirms once more.
- **On, without asking** needs User Account Control. You can't choose it when that is off, when Windows doesn't ask administrators, or while cozzle runs as administrator.

### Apps agents can use in Windows

cozzle goes by who signed the program and by the names its maker gave it.[^windows]

| App | Agents can |
|---|---|
| Programs that are a part of Windows | Look, and use with your confirmation. **On, without asking** starts with them at once |
| Apps from the Microsoft Store, also those that come with Windows such as Notepad, and other apps with a signature that Windows trusts | The same, but **On, without asking** asks the first time |
| Apps without a signature | Nothing |
| Password managers, Windows Settings, terminals, code editors, browsers, automation tools, remote desktops | Nothing |
| File Explorer, Task Manager, Microsoft Store | Look only |
| Apps that run as administrator | Nothing. Windows keeps other programs out of them |

### What differs in Windows

- The stop key is `Ctrl+Alt+Esc`. When another program has it, the button in the bar says only **Stop**.
- You can't move the confirmation. Click **Allow** only after the pointer rested on it for a moment.
- There are no marks and no pictures of windows yet.
- cozzle tells your clicks from made-up ones by what Windows says about them. A program that has more rights than cozzle, such as some screen readers and remote control tools, can press **Allow** too.

## When it doesn't work

| Message | What to do |
|---|---|
| macOS dropped the permission, as after an update | Choose the value again. This can happen when the signature of cozzle changed, for example in a build you made yourself |
| macOS kept a permission above your choice | Turn the **cozzle Computer Use** entries off under **System Settings › Privacy & Security › Accessibility**. Until then no agent can use other apps, not even with your confirmation |
| cozzle itself has the Accessibility permission | Remove **cozzle** and **cozzle-cli** from that list. Otherwise every program in its terminals could use your apps without asking |
| Terminals from before the update are still running | Computer use works. To let cozzle check those terminals too, quit cozzle completely and open it again. That ends what runs in them |
| Managed by your organization | Your organization turned it off with [`computerUse`](For-Organizations.md#keys) |

Commands are in [cozzle CLI](Cozzle-CLI.md#other-apps-on-your-computer).

[^identity]: [src/computer/mac_identity.rs](../../src/computer/mac_identity.rs), [src/computer_link.rs](../../src/computer_link.rs)
[^rules]: [src/computer/rules.rs](../../src/computer/rules.rs)
[^linux]: [src/computer/linux_identity.rs](../../src/computer/linux_identity.rs), [src/computer/linux_rules.rs](../../src/computer/linux_rules.rs), [src/computer/linux_grant.rs](../../src/computer/linux_grant.rs)
[^windows]: [src/computer/win_identity.rs](../../src/computer/win_identity.rs), [src/computer/win_ui.rs](../../src/computer/win_ui.rs), [src/computer/win_grant.rs](../../src/computer/win_grant.rs)
