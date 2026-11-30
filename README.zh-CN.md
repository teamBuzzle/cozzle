[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | **简体中文** | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="cozzle 图标"></p>

# cozzle

cozzle 是一个智能体开发环境（ADE，Agentic Development Environment）：在同一个原生窗口里，你和编码智能体（Claude Code、Codex）共享终端、浏览器、Git 历史和文件。由 Buzzle 团队使用 Rust 和 [gpui](https://www.gpui.rs/) 开发。

<p align="center"><img src="assets/screenshots/agent-demo.gif" alt="智能体在页面上标出溢出的按钮，修复后再次确认"></p>

## 亮点

- **智能体使用你正在看的浏览器。** Claude Code 和 Codex 在你眼前的浏览器标签页里打开页面、点击、填写表单、读取控制台和网络，并在页面上绘制方框和标签。
- **每个智能体一个 git worktree。** 在侧边栏里让 Claude Code、Codex 或终端各自在自己的 worktree 中启动，完成后用 **合并并关闭 worktree** 把工作合并回来。智能体用 `cozzle worktree` 做同样的事。
- **为同时运行多个智能体而做。** 把视图拆分成多个窗格。智能体在等你的标签页会出现黄色边框，标签页显示未读数，通知顶部汇总 **待处理** 的请求。
- **不用找终端就能回答权限确认。** Claude Code 的权限请求和问题以卡片显示；点击 **允许**、**拒绝** 或某个选项，或者使用系统通知中的按钮。
- **会话会恢复。** 重新打开 cozzle，工作区、标签页、窗格和浏览器地址都会回来，智能体从中断处继续（`claude --resume`、`codex resume`）。用 **在后台继续** 退出时，终端会继续运行。
- **状态栏显示套餐额度和上下文。** 每个运行中的智能体的 5 小时和每周额度以及剩余上下文，在本地从 Claude Code 的状态栏数据读取。
- **原生、本地优先、MIT。** Rust + gpui、Ghostty 终端引擎和系统 WebView。没有账号、没有 cozzle 服务器、没有遥测。

<table>
  <tr>
    <td><img src="assets/screenshots/main-window.png" alt="终端、文件树和状态栏"></td>
    <td><img src="assets/screenshots/graph-tab.png" alt="Git 图标签页"></td>
  </tr>
</table>

## 安装

macOS(Apple 芯片和 Intel)。在终端中运行(推荐):

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

脚本下载最新版本,用 `SHA256SUMS.txt` 校验后把 `cozzle.app` 放进 `/Applications`(或 `~/Applications`)。有新版本时,cozzle 会显示 **立即更新**(지금 업데이트),并用同样的方式自行更新。

使用 Homebrew：
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

也可以从 [Releases](https://github.com/teamBuzzle/cozzle/releases) 下载 `.dmg`。应用没有 Apple Developer ID 签名,首次启动会被 macOS 阻止,而且从 macOS 15 起右键点按 → 打开 也无法绕过。上面的安装命令会清除下载的隔离属性,因此不需要这一步。使用 `.dmg` 时,先尝试打开一次 cozzle,然后前往 系统设置 → 隐私与安全性 点按 **仍要打开**,或运行 `xattr -dr com.apple.quarantine /Applications/cozzle.app`。

Linux（x86_64 和 aarch64；需要 glibc 2.39 或更高版本，如 Ubuntu 24.04，以及 WebKitGTK 4.1）：同一条命令会把 `cozzle` 和 `cozzle-cli` 放到 `~/.local/bin`，并在 `~/.local/share/applications` 添加菜单项。再次运行即可更新；Linux 上的更新卡片会提供下载新 `.tar.gz` 的 **下载** 按钮。

Windows（x86_64）：从 [Releases](https://github.com/teamBuzzle/cozzle/releases) 下载 `cozzle-<版本>-windows-x86_64.zip`，解压后运行 `cozzle.exe`。程序没有代码签名，首次启动时 SmartScreen 可能会发出警告（更多信息 → 仍要运行）。

## 功能

**并行智能体**（[详情](docs/wiki/Workspaces-and-Tabs.md)）
- 可以把多个项目文件夹作为工作区打开。每个工作区有自己的终端、浏览器、Git 图和文件编辑标签页。
- 每个智能体一个 git worktree：右键点击仓库工作区 → **在新 worktree 中运行 Claude Code**、**在新 worktree 中运行 Codex** 或 **在新 worktree 中打开终端**。worktree 作为工作区显示在仓库下方，并显示分支和未提交的改动数。**合并并关闭 worktree** 把分支合并到仓库的当前分支，删除 worktree，再删除分支；它从不强制执行，遇到冲突会停下并打开 Git 图。智能体使用 `cozzle worktree new|list|merge|remove`。
- 拆分视图：每个工作区的中央区域可以分成多个窗格，每个窗格有自己的标签栏。`⌘D` / `⇧⌘D` 在右侧或下方打开终端，`⌥⌘←` / `⌥⌘→` 在窗格之间切换，`⌘\` 拆分或合并视图，把标签页拖到窗格边缘即可向那一侧拆分。
- 命令面板（`⇧⌘P`）可以按名称搜索并执行任意操作。

**智能体与提醒**（[详情](docs/wiki/AI-Agents.md)）
- 在 cozzle 终端（zsh、bash 或 sh）中运行 `claude` 或 `codex` 时，cozzle 会把 cozzle CLI 指南传给智能体（Claude Code 用简短说明加通过 `--plugin-dir` 提供的 `cozzle` 技能插件，Codex 用简短的 `developer_instructions`，技能可在设置中安装），让智能体知道它可以操作浏览器、终端和编辑器。`claude mcp`、`codex login` 等子命令保持原样。
- 侧边栏中智能体的标签页行显示分支和状态：**工作中**、**等待输入** 或 **已完成**。在等你的标签页在你查看之前一直带黄色边框。
- 通知：Claude Code 完成一轮（附最后一条回复的第一行）、权限请求、终端通知，以及智能体的 `cozzle notify`。你没在看的标签页的通知也会作为系统通知发出。每个标签页显示未读数，顶部的 **待处理** 汇总等待回答的请求。
- 权限卡片：Claude Code 请求权限、提问或请求批准计划时，卡片会显示命令、文件或选项。点击 **允许**、**本次会话允许**、**拒绝** 或某个选项，cozzle 会在那个终端里替你回答。在 macOS 上，通知本身就有 **允许** 和 **拒绝** 按钮。
- 子智能体和智能体团队：子智能体（Claude Code 的 Agent 工具、Codex 的 `spawn_agent`）列在启动它们的标签页下方，点击即可在负责人旁边的窗格中打开实时、只读的日志。智能体团队的队友以终端标签页的形式在负责人旁边打开，而不是 tmux 窗格。
- 状态栏显示正在运行的智能体的模型、剩余上下文和套餐额度（5 小时、每周、按模型的每周额度和额外用量）。
- 智能体面板的“配置”页列出当前工作区的 Claude Code 和 Codex 配置（CLAUDE.md、AGENTS.md、技能、规则、命令、智能体、MCP、插件），“会话”页列出最近的会话并可以恢复。
- 其他终端智能体（Gemini CLI, GitHub Copilot CLI, Qwen Code, Goose, Amp, Cursor CLI, Kiro CLI, Aider, Crush, OpenCode）也有标签页名称、工作中状态、根据其自身通知或响铃显示的等待输入，以及在其文档支持时的会话恢复（[详情](docs/wiki/AI-Agents.md#other-terminal-agents)）。
- 会话恢复：退出后重新打开 cozzle，工作区、标签页、窗格和浏览器地址都会恢复，之前运行中的智能体会话会继续（`claude --resume`、`codex resume`）。
- 防止休眠：智能体工作期间阻止电脑休眠（macOS 用 `caffeinate`，Linux 用 `systemd-inhibit`），可以关闭。
- 跳过权限确认：一个开关，以 `--permission-mode bypassPermissions` 启动 Claude Code，以 `--dangerously-bypass-approvals-and-sandbox` 启动 Codex。**默认关闭**，可以在设置中开启。只对在终端中直接输入的命令生效（见[企业为什么可以放心使用 cozzle](#enterprise)）。

**终端**（[详情](docs/wiki/Terminal.md)）
- 终端标签页基于 Ghostty 终端引擎（通过 `gpui-cn`），可以直接使用你在 Ghostty 中设置的字体和颜色。
- 终端运行在一个小的后台宿主进程中，所以 cozzle 因更新而重启时，shell 和智能体会继续运行。在智能体工作时退出，cozzle 会询问 **全部结束并退出** 还是 **在后台继续**。
- 终端内查找（`⌘F`）、可调整字号，并把 macOS 行编辑快捷键（`⌘←`、`⌘→`、`⌘⌫`、`⌥←`、`⌥→`、`⌥⌫`）转换成 shell 能识别的按键。

**浏览器**（[详情](docs/wiki/Browser.md)）
- 浏览器标签页使用操作系统自带的 WebView（macOS 上为 WKWebView）。登录一次，所有标签页都保持登录。
- 地址栏可以打开网址、本地文件（`/路径`、`~/路径`、`file:///…`），以及用设置中选择的搜索引擎进行搜索。
- 视口预设：自适应、手机 390×844、平板 820×1180、PC 1440×900、电视 1920×1080。
- 网页检查器，以及智能体可以读取的控制台、网络、存储、Cookie 和性能信息。
- 智能体可以在页面上绘制方框、高亮、箭头和标签，直观地指出它在说什么。绘制内容不会挡住点击，并随页面滚动。
- 保存的登录信息的密码只放在 macOS 钥匙串中；智能体只能在完全相同的网站上填写，看不到密码。扩展（macOS 15.4 及以上）和用户脚本只能由你自己安装。

**Git**（[详情](docs/wiki/Git-Graph.md)）
- Git 图标签页：提交泳道、分支和标签列、搜索、提交详情。工具栏提供获取、拉取、推送、分支和贮藏，右键菜单可以检出、创建分支和标签、拣选、还原、合并、变基、压缩、丢弃提交、修改提交信息和比较提交。
- 冲突：横条显示正在进行的操作和冲突文件，可以按文件或按冲突选择 **采用当前**、**采用传入** 或 **两者都采用**。难以撤销的操作（hard reset、强制推送、删除分支或标签）执行前会先确认。
- 源代码管理面板：按仓库显示改动，暂存、取消暂存和放弃，提交（`⌘↩`）、**提交并推送**、**提交并同步** 以及修改上一次提交。
- 图中显示提交作者头像（具体发送了什么见[网络访问](#network-access)）。

**文件与搜索**（[详情](docs/wiki/Side-Panels.md)）
- 显示 Git 状态的文件树，右键菜单可以在工作区内新建、重命名、移动、复制和删除（移到废纸篓）。
- 文件树下方的 **AI 正在编辑** 列出 Claude Code 或 Codex 刚刚编辑的文件。
- 编辑标签页支持 Rust、TypeScript/TSX、JavaScript、Python、Go、HTML、CSS、JSON、TOML、YAML、Markdown、Bash 的语法高亮，在你信任的文件夹中还可以使用语言服务器（补全、跳转到定义、错误标记）。用 `⌘S` 保存。
- 搜索面板：区分大小写、全词匹配和正则表达式，包含与排除 glob，以及在整个工作区中替换（已跟踪和未跟踪的文件，Git 仓库之外也可以）。

**隐私**：一切都在你的电脑上运行，没有遥测。cozzle 发出的每个网络请求都列在[企业为什么可以放心使用 cozzle](#enterprise)中。

**用 worktree 并行运行多个智能体**
- 右键点击仓库并选择 **用多个智能体尝试…**（或运行 `cozzle worktree new --agent claude --count 3 --prompt "<任务>"`）：每个智能体都有自己的 git worktree 和分支，并开始同一项任务。
- **并排比较** 为每个 worktree 显示一列，包含自基准分支以来的更改及其开发服务器预览；**采用此文件** 可单独复制一个文件。
- **合并此项并关闭其他** 只保留选中的结果。每次最多 4 个，每个仓库最多 8 个；不会强制执行任何操作。

## 面向智能体的 cozzle CLI

在 cozzle 终端里，可以用 `cozzle` 命令控制应用。智能体会自动获得完整指南（[`src/agent_guide.md`](src/agent_guide.md)），你也可以用 `cozzle guide` 查看。

```sh
cozzle browser open http://localhost:3000   # 在共享的浏览器标签页中打开，并等待加载完成
cozzle browser snapshot                     # 可点击元素及其 ref（e1, e2, ...）
cozzle browser click e3
cozzle browser fill e5 "hello@example.com"
cozzle browser draw box e7 --label "按钮溢出了"
cozzle browser console                      # 控制台输出和 JS 错误
cozzle tab new terminal --name dev --run "pnpm dev"
cozzle tab read 4 --lines 40
cozzle open src/main.rs --line 42           # 在编辑标签页中打开文件给用户看
cozzle notify "完成" "测试通过"
```

输出格式是 [TOON](https://github.com/toon-format/toon)，一种节省 token 的紧凑 JSON 表示法。错误写入 stderr，退出码为 1。例如 `cozzle tab list` 的输出：

```
[2]{id,workspace,kind,title,cwd,active}:
  3,1,terminal,zsh,/Users/me/app,true
  4,1,browser,"localhost:3000",/Users/me/app,false
```

## 键盘快捷键

| 操作 | macOS |
|---|---|
| 命令面板 | `⇧⌘P` |
| 新建终端 / 浏览器 / Git 图标签页 | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| 关闭 / 重命名标签页 | `⌘W` / `F2` |
| 在右侧 / 下方用新终端拆分 | `⌘D` / `⇧⌘D` |
| 拆分或合并窗格 / 上一个、下一个窗格 | `⌘\` / `⌥⌘←`、`⌥⌘→` |
| 下一个 / 上一个标签页 | `⇧⌘]` / `⇧⌘[`（也可用 `⌃⇥` / `⌃⇧⇥`） |
| 第 1–10 个标签页 / 工作区 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| 新建 / 关闭工作区 | `⌘N` / `⇧⌘W` |
| 折叠/展开左侧边栏 / 右侧面板 | `⌘B` / `⌥⌘B` |
| 文件 / 源代码管理 / 搜索 / 智能体 | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| 通知 / 全部清除 | `⇧⌘N` / `⌥⌘K` |
| 设置 | `⌘,` |
| 提交 / 推送 | `⌘↩` / `⌥⌘P` |
| 浏览器：地址栏 / 刷新 / 后退 / 前进 | `⌘L` / `⌘R` / `⌘[` / `⌘]` |
| 浏览器：切换视口尺寸 | `⇧⌘M` |
| 保存文件 | `⌘S` |
| 在终端中查找 / 下一个、上一个搜索结果 | `⌘F` / `F4`、`⇧F4` |

“复制标签页”在命令面板中。

在 Linux 和 Windows 上，`⌘` 换成 `Ctrl`，字母键会额外加一个修饰键，这样 `Ctrl+W`、`Ctrl+L` 等 shell 快捷键仍然可用。具体按键以设置面板中的显示为准。

<a id="enterprise"></a>
## 企业为什么可以放心使用 cozzle

**本地优先。** cozzle 完全在你的机器上运行。没有 cozzle 账号，没有 cozzle 服务器，不会把你的代码、文件、终端输出或提示词上传到任何地方。智能体发给其自身服务商的内容，是你与这些工具之间的事；cozzle 不代理、也不记录。

**没有遥测。** cozzle 的源码中没有任何分析、使用跟踪或崩溃上报代码。所有对外请求都列在下面，你可以自行核实。

<a id="network-access"></a>
**完整的网络访问清单。** 除了你（或智能体）在浏览器标签页中打开的页面，cozzle 只会发出以下请求：

| 时机 | 请求 | 发送内容 |
|---|---|---|
| Git 图标签页显示提交作者时 | 从 Gravatar（`gravatar.com/avatar/<md5>`）获取头像；`users.noreply.github.com` 地址从 GitHub（`avatars.githubusercontent.com`、`github.com`）获取。仓库的 `origin` 在 github.com 上时，先用 `GET https://api.github.com/repos/<owner>/<repo>/commits` 查找作者的 GitHub 头像 | Gravatar：只发送作者邮箱的 MD5 哈希。GitHub noreply：地址中本就公开的用户 ID 或登录名。GitHub API：仓库名和提交哈希，不发送邮箱，也不发送登录令牌。头像缓存在 `~/.cache/cozzle/avatars`。"无头像"的结果记住一天；网络错误不记住。 |
| 在浏览器地址栏输入的不是网址时 | 用 设置 → 浏览器 → 搜索引擎 中选择的引擎搜索：Google（默认）、Bing、DuckDuckGo、Naver、Daum、Nate、Yahoo! JAPAN、百度、Qwant、WEB.DE 或 UOL | 只有你输入的文字 |
| cozzle 检查新版本时：启动 10 秒后、之后每 6 小时，以及在菜单中选择“업데이트 확인…”（检查更新）时 | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`。点击“立即更新”后，从 `github.com`、`release-assets.githubusercontent.com` 和 `objects.githubusercontent.com` 下载发布的 zip 和 `SHA256SUMS.txt`。从源码构建的应用中，点击 **安装** 会在可见的终端标签页中运行 `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh`，它从 `raw.githubusercontent.com` 获取脚本，再下载上述发布文件. | 不发送任何内容。没有登录凭据，只带 `User-Agent: cozzle/<version>` 请求头。要停止自动检查，可在 设置 → 通用 →“업데이트 자동 확인”（自动检查更新）中关闭，或在 `~/.config/cozzle/settings.json` 中写入 `"updateCheck": false`。工作区设置文件无法开启或关闭它。 |

**获取 Claude 用量不需要网络。** cozzle 不读取 Claude Code 的登录 token，也不读取钥匙串，不调用任何用量 API。在 cozzle 终端中运行 `claude` 时，cozzle 会加上 `--settings`，把状态栏命令设为 `cozzle-cli statusline`。该命令把 Claude Code 传来的状态栏 JSON（模型、上下文、套餐额度）保存到 `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json`（权限 0600，超过 7 天的文件会被删除）。之后它会运行你自己的状态栏命令，但只采用托管策略或你的 `~/.claude/settings.json` 中设置的命令，绝不运行项目 `.claude/settings*.json` 中的命令。Codex 用量从 Codex 会话记录中读取。

**CLI 仅限本地，范围受控。** cozzle 启动时只在 `127.0.0.1` 的一个随机空闲端口上监听，并用操作系统随机源生成 48 个字符的 token。地址和 token 只通过环境变量传给 cozzle 打开的终端。token 不对的请求会被拒绝，请求大小也有上限。`cozzle` 链接放在权限为 `0700` 的用户专属目录，而不是共享的临时目录。

**cozzle 在磁盘上保存的内容。** 设置和恢复状态保存在 `~/.config/cozzle/`（`settings.json`、`session.json`、已安装的扩展和用户脚本）。cozzle 不会写入 Claude 或 Codex 的令牌或密钥。浏览器中保存的登录信息只把网站、用户名和备注放在 `~/.config/cozzle/logins.json`；密码和两步验证密钥只存入 macOS 钥匙串，作为 cozzle 自己的条目（服务名 `Cozzle Browser Login`）。和普通浏览器一样，浏览器标签页会保留网站 Cookie 和数据以保持登录：保存在操作系统 WebView 的存储中，会话 Cookie 另存于 `~/.config/cozzle/browser-session-cookies.plist`（仅本人可读，权限 600）。在 设置 → 浏览器 → 高级 → 网站数据 →“清除…”可同时清除两者。头像缓存在 `~/.cache/cozzle/avatars`。

**智能体权限由你决定。** 跳过权限确认默认关闭。如需跳过审批，可以在设置中开启开关，或在 `~/.config/cozzle/settings.json` 中设置 `"bypassPermissions": true`。从下次启动的 Claude Code 和 Codex 起生效，且只对在终端中直接输入的命令生效（智能体运行的 `claude -p`、`codex exec` 不受影响）。你自己传入的参数始终优先。

**保守的 Git 操作。** Git 图在 hard reset、强制推送以及删除分支或标签之前都会先确认。强制推送只用 `--force-with-lease`，删除未合并的分支时会提示其中的提交将丢失。以 `-` 开头的分支名、标签名或输入的名称会被拒绝，避免被 Git 当作选项解析。

**开源，可审计。** cozzle 采用 MIT 许可证。整个应用就是一个 Rust 代码库，你可以自己阅读、构建和审计。

**适合企业使用的宽松许可证。** cozzle 以 [MIT 许可证](LICENSE) 发布。企业可以在内部或商业场景中使用、修改和再分发，无需付费、注册或按席位计数。它没有传染性（copyleft）条款：使用 cozzle 或为团队修改它，都不会要求你公开自己的代码。唯一的条件是在 cozzle 的副本中保留版权和许可声明。与其他 MIT 软件一样，它按“原样”提供，不附带任何担保。所用的 Rust 依赖同样采用宽松许可证（MIT、Apache-2.0、BSD、ISC、Zlib 等）；少数为 MPL-2.0，仅在修改这些文件本身时适用，且没有仅限 GPL 的依赖。可以用 `cargo metadata` 自行查看。

## 从源码构建

需要较新的稳定版 Rust 工具链（edition 2024）。

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # 生成 target/release/cozzle 和 target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # 把文件夹作为工作区打开；不带参数则恢复上次会话
```

macOS 应用包：

```sh
cargo install cargo-bundle
cargo bundle --release                       # target/release/bundle/osx/cozzle.app
cp target/release/cozzle-cli target/release/bundle/osx/cozzle.app/Contents/MacOS/
```

只有当 `cozzle-cli` 与应用可执行文件在同一目录时，cozzle 终端里才能使用 `cozzle` CLI，所以需要这一步复制。

## 平台支持

- **macOS**：主要平台。cozzle 在 macOS 上开发并日常使用。
- **Linux 和 Windows**：发布版本包含 Linux tar.gz（x86_64、aarch64）和 Windows zip（x86_64），但这些构建目前还没有定期测试，并且有些功能只在 macOS 上可用（例如填写已保存的浏览器登录信息、更新时就地替换应用）。智能体集成需要 zsh、bash 或 sh。
- 界面提供简体中文、英语、韩语、日语、西班牙语、葡萄牙语（巴西）、德语和法语。在 设置 → 通用 → 语言 中选择，默认跟随系统语言。

## 贡献 / 反馈

cozzle 由 Buzzle 团队开发，不接受团队外部的 Pull Request（会被自动关闭）。欢迎通过 Issue 帮助我们：以错误报告、功能请求或问题咨询的形式[提交 Issue](https://github.com/teamBuzzle/cozzle/issues/new/choose)。咨询可以用任何语言书写。使用说明见 [Wiki](https://github.com/teamBuzzle/cozzle/wiki)。

安全漏洞请不要公开提交 Issue，而是通过[非公开安全公告](https://github.com/teamBuzzle/cozzle/security/advisories/new)报告。详见 [SECURITY.md](SECURITY.md) 和 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 许可证

MIT。见 [LICENSE](LICENSE)。
