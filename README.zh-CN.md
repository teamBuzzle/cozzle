[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | **简体中文** | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="cozzle 图标"></p>

# cozzle

<p align="center">
  <a href="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml"><img src="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle"><img src="https://api.scorecard.dev/projects/github.com/teamBuzzle/cozzle/badge" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/17648"><img src="https://www.bestpractices.dev/projects/17648/badge" alt="OpenSSF Best Practices"></a>
  <a href="https://codecov.io/gh/teamBuzzle/cozzle"><img src="https://codecov.io/gh/teamBuzzle/cozzle/graph/badge.svg" alt="Test coverage"></a>
  <a href="https://api.reuse.software/info/github.com/teamBuzzle/cozzle"><img src="https://api.reuse.software/badge/github.com/teamBuzzle/cozzle" alt="REUSE compliant"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Build Level 3"></a>
  <a href="https://github.com/teamBuzzle/cozzle/releases"><img src="https://img.shields.io/github/downloads/teamBuzzle/cozzle/total?label=downloads" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

cozzle 是一个智能体开发环境（ADE，Agentic Development Environment）：在同一个原生窗口里，你和编码智能体（Claude Code、Codex）共享终端、浏览器、Git 历史和文件。由 Buzzle 团队使用 Rust 和 [gpui](https://www.gpui.rs/) 开发。

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="智能体在页面上标出溢出的按钮，修复后再次确认；多个智能体的状态并排显示；在卡片上批准权限请求"></p>

## 亮点

- **智能体使用你正在看的浏览器。** Claude Code 和 Codex 在你眼前的浏览器标签页里打开页面、点击、填写表单、读取控制台和网络，并在页面上绘制方框和标签。
- **让多个智能体做同一件事，再比较结果。** 每个智能体在自己的 git worktree 中工作。用 **用多个智能体尝试…** 让它们开始同一个任务，用 **并排比较** 分列查看结果，再用 **合并此项并关闭其他** 留下最好的一个。
- **为同时运行多个智能体而做。** 把视图拆分成多个窗格。智能体在等你的标签页会出现黄点，标签页显示未读数，通知顶部汇总 **待处理** 的请求。
- **不用找终端就能回答权限确认。** Claude Code 的权限请求和问题，以及 Qwen Code、GitHub Copilot CLI 和 OpenCode 的权限请求，以卡片显示；点击 **允许**、**拒绝** 或某个选项，用 **前往终端** 跳到对应标签页，或者使用系统通知中的按钮。
- **在编辑器里把代码交给智能体。** 针对问题的 **用智能体修复** 和针对选中内容的 **询问智能体**，只有在你点击时才会发送代码；提出的修改只有在你同意后才会应用。
- **会话会恢复。** 重新打开 cozzle，工作区、标签页、窗格和浏览器地址都会回来，智能体从中断处继续。用 **在后台继续** 退出时，终端会继续运行。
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

Linux（x86_64 和 aarch64；需要 glibc 2.39 或更高版本，如 Ubuntu 24.04，以及 WebKitGTK 4.1）：同一条命令会把 `cozzle` 和 `cozzle-cli` 放到 `~/.local/bin`，并在 `~/.local/share/applications` 添加菜单项。再次运行即可更新；也可以用更新卡片上的 **立即更新** 就地替换这两个文件。

Windows（x86_64）：从 [Releases](https://github.com/teamBuzzle/cozzle/releases) 下载 `cozzle-<版本>-windows-x86_64.zip`，解压后运行 `cozzle.exe`。程序没有代码签名，首次启动时 SmartScreen 可能会发出警告（更多信息 → 仍要运行）。

## 功能

这里用一行一条列出全部功能。命令、选项和设置项名称见 [wiki](docs/wiki/Home.md)。

**工作区、标签页和窗格**（[详情](docs/wiki/Workspaces-and-Tabs.md)）
- 可以把多个项目文件夹作为工作区打开，每个工作区有自己的标签页。
- **打开远程文件夹…** 通过系统的 `ssh` 打开 `user@host:/路径`：终端和智能体在该主机上运行，重启后会重新连接；文件、搜索、源代码管理面板和编辑器也通过同一连接处理服务器上的文件和 Git（[详情](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)）。
- **打开远程文件夹…** 通过系统的 `ssh` 打开 `user@host:/路径`：终端和智能体在该主机上运行，重启后会重新连接（文件和 Git 面板仅限本地文件夹）（[详情](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)）。
- **在容器中新建智能体** 在只能看到工作区文件夹的 `docker` 或 `podman` 容器中运行 Claude Code 或 Codex：看不到主目录、SSH 密钥和其他仓库，去掉所有 capability，登录保存在卷中（[详情](docs/wiki/Agent-Containers.md)）。
- 标签页有四种：终端、浏览器、Git 图和文件编辑器。
- 把视图拆分成多个窗格，每个窗格有自己的标签栏；把标签页拖到窗格边缘即可在那里拆分，拖动边界可以调整大小。
- 重命名、排序、复制和关闭标签页；标签页图标显示其中的程序或页面。
- 在标签页右键菜单或命令面板中选 **复制标签页 ID**，复制智能体使用的编号，就可以说“控制标签页 7”；标签页的提示里也会显示。
- 命令面板可以按名称运行任何操作。
- 按住 `⌘` 几秒钟，按钮和标签页上会显示快捷键提示。
- 左侧边栏和右侧面板可以调整宽度或隐藏。
- 会话恢复：重新打开 cozzle，工作区、标签页、窗格、浏览器地址和打开的文件都会回来。
- 系统开启“减少动态效果”时，界面动画会关闭。

**并行智能体**（[详情](docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent)）
- 每个智能体一个 git worktree：在仓库的右键菜单里，让 Claude Code、Codex 或终端在各自的 worktree 和分支中启动。
- worktree 作为工作区显示在仓库下方，并显示分支和未提交的改动数。
- **合并并关闭 worktree** 把分支合并回仓库并清理；**关闭 worktree** 则保留分支。
- **用多个智能体尝试…** 把同一个任务交给最多四个智能体，各自在自己的 worktree 中进行。
- **并排比较** 为每次尝试显示一列，包含它的改动和页面预览。
- **采用此文件** 从另一次尝试中复制一个文件。
- **合并此项并关闭其他** 只保留你选中的那次尝试。
- 不做任何强制操作：遇到冲突会停下并打开 Git 图，未提交的工作不会不经询问就被丢弃。
- 智能体也可以用 cozzle CLI 自己创建和合并 worktree。

**GitHub, GitLab, Gitea, Forgejo, Bitbucket**（[详情](docs/wiki/GitHub.md)）
- Git 面板通过你已登录的 `gh` 显示当前分支的拉取请求、检查、审查结论和未解决的评论。可以 **创建 PR**、经就地确认后 **合并**，并一键把失败检查的日志或审查评论发给智能体。
- **议题** 列出仓库中未关闭的议题；点 **开始** 会创建 worktree、打开 `#123` 标签页并让智能体处理该议题。超过智能体上限的议题会排队等待。
- GitLab（gitlab.com 和自托管）通过你已登录的 `glab`，Gitea 和 Forgejo 通过 `tea`（不含审查评论和日志），功能相同。Bitbucket 只有链接。自托管服务器按名称或 `gitHosts` 设置识别，其他服务器按普通 git 使用。

**智能体与提醒**（[详情](docs/wiki/AI-Agents.md)）
- 在 cozzle 终端里照常运行 `claude` 或 `codex`，cozzle 会告诉智能体如何使用浏览器、终端和编辑器，无需任何设置。
- 智能体的标签页行会显示分支和状态：闪动的 **工作中**、**等待输入** 或 **已完成**。
- 回合结束、权限请求和智能体发来的消息都会在应用内和系统通知中提醒；点击通知即可跳到对应标签页。
- 系统通知可以按类型关闭（**需要输入时**、**回合完成**、**失败**），**声音** 也可以关闭（[详情](docs/wiki/Settings.md#general)）。
- 多个标签页恢复同一个 Claude Code 会话时，只有最新的标签页会收到它的状态和通知（[详情](docs/wiki/AI-Agents.md#subagents)）。
- 每个标签页显示未读数，通知顶部的 **待处理** 汇总所有等待回答的请求。
- 权限卡片：用 **允许**、**本次会话允许**、**拒绝** 或某个选项行回答权限请求、问题或计划审批（多选题勾选后点 **提交**）；**前往终端** 打开提问的标签页，**×** 关闭卡片，请求在任何地方被回答后卡片都会消失。在 macOS 和 Linux 上，系统通知里也有按钮（[详情](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)）。
- 子智能体列在启动它的标签页下方，并显示状态：**运行中**、**等待输入**、**已完成**、**失败**、**已取消** 或 **未知**；点击即可在旁边查看它的只读实时日志（[详情](docs/wiki/AI-Agents.md#subagents)）。
- 智能体团队的成员会作为终端标签页在负责人旁边打开。
- 智能体可按 ID 控制任意标签页：向终端输入、发送 Ctrl+C 等按键、等待输出、读取编辑器中未保存的文字、保存、重新载入和移动标签页。向不是自己创建的终端标签页输入前，会用卡片询问你：**允许**、**在此标签页允许** 或 **拒绝**（[详情](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)）。
- 状态栏显示每个运行中智能体的模型、剩余上下文和套餐额度（5 小时、每周、按模型的每周额度和额外用量）。
- 智能体面板显示 Claude Code 和 Codex 在该工作区加载的内容：规则、技能、子智能体、命令、MCP 服务器和钩子。
- 会话列表显示最近的会话，用 **恢复此会话** 继续其中一个。
- 重启后，之前在运行的智能体会在原来的标签页中继续会话。
- 防止睡眠：智能体工作时电脑不会进入睡眠。
- 跳过权限确认：一个可选的开关，默认关闭。
- 其他终端智能体：Gemini CLI、Qwen Code、GitHub Copilot CLI 和 OpenCode 通过 cozzle 在启动时交给它们的钩子报告工作中、等待输入和完成，Gemini CLI、Qwen Code 和 OpenCode 还会在状态栏显示模型和上下文。Goose、Amp、Aider、Cursor CLI、Kiro CLI 和 Crush 有标签页名称、根据输出显示的工作中，以及根据其自身通知或响铃显示的等待输入。在其文档支持时都有会话恢复；Qwen Code、GitHub Copilot CLI（默认模式）和 OpenCode 的权限请求会以带 **允许** 和 **拒绝** 的卡片显示，并通过它们自己的钩子回答；Gemini CLI、Codex 等其他智能体在终端中回答（**前往终端**）（[详情](docs/wiki/AI-Agents.md#agent-support-levels)）。

**终端**（[详情](docs/wiki/Terminal.md)）
- 终端标签页基于 Ghostty 终端引擎运行，可以沿用你的 Ghostty 字体和配色。
- cozzle 重启或更新时，终端继续运行。
- 有程序在运行时退出，可以选择 **全部结束并退出** 或 **在后台继续**。
- 标签页以其中运行的程序命名，例如 Claude Code 或 `npm run dev`。
- 在终端中查找文本，包括回滚缓冲区。
- 点击链接可以在 cozzle 浏览器或默认浏览器中打开，也可以复制。
- 粘贴图片供 Claude Code 或 Codex 读取；文件会粘贴为路径，粘贴多行文本前会先询问。
- 右键菜单：复制、粘贴、清屏、拆分，以及在同一文件夹打开新终端。
- 字体、字号、配色主题、光标、响铃、滚动速度和回滚缓冲区设置（[详情](docs/wiki/Settings.md#terminal)）。
- `⌘←`、`⌥⌫` 等 macOS 行编辑键与在其他应用中一样可用。
- 关闭有程序在运行的标签页时会先询问。

**浏览器**（[详情](docs/wiki/Browser.md)）
- 浏览器标签页使用操作系统的 WebView；登录一次，所有标签页都保持登录，重启后也一样。
- 地址栏可以打开网址和本地文件，并用你选择的搜索引擎搜索。
- 设备预设：自适应、手机、平板、PC 和 TV 尺寸；窗格较窄时这一行可横向滚动。
- 智能体在你看到的标签页里点击、输入，并读取页面、控制台和网络。
- 智能体在页面上绘制方框、高亮、箭头和标签，向你指出它说的是哪里。
- 页面工具（WebMCP）：网站为 AI 智能体提供工具时，智能体直接使用这些工具，而不是逐步点击页面。
- 设计模式（macOS）：点击页面上的元素并写下要改的内容，智能体会收到该元素的选择器、样式和截图（[详情](docs/wiki/Browser.md#design-mode)）。
- 页面对话框（alert、confirm、prompt）以卡片形式显示在所属标签页中，其他标签页照常可用（macOS）。
- 下载的文件保存到“下载”文件夹。
- 已保存的登录信息（macOS）：密码保存在钥匙串中，智能体只能在完全匹配的网站上填入，始终看不到密码；默认在使用前 cozzle 会先询问你；手动登录后，会出现询问是否保存或更新密码的提示条（[详情](docs/wiki/Browser.md#saved-logins)）。
- 通行密钥只属于你：只有你能发起通行密钥请求，智能体不能（在 macOS 上需要带有 Apple 通行密钥权限的版本，目前的发行版没有）。
- 扩展（macOS 15.4 或更高版本）和用户脚本，只有你自己安装的才会运行。
- Web 检查器、缩放、新标签页起始页，以及 macOS 上的打印。

**Git**（[详情](docs/wiki/Git-Graph.md)）
- Git 图标签页：提交轨道、分支和标签的标记、作者头像、搜索、带改动文件的提交详情，以及可拖动调整宽度的列（标签页较窄时表格和工具栏可横向滚动）。
- 图会在后台 fetch，始终保持最新。
- 工具栏：fetch、pull、push、发布分支、创建分支和 stash。
- 右键菜单中的图操作：检出、创建分支和标签、cherry-pick、revert、合并、rebase、reset、squash、丢弃提交、编辑提交信息、比较提交，以及在代码托管平台（GitHub、GitLab、Bitbucket、Gitea、Forgejo）上打开。
- stash 显示在图上，可以应用、弹出、查看、从中创建分支或丢弃。
- 冲突栏：显示正在进行的操作和冲突文件，可以按文件或按冲突选择 **采用当前**、**采用传入** 或 **两者都采用**。
- 答案确定的冲突会自动解决，你做过一次的解决方式下次会被复用。
- 会丢失工作的操作（hard reset、强制推送、删除分支或标签）会先询问。
- 源代码管理面板：按仓库查看改动，暂存、取消暂存、放弃、提交、**提交并推送**、**提交并同步**、修改上次提交、切换分支和 stash。
- 在该面板中为改动的行添加评论，点 **发送** 一次性发给最后编辑该文件的智能体（[详情](docs/wiki/Side-Panels.md#source-control)）。

**文件与编辑器**（[详情](docs/wiki/File-Editor.md)）
- 用颜色显示 Git 状态的文件树，右键菜单可以新建、重命名、移动、复制和删除（移到废纸篓）。
- 文件树下方的 **AI 正在编辑** 列出智能体正在编辑或刚刚编辑的文件，并标明是哪个智能体。
- 编辑器标签页支持 35 种语言的语法高亮，包括 TypeScript、Python、Go、Rust、Java、Swift、C/C++、Dart、Vue 和 Dockerfile。
- 可选的 Vim 按键：普通、插入和可视模式，可配合移动和文本对象使用的操作符、计数、`.` 重复、寄存器以及 `:w`/`:q`（[详情](docs/wiki/File-Editor.md#vim-keys)）。
- 文件树下方的 **检查点**：每个智能体回合的文件都会独立于 Git 历史保存；可以查看此后的更改，或把文件恢复到那时。
- 编辑：多光标与列选择、按语法扩大选区、转到文件、转到符号、后退与前进，以及与上次提交相比的更改标记和**还原更改**。
- 语言服务器：代码补全、类型与文档悬停卡片和签名卡片、跳转到定义、查找引用与实现、带预览的跨文件重命名、格式化（也可在保存时）以及工作区符号，全部位于右键菜单和命令面板中。
- 最繁重的工作交给编辑器旁边的智能体：**询问智能体**、**用智能体修复**，或终端里的 Claude Code 和 Codex。
- Python(debugpy)以及 C、C++、Rust 和 Swift(lldb-dap)调试器:条件断点、单步执行、调用堆栈、变量、监视表达式和调试控制台([详情](docs/wiki/File-Editor.md#debugger))。
- 大文件：最大 20 MB 可编辑，最大 50 MB 以只读方式打开；为保证输入流畅，大文件会关闭自动换行和语言服务器（[详情](docs/wiki/File-Editor.md)）。
- 问题直接显示在代码行内，按严重程度着色，行尾显示说明。
- 角落显示问题数量；`F8` 和 `⇧F8` 跳到下一个和上一个问题。
- 可以从问题的悬停卡片或键盘选择快速修复。
- **用智能体修复** 把问题交给 Claude Code 或 Codex。
- **询问智能体** 针对选中的行提问；提出的修改以差异形式显示，由你 **应用** 或 **放弃**。
- 单次回答默认 3 分钟后停止；这个时限可以在设置中修改（[详情](docs/wiki/File-Editor.md#fix-with-agent-and-ask-agent)）。
- 光标所在行的提交信息：谁、何时、在哪个提交中修改；悬停可查看详情。
- 文件错误用通俗的说明和操作按钮呈现：文件在磁盘上被改动时可以 **从磁盘重新加载** 或 **保留我的更改**，保存失败时可以 **重试**。
- 语言服务器提示一键处理：**信任** 文件夹、**安装** 缺少的服务器，或 **重试** 已停止的服务器。
- 有未保存更改的标签页会有标记，关闭前会先询问。

**搜索**（[详情](docs/wiki/Side-Panels.md#search)）
- 边输入边搜索整个工作区，支持区分大小写、全字匹配和正则表达式。
- 可以用包含或排除的文件来缩小搜索范围。
- 可以替换一处、一个文件或全部。

**设置与更新**（[详情](docs/wiki/Settings.md)）
- 在设置顶部选择保存位置：**全局保存**，或 **保存到项目**（可与团队共享的文件）。
- 可以按名称搜索设置。
- 界面提供 8 种语言，默认跟随系统语言。
- **权限** 显示 cozzle 在 macOS 上可以使用的项目；**摄像头** 和 **麦克风** 会先为需要它们的网站向 macOS 申请访问（[详情](docs/wiki/Settings.md)）。
- **立即更新** 会下载新版本并校验其签名和校验和，然后在原处重启，终端继续运行（[详情](docs/wiki/Security-and-Privacy.md#update-signatures)）。
- 提供全部快捷键的列表，在 macOS 上还有完整的菜单栏。
- cozzle 崩溃或窗口无响应时，会只在本机保存一份报告（不会发送），并在下次启动时提示；点击即可显示文件，把它附到 issue 上即可（[详情](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)）。

**隐私**：一切都在你的电脑上运行，没有遥测。cozzle 发出的每个网络请求都列在[企业为什么可以放心使用 cozzle](#enterprise)中。

## 面向智能体的 cozzle CLI

`cozzle` 是一个在 cozzle 终端内控制应用的命令：标签页、浏览器、文件、worktree 和通知。在 cozzle 终端里启动 `claude` 或 `codex` 时，智能体会自动获得这个命令和它的指南，无需任何设置。例如，`cozzle browser open http://localhost:3000` 会在你看到的浏览器标签页中打开页面。

全部命令见 wiki 的 [cozzle CLI](docs/wiki/Cozzle-CLI.md) 页面。

## 键盘快捷键

| 操作 | macOS |
|---|---|
| 命令面板 | `⇧⌘P` |
| 新建终端 / 浏览器 / Git 图标签页 | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| 用新终端向右 / 向下拆分 | `⌘D` / `⇧⌘D` |
| 下一个 / 上一个标签页 | `⇧⌘]` / `⇧⌘[` |
| 跳到标签页 1–10 / 工作区 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| 文件 / 源代码管理 / 搜索 / 代理 | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| 询问智能体（在编辑器中） | `⇧⌘I` |
| 设置 | `⌘,` |

全部快捷键以及 Linux 和 Windows 上的按键，见 wiki 的 [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md)。

<a id="enterprise"></a>
## 企业为什么可以放心使用 cozzle

**本地优先。** cozzle 完全在你的机器上运行。没有 cozzle 账号，没有 cozzle 服务器，不会把你的代码、文件、终端输出或提示词上传到任何地方。智能体发给其自身服务商的内容，是你与这些工具之间的事；cozzle 不代理、也不记录。

**没有遥测。** cozzle 的源码中没有任何分析、使用跟踪或崩溃上报代码。所有对外请求都列在下面，你可以自行核实。

<a id="network-access"></a>
**完整的网络访问清单。** 除了你（或智能体）在浏览器标签页中打开的页面，cozzle 只会发出以下请求：

| 时机 | 请求 | 发送内容 |
|---|---|---|
| Git 图标签页显示提交作者时 | 从 Gravatar（`gravatar.com/avatar/<md5>`）获取头像；`users.noreply.github.com` 地址从 GitHub（`avatars.githubusercontent.com`、`github.com`）获取。仓库的 `origin` 在 github.com 上时，先用 `GET https://api.github.com/repos/<owner>/<repo>/commits` 查找作者的 GitHub 头像 | Gravatar：只发送作者邮箱的 MD5 哈希。GitHub noreply：地址中本就公开的用户 ID 或登录名。GitHub API：仓库名和提交哈希，不发送邮箱，也不发送登录令牌。头像缓存在 `~/.cache/cozzle/avatars-v2`。"无头像"的结果记住一天；网络错误不记住。 |
| 在浏览器地址栏输入的不是网址时 | 用 设置 → 浏览器 → 搜索引擎 中选择的引擎搜索：Google（默认）、Bing、DuckDuckGo、Naver、Daum、Nate、Yahoo! JAPAN、百度、Qwant、WEB.DE 或 UOL | 只有你输入的文字 |
| cozzle 检查新版本时：启动 10 秒后、之后每 6 小时，以及在菜单中选择“업데이트 확인…”（检查更新）时 | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`。点击“立即更新”后，从 `github.com`、`release-assets.githubusercontent.com` 和 `objects.githubusercontent.com` 下载发布的 zip 和 `SHA256SUMS.txt`。从源码构建的应用中，点击 **安装** 会在可见的终端标签页中运行 `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh`，它从 `raw.githubusercontent.com` 获取脚本，再下载上述发布文件. | 不发送任何内容。没有登录凭据，只带 `User-Agent: cozzle/<version>` 请求头。要停止自动检查，可在 设置 → 通用 →“업데이트 자동 확인”（自动检查更新）中关闭，或在 `~/.config/cozzle/settings.json` 中写入 `"updateCheck": false`。工作区设置文件无法开启或关闭它。 |

**获取 Claude 用量不需要网络。** cozzle 不读取 Claude Code 的登录 token，也不读取钥匙串，不调用任何用量 API。模型、上下文和套餐额度来自你电脑上 Claude Code 自己的状态栏数据，Codex 用量则从它的会话日志读取。（[工作原理](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage)）

**CLI 仅限本地，范围受控。** `cozzle` 命令只能在这台电脑上访问应用，并使用一个只有 cozzle 打开的终端才会拿到的随机令牌。其他电脑无法访问，没有令牌的请求会被拒绝。（[详情](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel)）

**有意不提供手机远程控制。** cozzle 没有用于从手机或其他网络操控代理的移动应用、中继服务器或设备配对功能。这类功能意味着需要一个能向存有代码和凭据的终端输入内容的云中继或开放端口，因此为了企业使用而不提供。所有操作都只在运行 cozzle 的电脑上进行。

**更新经过签名。** 每个发布的校验和文件都用团队自己的密钥签名，签名或校验和不匹配的更新不会被安装。([详情](docs/wiki/Security-and-Privacy.md#update-signatures))

**cozzle 在磁盘上保存的内容。** 设置、用于恢复的状态，以及让你保持登录的浏览器 Cookie 和网站数据。cozzle 从不保存 Claude 或 Codex 的 token 或密钥。设置 → 浏览器 → 高级 → 网站数据 → **清除…** 可以删除浏览器数据。（[全部文件](docs/wiki/Security-and-Privacy.md#what-stays-on-disk)）

**智能体看不到已保存的密码，且登录信息只能在 macOS 上保存。** 密码保存在 macOS 钥匙串中，钥匙串里的条目归保存它的应用所有。在 Linux 和 Windows 上，以同一用户身份运行的任何应用都能读取密码存储，所以 cozzle 不在那里保存登录信息。智能体只能在完全匹配的网站上填入登录信息而无法读取，通行密钥请求只有你能发起。（[详情](docs/wiki/Browser.md#saved-logins)）

**智能体权限由你决定。** 跳过权限确认默认关闭，只有你能在设置中开启。随项目附带的设置文件只能把它关闭，不能开启。（[详情](docs/wiki/AI-Agents.md#skip-permission-prompts)）

**智能体读到的内容一律当作数据。** 网页、文件、终端输出和其他智能体的输出中，可能有为操纵智能体而写的文字。cozzle 的指南要求智能体只听从你的指示，对来自内容的请求先询问再行动。（[详情](docs/wiki/Security-and-Privacy.md#content-that-agents-read)）

**智能体启动智能体有上限。** 一次请求最多启动 4 个智能体，每个仓库最多保留 8 个这样产生的 worktree，而且每次有智能体启动其他智能体，你都会收到通知。任务以数据的形式传递，绝不会被当作命令执行。（[详情](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task)）

**用智能体修复和询问智能体只在你点击时发送代码。** 一次性回答可以读取文件，但不能运行命令或修改文件；提出的修改只有在你点击 **应用** 后才会生效。（[详情](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent)）

**项目文件无法运行代码。** 随仓库附带的设置文件只能更改外观和便利性设置，语言服务器只在你信任的文件夹中启动。（[详情](docs/wiki/Security-and-Privacy.md#workspace-settings-file)）

**保守的 Git 操作。** Git 图在 hard reset、强制推送以及删除分支或标签之前都会先确认。强制推送只使用安全的方式，不会覆盖你尚未拉取的远程提交。（[详情](docs/wiki/Security-and-Privacy.md#git-graph)）

**开源，可审计。** cozzle 采用 MIT 许可证。整个应用就是一个 Rust 代码库，你可以自己阅读、构建和审计。

**适合企业使用的宽松许可证。** cozzle 以 [MIT 许可证](LICENSE) 发布。企业可以在内部或商业场景中使用、修改和再分发，无需付费、注册或按席位计数，也没有公开自有代码的义务。唯一的条件是在 cozzle 的副本中保留版权和许可声明；软件按原样提供，不附带任何担保。没有任何依赖是仅限 GPL 的。（[详情](docs/wiki/Security-and-Privacy.md#license)）

## cozzle 如何检查

- **每次推送和拉取请求**都会在 macOS、Linux 和 Windows 上构建并测试 cozzle，并运行把警告视为错误的 Clippy。
- **依赖**用 cargo-deny 对照 RustSec 安全公告数据库和适配 MIT 的许可证白名单检查，并且只来自 crates.io。Dependabot 每周提出更新。
- **静态分析**使用 CodeQL，OpenSSF Scorecard 每周为仓库的安全实践打分（见上方徽章）。
- **属性测试和模糊测试**向读取外部数据的解析器（Git 输出、服务器响应、远程 URL、代码片段）输入随机数据，确保畸形输入不会让应用崩溃。模糊测试在每个拉取请求和每周运行。
- **发布**由发布工作流构建，附带签名校验和、Sigstore 签名、SLSA 构建级别 3 的来源证明和 CycloneDX SBOM。

详情：[Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md)。

## 面向组织

- **由 IT 固定的设置。** 通过 通过 MDM 下发的 macOS 配置描述文件、Windows 注册表或 Linux 文件，可以关闭跳过权限确认、扩展、用户脚本、已保存的登录、更新检查、让代理修复 / 询问代理、远程文件夹和设计模式，让 **代理使用存储的登录信息前询问** 保持开启，并限定 cozzle 集成哪些代理、一次最多启动几个。这些设置行会显示 **由你的组织管理**，用户无法更改。
- **可验证的下载。** 每个发布文件都带有 GitHub 构建证明（`gh attestation verify <文件> -R teamBuzzle/cozzle`）和签名的校验和，即使还没有平台代码签名，安全团队也有批准的依据（[详情](docs/wiki/Security-and-Privacy.md#update-signatures)）。
- **本地审计日志。** 把代理的每个操作（命令、打开的页面、权限回答、登录填充、worktree 合并）逐行写入本机文件。密码和输入的文字从不写入。
- **在公司代理后也能用。** 终端原样保留代理和证书设置，cozzle 自己的更新检查遵循系统代理。

设置方法和示例文件：[For organizations](docs/wiki/For-Organizations.md)。

安全问卷：[Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md)。

## 从源码构建

需要较新的稳定版 Rust 工具链（edition 2024）。

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # 生成 target/release/cozzle 和 target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # 把文件夹作为工作区打开；不带参数则恢复上次会话
```

在 macOS 上，`scripts/bundle-dev.sh release` 会构建并打开开发用的 `cozzle.app`。所需环境和详细说明见 wiki 的 [Getting started](docs/wiki/Getting-Started.md#build-from-source)。

## 平台支持

- **macOS**：主要平台。cozzle 在 macOS 上开发并日常使用。
- **Linux**（x86_64、aarch64）和 **Windows**（x86_64）与 macOS 同样获得完整支持：每次推送到 `main`、每个拉取请求以及每周都会在 CI 中构建和测试。终端、智能体、Git、文件、浏览器、**立即更新**（就地替换并校验签名）、防止睡眠、通知和保存登录信息均与 macOS 一样可用。登录信息保存在用主密码解锁的加密保险库中，因为这些系统的密码存储可被你运行的任何程序读取。仅 macOS 支持：设计模式、浏览器扩展、页面对话框卡片、`browser screenshot`、保存密码提示条、代理使用已保存登录前的确认卡片和菜单栏。在 Windows 上，退出应用时终端也会结束（没有终端宿主）。完整表格：[平台支持](docs/wiki/Platform-Support.md)。智能体集成需要 zsh、bash 或 sh。
- 界面提供简体中文、英语、韩语、日语、西班牙语、葡萄牙语（巴西）、德语和法语。在 设置 → 通用 → 语言 中选择，默认跟随系统语言。

## 贡献 / 反馈

cozzle 由 Buzzle 团队开发，欢迎任何人提交 Pull Request。较大的改动请先开 Issue 商定方案，再按[Pull Request 步骤](CONTRIBUTING.md#pull-requests)提交。你也可以以错误报告、功能请求或问题咨询的形式[提交 Issue](https://github.com/teamBuzzle/cozzle/issues/new/choose)。咨询可以用任何语言书写。使用说明见 [Wiki](https://github.com/teamBuzzle/cozzle/wiki)。

原因：cozzle 运行在你的终端、已登录的浏览器和凭据旁边，因此团队成员会审查外部 Pull Request 的每一行代码，也只有团队成员可以合并。这样可以持续堵住供应链攻击的路径，让隐私承诺始终可以核实。MIT 许可证仍然允许你审计、fork 和修改全部代码。[了解更多](CONTRIBUTING.md#why-cozzle-works-this-way)

谁在维护：自 2022 年 2 月起持续开发和运营 Buzzle 的 Buzzle 团队。cozzle 是团队每天开发 Buzzle 所用的工具，只要团队在用就会持续维护：频繁发布签名版本，每周检查依赖和上游变化，MIT 许可证让组织随时可以自行构建和签名。[详情](SECURITY.md#who-maintains-cozzle-and-for-how-long)。

安全漏洞请不要公开提交 Issue，而是通过[非公开安全公告](https://github.com/teamBuzzle/cozzle/security/advisories/new)报告。详见 [SECURITY.md](SECURITY.md) 和 [CONTRIBUTING.md](CONTRIBUTING.md)。

项目文档：[治理](GOVERNANCE.md)、[行为准则](CODE_OF_CONDUCT.md)、[路线图](ROADMAP.md)、[架构](docs/ARCHITECTURE.md)、[保障案例](docs/ASSURANCE_CASE.md)（英文）。

## 许可证

MIT。见 [LICENSE](LICENSE)。
