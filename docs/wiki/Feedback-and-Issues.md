---
type: Policy
title: "Feedback and issues"
description: "How to report bugs, request features, ask questions and report security problems, and what the issue labels mean."
tags: [issues, contributing]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: close-prs
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/close-external-prs.yml
    title: ".github/workflows/close-external-prs.yml"
  - id: templates
    resource: https://github.com/teamBuzzle/cozzle/tree/main/.github/ISSUE_TEMPLATE
    title: ".github/ISSUE_TEMPLATE/"
  - id: menubar
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/menubar.rs
    title: "src/menubar.rs"
  - id: security
    resource: https://github.com/teamBuzzle/cozzle/blob/main/SECURITY.md
    title: "SECURITY.md"
---

English | [한국어](Feedback-and-Issues-ko.md)

# Feedback and issues

This page explains how to send bugs, feature requests and questions to the team. Cozzle is built by the Buzzle team. **Pull requests from outside the team are not accepted and are closed automatically.**[^close-prs] Open an issue instead, and the team will look at it.

**Open an issue: https://github.com/teamBuzzle/cozzle/issues/new/choose**

The macOS menu bar Help → **Report an issue…** (문제 제보…) opens the same page.[^menubar]

Before you post, search the [existing issues](https://github.com/teamBuzzle/cozzle/issues) and the [FAQ](FAQ.md) for the same problem.

## Three forms

### Bug report

Use it when something does not work as expected. It gets the `bug` and `needs-triage` labels automatically.[^templates]

| Field | What to write | Required |
|---|---|---|
| What happened | What you saw. Copy any error message as is | Yes |
| Steps to reproduce | Numbered steps that make it happen again | Yes |
| What you expected | What should have happened | Yes |
| Area | Terminal, Browser, Git graph, File editor, Claude Code / Codex integration, Cozzle CLI, Shortcuts, Settings, Session restore, Other | Yes |
| Operating system | macOS, Linux, Windows | Yes |
| Versions | Your OS version and the Cozzle version or commit. Example: `macOS 26.1, main@7d3c633` | |
| Screenshots or logs | Screens or logs. **Do not paste secrets such as tokens or passwords** | |

To see the commit you are running, run this in the repository folder:

```sh
git rev-parse --short HEAD
```

### Feature request

Use it for a new feature or a change you want. It gets the `enhancement` and `needs-triage` labels automatically.

| Field | What to write | Required |
|---|---|---|
| Problem | What you are trying to do and what stops you now | Yes |
| Proposal | How you want it to work | Yes |
| Alternatives or workarounds | What you use instead today | |
| Area | The related area | |

### Question

Use it when you want to know how to do something. **You can write in any language.** It gets the `question` label automatically.

| Field | What to write | Required |
|---|---|---|
| Question | What you want to ask | Yes |
| Context | What you are trying to do, your OS, what you already tried | |

Blank issues are turned off. Choose one of the three forms.

## Security problems

**Do not report a vulnerability in a public issue.**[^security] Report it through a [private security advisory](https://github.com/teamBuzzle/cozzle/security/advisories/new).

- Describe what you found, how to reproduce it, and the version or commit you tested.
- You can write in any language.
- Only the latest `main` is supported.

## Labels

| Label | Meaning |
|---|---|
| `bug` | Bug report |
| `enhancement` | Feature request |
| `question` | Question |
| `needs-triage` | The team has not looked at it yet |
| `needs-info` | More information is needed. Please answer the questions |
| `confirmed` | The team reproduced it or decided to do it |
| `in-progress` | Being worked on |
| `duplicate` | Same as an existing issue. The discussion continues there |
| `wontfix` | Not planned this time |
| `platform: macOS` · `platform: Linux` · `platform: Windows` | Happens only on that operating system |

[^close-prs]: [.github/workflows/close-external-prs.yml](../../.github/workflows/close-external-prs.yml)
[^templates]: [.github/ISSUE_TEMPLATE/](../../.github/ISSUE_TEMPLATE/)
[^menubar]: [src/menubar.rs](../../src/menubar.rs)
[^security]: [SECURITY.md](../../SECURITY.md)
