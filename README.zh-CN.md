[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | **简体中文** | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<h1 align="center"><img src="assets/icon/cozzle-512.png" width="56" height="56" alt="" align="absmiddle"> cozzle</h1>

<h3 align="center">为 Web 开发者打造的 ADE</h3>

<p align="center">
  <a href="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml"><img src="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle"><img src="https://raw.githubusercontent.com/teamBuzzle/cozzle/badges/scorecard.svg" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/17648"><img src="https://www.bestpractices.dev/projects/17648/badge" alt="OpenSSF Best Practices"></a>
  <a href="https://codecov.io/gh/teamBuzzle/cozzle"><img src="https://codecov.io/gh/teamBuzzle/cozzle/graph/badge.svg" alt="Test coverage"></a>
  <a href="https://api.reuse.software/info/github.com/teamBuzzle/cozzle"><img src="https://api.reuse.software/badge/github.com/teamBuzzle/cozzle" alt="REUSE compliant"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Build Level 3"></a>
  <a href="https://github.com/teamBuzzle/cozzle/releases"><img src="https://raw.githubusercontent.com/teamBuzzle/cozzle/badges/downloads.svg" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

<p align="center">代理改完网页界面后，会在你正看着的那个浏览器标签页里自己检查结果。终端、浏览器和 Git 都在一个窗口里。代理在你已登录的网站上也能干活，但看不到你的密码。</p>

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="代理在页面上标出溢出的按钮，修好后再检查一遍；几个代理的状态并排显示；在卡片上回答权限请求"></p>

<a id="install"></a>
## 安装

**macOS**（Apple 芯片和 Intel）。在终端中运行：

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

脚本下载最新版本，用 `SHA256SUMS.txt` 校验，然后把 `cozzle.app` 放进 `/Applications`（或 `~/Applications`）。有新版本时，cozzle 会显示 **立即更新**，并用同样的方式自行更新。

也可以用 Homebrew：

```sh
brew install --cask teambuzzle/cozzle/cozzle
```

还可以从 [Releases](https://github.com/teamBuzzle/cozzle/releases) 下载 `.dmg`。应用没有 Apple Developer ID 签名，所以 macOS 会阻止首次启动，而且从 macOS 15 起，右键点按 → 打开 也绕不过去。安装命令和 Homebrew 都会清除下载的隔离标记，因此不会遇到这个问题。使用 `.dmg` 时，先尝试打开一次 cozzle，再前往 系统设置 → 隐私与安全性 点按 **仍要打开**，或者运行 `xattr -dr com.apple.quarantine /Applications/cozzle.app`。

**Linux**（x86_64 和 aarch64；需要 glibc 2.39 或更高版本，如 Ubuntu 24.04，以及 WebKitGTK 4.1）。同一条命令会把 `cozzle` 和 `cozzle-cli` 放进 `~/.local/bin`，并在 `~/.local/share/applications` 添加菜单项。再次运行即可更新，也可以点更新卡片上的 **立即更新**，它会就地替换这两个文件。要用包管理器为所有用户安装和更新，只需添加一次 cozzle 的签名软件源（[步骤](docs/wiki/Getting-Started.md#install-with-apt-or-dnf-linux)），然后运行 `sudo apt install cozzle`（Ubuntu 24.04 或更高版本、Debian 13）或 `sudo dnf install cozzle`（Fedora 44 或更高版本）。签名密钥为 `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B`，有效期至 2031-12-26。

**Windows**（x86_64）。从 [Releases](https://github.com/teamBuzzle/cozzle/releases) 下载 `cozzle-v<version>-windows-x86_64.zip`，解压后运行 `cozzle.exe`。程序没有代码签名，首次启动时 SmartScreen 可能会发出警告（更多信息 → 仍要运行）。

**用提示词安装**（macOS、Linux 和 Windows）。如果你已经在用 Claude Code、Codex 或 Gemini CLI 等编程代理，把下面这段提示词粘贴给它。内容是请它安装 cozzle，并用你的语言回答：

```text
Install cozzle (https://github.com/teamBuzzle/cozzle) on this computer.
Download https://raw.githubusercontent.com/teamBuzzle/cozzle/main/docs/AGENT_INSTALL.md with curl, read all of it, then follow it.
Ask me before anything that needs my password or replaces an installed cozzle.
Answer in my language.
```

代理会按照[面向代理的安装步骤](docs/AGENT_INSTALL.md)操作。它用 `SHA256SUMS.txt` 校验下载的文件，替换已安装的 cozzle 之前会先问你。完成后，它会告诉你版本、安装位置和卸载方法。安装的文件与上面的方式相同，所以上面关于没有签名的说明在这里同样适用。

详细步骤和问题排查见 [Getting started](docs/wiki/Getting-Started.md#1-install)。

它支持 Claude Code、Codex 和其他终端代理。ADE 指代理开发环境（Agentic Development Environment）。cozzle 由 Buzzle 团队用 Rust 和 [gpui](https://www.gpui.rs/) 开发，团队每天都用它来开发 Buzzle。

一切都在你的电脑上运行。cozzle 应用在本地运行，你接入的代理则与各自提供商的 API 通信。

## 亮点

- **Agent Browser Point: 智能体直接在页面上指给你看。** 它不只用文字描述问题，而是在你正在看的浏览器标签页中，在准确的位置画出方框、箭头和标签。不用你开口，它会主动指出来。
- **代理边写，你边看页面。** 代理写完代码，就在你眼前的浏览器标签页里测试页面。每一次点击你都看得到，代理还能把它说的东西用方框圈出来。哪里不对，它就改好再检查一遍。
- **先看改了什么，再决定留不留。** 每个 Claude Code 回合开始前，cozzle 都会保存文件；它列出代理此刻正在编辑的文件，你还可以在它的差异上留行评论给代理。
- **一眼看出哪个代理在等你。** 等你回应的标签页在侧边栏里会变成黄色；权限请求以卡片形式出现，不用去翻终端就能回答。
- **一个任务交给几个代理，留下最好的结果。** 每个代理有自己的 git worktree，几次尝试互不干扰。并排比较，合并你满意的那个，其余的关掉。
- **从上次停下的地方继续。** cozzle 重启或更新时终端照常运行。工作区、标签页和浏览器页面都会回来，代理接着之前的会话继续。
- **代码留在你手里。** 没有账号，没有 cozzle 服务器，没有遥测。许可证是 MIT。

## 功能

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>Agent Browser Point</h3>
      <p>智能体直接在页面上说明它指的是什么。它在你正在看的浏览器标签页中画出方框、箭头和标签，你不用猜它说的是哪个按钮。</p>
      <ul>
        <li>适合说明 bug、提出设计意见和进行审查：标记就在元素上，并附有一行说明。</li>
        <li>直接在标记旁回答。智能体可以在那里问“是这个按钮还是那个？”，不需要的标记你可以随手移除。</li>
        <li>标记会随页面滚动，也不会挡住点击。</li>
        <li>重新加载或重启后标记仍在，直到标签页转到其他地址或智能体将其清除。</li>
      </ul>
      <p><a href="docs/wiki/Browser.md#agent-browser-point">更多 →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/browser.gif" width="480" alt="智能体用红框和标签标出超出卡片的按钮，修复后再用绿框标出"></td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>代理并排工作</h3>
      <p>在仓库的右键菜单里，直接让已安装且受支持的任意编程代理或普通终端在自己的 git worktree 和分支中启动。<b>用多个智能体尝试…</b> 把同一个任务同时交给最多四个代理。它们完成后，<b>并排比较</b> 为每次尝试显示一列，包括改动和页面预览，再用 <b>合并此项并关闭其他</b> 留下你选中的那个。</p>
      <ul>
        <li><b>采用此文件</b> 从另一次尝试中只复制一个文件。</li>
        <li><b>合并并关闭 worktree</b> 把分支合并回来并清理；<b>关闭 worktree</b> 则保留分支。含有 <code>.env</code> 等被 Git 忽略的文件的文件夹会移到废纸篓。</li>
        <li>遇到冲突会停下并打开 Git 图。未提交的工作不会不经询问就被丢掉。</li>
        <li>代理也能通过 cozzle CLI 自己创建和合并 worktree。</li>
      </ul>
      <p><a href="docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent">更多 →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/agents.gif" width="480" alt="三个代理在各自的 worktree 中做同一个任务，结果分列比较"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>内置浏览器</h3>
      <p>浏览器标签页使用系统 WebView，代理操作的就是你正在看的那个标签页。它们打开页面、点击、输入、读取控制台和网络，并画出方框、箭头和标签来说明自己指的是什么。登录一次，所有标签页都保持登录，重启后也一样。在搭载 Apple 芯片的 Mac 上，还可以选择下载 Chromium 来打开标签页，其登录状态单独保存。</p>
      <ul>
        <li><b>设计模式</b>：点击一个元素并描述要改什么，代理会收到它的选择器、样式和截图。</li>
        <li>手机、平板、PC 和 TV 的设备尺寸；网站向代理提供页面工具（WebMCP）时也能用上，点击地址栏的 WebMCP 徽标可查看列表。</li>
        <li>网站为代理标记的表单也会成为页面工具：代理填写表单，由你检查后自己提交；只有网站允许的表单才由代理直接提交。网站的页面工具配置有误时，cozzle 会把问题告诉代理，并写到页面控制台。</li>
        <li>已保存的登录信息在 macOS 上存于钥匙串，在 Linux 和 Windows 上存于加密保险库。代理可以在完全匹配的网站上填入，但永远看不到内容；你手动登录或注册后，会出现询问是否保存密码的提示条。</li>
        <li>通行密钥请求只能由你发起，代理不行。在 macOS 上这需要带有 Apple 通行密钥权限的版本，目前的发行版没有。</li>
        <li>当代理需要你登录、输入验证码或完成人机验证时，浏览器标签页的页面上方会显示要做的事和“稍后”“我已完成”按钮，标签页图标会变成手形，并发出带声音的通知。</li>
        <li>需要用其他账号测试的代理会在独立会话（<code>browser open --session qa</code>）中打开网站，Cookie 和存储彼此分开，你自己的登录保持不变。这类标签页会显示 Cookie 图标，侧边栏还会显示<b>独立登录</b>和会话名称。</li>
        <li>登录弹出窗口会显示在打开它的页面上方，并像常见浏览器一样把结果传回页面。窗口顶部始终显示真实地址，代理可以像操作其他标签页一样操作它。</li>
        <li>地址栏可以打开网址和本地文件，并用你选的搜索引擎搜索。下载的文件放在“下载”文件夹。</li>
        <li>只运行你自己安装的扩展（macOS 15.4 或更高版本、Windows）和用户脚本，Web 检查器、缩放、起始页、macOS 上的打印；页面对话框以卡片形式显示在所属标签页里，其他标签页照常可用。</li>
      </ul>
      <p><a href="docs/wiki/Browser.md">更多 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/browser.png" width="480" alt="智能体在终端中工作，并重新加载旁边浏览器标签页中的本地页面"><br><br><img src="assets/screenshots/features/webmcp-badge.png" width="480" alt="点击地址栏的 WebMCP 徽标后，列出页面提供的两个工具：search_flights 和 book_flight"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Git 图</h3>
      <p>Git 图标签页显示提交轨道、分支和标签、作者头像，以及每个提交改动的文件。它在后台 fetch，代理 push 之后也保持最新。常用操作右键即达，可能丢失工作的操作会先询问。</p>
      <ul>
        <li>检出、建分支、打标签、cherry-pick、revert、合并、rebase、reset、squash、丢弃提交、编辑提交信息、比较提交，以及在代码托管平台上打开。</li>
        <li>工具栏提供 fetch、pull、push、发布分支、新建分支和 stash；stash 显示在图上。</li>
        <li>冲突栏提供 <b>采用当前</b>、<b>采用传入</b> 和 <b>两者都采用</b>。答案确定的冲突会自动解决，你解决过一次的冲突下次直接复用。</li>
        <li>当 Git 要覆盖本地 <code>.env</code> 这类被忽略的文件时，cozzle 会先停下来并指出是哪个文件。</li>
        <li>搜索，以及可拖动调整宽度的列；标签页较窄时可横向滚动。</li>
      </ul>
      <p><a href="docs/wiki/Git-Graph.md">更多 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/git-graph.gif" width="480" alt="Git 图标签页，显示分支轨道、一个提交的详情和右键菜单"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>文件编辑器</h3>
      <p>从文件树打开文件，在代理旁边编辑。支持 35 种语言的语法高亮，语言服务器提供补全、跳转到定义、查找引用、重命名和格式化。问题直接显示在行内，<b>用智能体修复</b> 把它交给代理。选中几行后可以 <b>询问智能体</b>；提出的修改以差异形式显示，由你 <b>应用</b> 或 <b>放弃</b>。</p>
      <ul>
        <li>用颜色显示 Git 状态的文件树，可以新建、重命名、移动、复制和删除（移到废纸篓）。</li>
        <li>多光标、列选择、按语法扩大选区、转到文件或符号、后退与前进；与上次提交对比的更改标记可以 <b>还原更改</b>。</li>
        <li>语言服务器还提供悬停卡片和签名卡片、查找实现、带预览的重命名、保存时格式化和工作区符号。提示里的 <b>信任</b>、<b>安装</b> 或 <b>重试</b> 一键即可。</li>
        <li>角落显示问题数量，<code>F8</code> 和 <code>⇧F8</code> 在问题间跳转，快速修复可以从悬停卡片或键盘选择。</li>
        <li>项目有相应配置时，ESLint、Biome 和 Ruff 与语言服务器一起运行，它们的问题和快速修复显示在同一处。</li>
        <li>在受信任的文件夹中，项目有格式化工具配置时，保存时用它格式化文件（Prettier、Biome、Ruff、rustfmt；Go 用 gofmt）。</li>
        <li><b>问题</b>面板按文件列出打开文件的问题；点击即可跳转，<b>用智能体修复</b>交给你的智能体。</li>
        <li>可选的 Vim 按键，以及 Python 和 C、C++、Rust、Swift 的调试器。</li>
        <li>光标所在行是谁、何时、在哪个提交中改的。</li>
        <li>不超过 20 MB 的文件可以编辑，不超过 50 MB 的以只读方式打开；会拖慢输入的场合会关闭长行换行和语言服务器。</li>
        <li>错误用通俗的话说明并给出办法：文件在磁盘上被改动时选 <b>从磁盘重新加载</b> 或 <b>保留我的更改</b>，保存失败时选 <b>重试</b>。未保存的标签页带有标记，关闭前会询问。</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md">更多 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/editor.gif" width="480" alt="文件编辑器在行内显示一个问题，用智能体修复把它发给代理"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>图像和视频</h3>
      <p>不用离开 cozzle 就能查看图像和视频。图像在查看器中打开，可缩放、播放动画，并显示尺寸、颜色、相机、日期和位置等详细信息。</p>
      <ul>
        <li>将指针停在终端中的图像路径上，旁边就会显示图像；按住 ⌘ 点按可在查看器中打开。</li>
        <li>SVG 可在图像与文本之间切换。</li>
        <li>附加到 Claude Code 的图像、它读取的图像以及其 mod 绘制的图像也会显示在终端中。</li>
        <li>视频（MP4、MOV、WebM）也在同一查看器中播放，并显示时长、编解码器、帧率和比特率。可用 <code>cozzle media</code> 修改标题、作者、关键词和日期，或删除位置信息。</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md#view-an-image">更多 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/images.png" width="480" alt="终端里的脚本列出它保存的截图，最后一个文件路径下方显示商店页面的预览，旁边的图像查看器显示一张日落群山的图片及其尺寸、拍摄日期和相机"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>终端、标签页和窗格</h3>
      <p>终端标签页基于 Ghostty 引擎，可以沿用你的 Ghostty 字体和配色。cozzle 重启或更新时终端照常运行，每个标签页按其中运行的内容命名，比如 Claude Code 或 <code>npm run dev</code>。把视图拆成多个窗格，在窗格之间拖动标签页，把几个项目同时作为工作区打开。</p>
      <ul>
        <li>在回滚缓冲区中查找，在 cozzle 浏览器或默认浏览器中打开链接，粘贴图片让代理读取。将文件粘贴或拖放到终端时会输入其路径，粘贴多行前会先询问。</li>
        <li>右键菜单可以复制、粘贴、清屏、拆分，或在同一文件夹打开终端；支持 <code>⌘←</code>、<code>⌥⌫</code> 等 macOS 行编辑键；字体、主题、光标、响铃、滚动和回滚缓冲区都可设置。</li>
        <li>关闭有程序在运行的标签页时会先询问。有程序在运行时退出，可以选择 <b>全部结束并退出</b> 或 <b>在后台继续</b>。</li>
        <li>标签页有四种：终端、浏览器、Git 图和文件编辑器。可以重命名、排序、复制和关闭，图标显示其中运行的内容。两侧边栏都可以调整宽度或隐藏。</li>
        <li><b>子工作区</b>把同一件事的标签页归到侧边栏的一个名字下。点击名字就只看这些标签页，也可以折叠起来，或按它筛选通知。代理打开的标签页会进入它所在终端的分组。</li>
        <li><b>复制标签页 ID</b> 会复制一行可直接粘贴给代理的文字，写明是哪个标签页以及操作它的命令。</li>
        <li>右键点击标签页，可以看到负责它的代理，并跳转到该代理。</li>
        <li>命令面板可以执行任何操作，按住 <code>⌘</code> 会显示快捷键提示。</li>
      </ul>
      <p><a href="docs/wiki/Terminal.md">更多 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/terminal.gif" width="480" alt="终端标签页拆分成多个窗格，一个标签页被拖到新窗格"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>审查代理的改动</h3>
      <p>文件树下方的 <b>AI 正在编辑</b> 列出代理此刻正在编辑的文件，并标明是哪个代理。Claude Code、Gemini CLI、Qwen Code 和 GitHub Copilot CLI 的每个回合开始前，cozzle 会独立于 Git 历史为工作区文件保存一个检查点，所以你能看到某一回合改了什么，也能把文件恢复到之前任意一个回合。在“更改”面板中，可以给改动的行写评论，发给最后编辑该文件的代理。</p>
      <ul>
        <li>按仓库暂存、取消暂存、放弃、提交、修改上次提交、<b>提交并推送</b> 和 <b>提交并同步</b>。</li>
        <li>拉取请求卡片显示检查、审查结论和未解决的评论，一键就能把失败日志或评论发给代理。</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#checkpoints">更多 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/review.gif" width="480" alt="检查点列出某个代理回合改动的文件，并把文件恢复到该处"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>每个代理加载的内容</h3>
      <p>代理面板为在电脑或项目中找到的每个代理显示一个标签页，交代任务之前就能看到它依据什么工作。</p>
      <ul>
        <li>列出指令、规则、技能、子代理、命令、MCP 服务器和钩子，以及它们各自所在的文件。</li>
        <li><b>会话</b> 列出之前的会话，点击即可恢复。</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#agent">更多 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/agent-panel.png" width="480" alt="代理面板为五个代理各显示一个标签页，正在显示 Claude Code 在项目中加载的技能"></td>
  </tr>
</table>

### 还有这些

**代理与提醒**（[详情](docs/wiki/AI-Agents.md)）
- 照常在 cozzle 终端里运行 `claude` 或 `codex`。cozzle 会告诉代理如何使用浏览器、终端和编辑器，无需任何设置。
- 每个代理的标签页显示分支，以及 **工作中**、**等待输入** 或 **已完成** 徽标。标签页显示未读通知数，**待处理** 把所有未回答的请求汇总在通知顶部。
- 权限请求、提问和计划审批以卡片显示，可用 **允许**、**本次会话允许**、**拒绝** 或给出的选项回答，**前往终端** 跳到提问的标签页。批准计划时，你可以选择让 Claude Code 自行继续，或在每次编辑前询问你；按钮上会写明以哪种模式继续。卡片显示请求的全部内容；在 macOS、Linux 和 Windows 上，系统通知里有 **拒绝** 按钮（[详情](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)）。
- 代理的提示尚未出现在终端时，卡片上的按钮不可用，并显示 **请在终端中回答**。提示出现后按钮恢复可用。
- 回合结束、请求和失败都有系统通知，每种通知及其声音都可单独开关（[详情](docs/wiki/Settings.md#general)）。多个标签页恢复同一个 Claude Code 会话时，只有最新的那个会报告。在 macOS 上，通知可按工作区、按标签页分组，或全部归为一组。
- 子代理带着状态列在启动它的标签页下方，点击运行中的 Claude Code 子代理，会转到其代理的终端，可以在那里给它发消息；其他子代理则在负责人旁边显示日志（[详情](docs/wiki/AI-Agents.md#subagents)）。一轮结束后 Claude Code 仍在运行的命令和监视器也会列在这里。代理团队的成员以标签页形式在负责人旁边打开，并列在负责人的标签页下方，点击一次即可关闭所有已完成的成员。
- 转到后台的 Claude Code 会话会连同状态显示在侧边栏。点击即可在标签页中打开，需要你输入时会收到通知（[详情](docs/wiki/AI-Agents.md#see-background-sessions)）。 适用于 macOS 和 Linux。
- 代理可以按 ID 控制任意标签页：输入文字、发送 Ctrl+C 等按键、等待输出、读取编辑器中未保存的文字，以及保存、重新加载或移动标签页。代理要向不是它打开的终端输入之前，由你选择 **允许**、**在此标签页允许** 或 **拒绝**（[详情](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)）。**在此标签页允许** 在 cozzle 重启后仍然有效。
- 代理可以用 `cozzle git` 和 `cozzle pr` 提交、推送和创建拉取请求；每次改动都会先征得你的同意（[详情](docs/wiki/Cozzle-CLI.md)）。
- 智能体在打开新标签页之前，会先接着用自己闲置的标签页。你打开的、正在看的或操作过的标签页不受影响（[详情](docs/wiki/Cozzle-CLI.md#reused-tabs)）。
- 代理可以用 `cozzle settings set` 更改设置。关闭粘贴确认等削弱保护的更改，要等你选择 **允许** 才会生效（[详情](docs/wiki/Cozzle-CLI.md#change-settings)）。
- 代理可以使用你用的功能：Git 操作、文件、拉取请求、断点、语言服务器和已保存的登录信息。删除、发布或安装的操作要等你允许后才执行（[详情](docs/wiki/Cozzle-CLI.md#other-commands)）。
- 状态栏显示每个运行中代理的模型、剩余上下文和套餐额度：5 小时、每周、按模型的每周额度和额外用量。
- 代理工作时电脑不会睡眠。跳过权限确认是一个可选开关，默认关闭。
- 在设置里写一次规则，在 cozzle 中启动的每个代理都会收到。可以对所有工作区设置，也可以只对一个工作区设置。

**拉取请求与议题**（[详情](docs/wiki/GitHub.md)）
- “更改”面板通过你已登录的 `gh` 显示当前分支的拉取请求，提供 **创建 PR** 和 **合并**（就地确认）。
- **议题** 列出未关闭的议题；**开始** 会创建 worktree、打开 `#123` 标签页，并让你的代理处理该议题。超出代理上限的议题排队等待。
- GitLab（gitlab.com 和自托管）通过 `glab`，Gitea 和 Forgejo 通过 `tea`，用法相同，只是没有审查评论和日志。Bitbucket 只有链接。自托管服务器在 `gitHosts` 设置中指定；其他远程按普通 git 处理。

**远程文件夹与容器**
- 在侧边栏拖动工作区即可调整顺序；worktree 会跟随所属仓库一起移动。
- 关闭 worktree 时，如果有提交不在任何分支上，cozzle 会先询问，并可把它们保留到新分支。
- **打开远程文件夹…** 通过系统的 `ssh` 打开 `user@host:/path`。终端和代理在该主机上运行，重启后重新连接；文件、搜索和“更改”面板、文件编辑器和 Git 图也通过同一连接在服务器上工作（[详情](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)）。
- **SSH 登录**（设置 → 终端）保存后，终端和文件标签页无需输入即可登录。点击**测试**可以知道服务器支持 Shell、SFTP 还是两者都支持。文件标签页通过 SFTP 上传和下载：拖入文件、查看进度，并选择遇到同名文件时如何处理。密码和密钥口令只保存在 macOS 钥匙串或加密保管库中，代理使用前需要你批准（[详情](docs/wiki/Security-and-Privacy.md#saved-ssh-logins)）。
- **在容器中新建智能体** 在 `docker` 或 `podman` 中运行 Claude Code 或 Codex，只挂载工作区文件夹：不挂主目录、SSH 密钥或其他仓库，去掉所有 capability，登录状态保存在卷中（[详情](docs/wiki/Agent-Containers.md)）。
- **电脑控制**（macOS，Linux（X11）和 Windows 为实验性，默认关闭）让代理查看并使用备忘录、邮件等其他应用。每个应用都由您确认，状态条会显示代理在做什么，按 `⌃⌥Esc` 即可停止。在 macOS 上，代理还能在应用上做标记并当场提问（[详情](docs/wiki/Computer-Use.md)）。

**搜索**（[详情](docs/wiki/Side-Panels.md#search)）
- 边输入边搜索整个工作区，支持区分大小写、全字匹配、正则表达式以及包含或排除过滤。可以替换一处、一个文件或全部。

**设置、更新与报告**（[详情](docs/wiki/Settings.md)）
- 每项设置都可以保存为对所有项目生效，或保存到团队可共享的项目文件。设置可以搜索，所有快捷键都有列表，macOS 上还有完整的菜单栏。
- 界面提供 8 种语言，跟随系统语言。系统开启“减少动态效果”时，动画会关闭。
- **权限** 显示 cozzle 在 macOS 上可以使用哪些项目；**摄像头** 和 **麦克风** 会先向 macOS 申请，供需要它们的网站使用。
- **立即更新** 下载新版本，校验签名和校验和，然后回到原来的状态重启，终端继续运行（[详情](docs/wiki/Security-and-Privacy.md#update-signatures)）。
- cozzle 在启动后以及每 6 小时检查一次新版本。在 设置 → 通用 中，**自动检查的时间** 把检查固定到一天中的某个小时，关闭 **自动检查更新** 则不再检查。
- cozzle 崩溃或卡住时，会在你的电脑上保存一份报告，不发送任何内容，并在下次启动时提供这个文件，方便你附到议题上（[详情](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)）。

cozzle 发出的每个网络请求都列在[安全与发布验证](#security)中。

## 支持的代理

在 cozzle 终端里运行以下代理时，cozzle 能识别它们；安装和登录需要你自己完成。每个代理都会在标签页上显示名字、带 **工作中** 徽标，工作期间电脑不会睡眠，并且在它通过钩子、通知或终端响铃找你时显示 **等待输入**。下表根据各代理公开的文档，列出 cozzle 还能为它做什么。

| 代理 | 命令 | 工作中 / 等待输入的依据 | 权限请求 | 状态栏 | 重启后 | 是否了解 cozzle 命令 |
|---|---|---|---|---|---|---|
| **Claude Code** | `claude` | 自身状态和钩子 | 卡片：允许、拒绝或选择选项 | 模型、上下文、套餐额度 | 同一会话 | 是 |
| **Codex** | `codex` | 自身状态和它的通知 | 在终端中 | 模型、上下文、额度 | 同一会话 | 是 |
| **Gemini CLI** | `gemini` | 钩子 | 在终端中 | 模型、上下文 | 同一会话 | 需安装设置中的扩展 |
| **Qwen Code** | `qwen` | 自身状态和钩子 | 卡片：允许或拒绝 | 上下文 | 同一会话 | 启动时的简短说明和技能 |
| **GitHub Copilot CLI** | `copilot` | 钩子 | 卡片：允许或拒绝（默认模式） | — | 同一会话 | 启动时提供 cozzle 技能 |
| **OpenCode** | `opencode` | 插件（1.x） | 卡片：允许或拒绝 | 模型、上下文 | 同一会话 | — |
| **Goose** | `goose` | 自身状态和响铃 | 在终端中 | — | 最近的会话 | 启动时的简短说明 |
| **Amp** | `amp` | 输出和响铃 | 在终端中 | — | 最近的会话 | — |
| **Aider** | `aider` | 输出和响铃 | 在终端中 | — | 最近的会话 | — |
| **Cursor CLI** | `cursor-agent` | 输出，开启后还有通知 | 在终端中 | — | 最近的会话 | — |
| **Kiro CLI** | `kiro-cli` | 输出，开启后还有通知 | 在终端中 | — | 最近的会话 | — |
| **Crush** | `crush` | 输出，开启后还有通知 | 在终端中 | — | 最近的会话 | — |

侧边栏中的子代理对 Claude Code、Codex、Gemini CLI、Qwen Code、GitHub Copilot CLI 和 OpenCode 显示。cozzle 只在启动时通过它自己的文件交出钩子，从不修改你的代理配置或仓库。各代理的具体接入方式：[Agent support levels](docs/wiki/AI-Agents.md#agent-support-levels)。

## 面向代理的 cozzle CLI

`cozzle` 是一个在 cozzle 终端内控制应用的命令，可以操作标签页、浏览器、文件、worktree 和通知。在 cozzle 终端里启动 `claude` 或 `codex` 时，代理会自动拿到这个命令和它的指南。例如，`cozzle browser open http://localhost:3000` 会在你看到的浏览器标签页里打开页面。

全部命令见 wiki 的 [cozzle CLI](docs/wiki/Cozzle-CLI.md) 页面。

## 键盘快捷键

| 操作 | macOS |
|---|---|
| 命令面板 | `⇧⌘P` |
| 新建终端 / 浏览器 / Git 图标签页 | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| 用新终端向右 / 向下拆分 | `⌘D` / `⇧⌘D` |
| 下一个 / 上一个标签页 | `⇧⌘]` / `⇧⌘[` |
| 跳到标签页 1–10 / 工作区 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| 文件 / 更改 / 搜索 / 代理 | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| 询问智能体（在编辑器中） | `⇧⌘I` |
| 设置 | `⌘,` |

全部快捷键以及 Linux 和 Windows 上的按键，见 [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md)。

<a id="security"></a>
<a id="enterprise"></a>
## 安全与发布验证

**本地优先。** cozzle 完全在你的机器上运行。没有 cozzle 账号，也没有 cozzle 服务器，它不会上传你的代码、文件、终端输出或提示词。代理发给各自服务商的内容，只在你和这些工具之间；cozzle 既不转发，也不记录。

**没有遥测。** 源码中没有任何分析、使用跟踪或崩溃上报。所有对外请求都列在下面，你可以自行核对。

<a id="network-access"></a>
**完整的网络访问清单。** 除了你（或代理）在浏览器标签页中打开的页面，cozzle 只会发出以下请求：

| 时机 | 请求 | 发送内容 |
|---|---|---|
| Git 图标签页显示提交作者时 | 从 Gravatar（`gravatar.com/avatar/<md5>`）获取头像。`users.noreply.github.com` 地址则从 GitHub（`avatars.githubusercontent.com`、`github.com`）获取。仓库的 `origin` 在 github.com 上时，先用 `GET https://api.github.com/repos/<owner>/<repo>/commits` 查找作者的 GitHub 头像 | Gravatar：只有作者邮箱的 MD5 哈希。GitHub noreply：地址中本就公开的用户 ID 或登录名。GitHub API：仓库名和提交哈希，从不发送邮箱，也不带登录令牌。头像缓存在 `~/.cache/cozzle/avatars-v2`。“无头像”的结果记住一天；网络错误不记住。 |
| 在浏览器地址栏输入的不是网址时 | 用 设置 → 浏览器 → 搜索引擎 中选定的引擎搜索：Google（默认）、Bing、DuckDuckGo、Naver、Daum、Nate、Yahoo! JAPAN、Baidu、Qwant、WEB.DE 或 UOL | 只有你输入的文字。 |
| cozzle 检查新版本时：启动 10 秒后、之后每 6 小时，以及在菜单中选择“检查更新…”时 | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`。之后 **立即更新** 从 `github.com`、`release-assets.githubusercontent.com` 和 `objects.githubusercontent.com` 下载发布的 zip 和 `SHA256SUMS.txt`。在从源码构建的版本中，改为由 **安装** 在可见的终端标签页里运行 `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh`，它从 `raw.githubusercontent.com` 获取脚本，再下载上述发布文件。 | 不发送任何内容。不登录，只带 `User-Agent: cozzle/<version>` 请求头。要停止自动检查，可以关闭 设置 → 通用 →“自动检查更新”，或在 `~/.config/cozzle/settings.json` 中设置 `"updateCheck": false`。工作区设置文件无法开启或关闭它。 要只在固定时间检查，请在 设置 → 通用 →“自动检查的时间”中选择一个时间（`"updateHour": 3`）。 |

**获取 Claude 用量不需要联网。** cozzle 不读取 Claude Code 的登录令牌，也不读取钥匙串，不调用任何用量 API。模型、上下文和套餐额度来自你机器上 Claude Code 自己的状态栏，Codex 用量来自它的会话日志。（[工作原理](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage)）

**CLI 仅限本地，范围受控。** `cozzle` 命令只能在这台电脑上访问应用，并使用一个只有 cozzle 打开的终端才拿得到的随机令牌。其他电脑访问不到，没有令牌的请求会被拒绝。（[详情](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel)）

**有意不支持手机远程控制。** cozzle 没有用来从手机或其他网络操控代理的移动应用、中继服务器或配对功能。这类功能需要一个云中继或开放端口，能向存有你代码和凭据的终端输入内容，所以 cozzle 不做。所有操作都在运行它的那台电脑上完成。

**更新经过签名。** 每个版本的校验和文件都用团队自己的密钥签名，签名或校验和对不上的更新，cozzle 一律拒绝。（[详情](docs/wiki/Security-and-Privacy.md#update-signatures)）

**cozzle 在磁盘上保存什么。** 设置、用于恢复的状态，以及让你保持登录的浏览器 Cookie 和网站数据。cozzle 从不保存 Claude 或 Codex 的令牌或密钥。设置 → 浏览器 → 高级 → 网站数据 → **清除…** 可以删除浏览器数据。（[全部文件](docs/wiki/Security-and-Privacy.md#what-stays-on-disk)）

**cozzle 从不把已保存的密码交给代理。** 在 macOS 上，密码保存在钥匙串中，条目归保存它的应用所有。在 Linux 和 Windows 上，以同一用户身份运行的任何程序都能读取系统的密码存储，所以 cozzle 把登录信息放在自己的保险库里，加密保存，用主密码解锁。代理可以在完全匹配的网站上填入登录信息，但不会拿到密码；通行密钥请求只有你能发起。你允许的扩展或用户脚本可以读取其运行页面上填入的内容，代理请求你添加的也不例外。（[详情](docs/wiki/Browser.md#saved-logins)）

**代理权限由你掌控。** 跳过权限确认默认关闭，只有你能在设置中开启。项目自带的设置文件可以把它关掉，但永远不能打开。（[详情](docs/wiki/AI-Agents.md#skip-permission-prompts)）代理这样运行时，它自己的 shell 本来就能做的文件、Git 和拉取请求操作，cozzle 不再重复询问，并逐条记在通知里。Claude Code 在该模式下仍会提出的请求，大多也由 cozzle 直接允许。含有提问、计划批准，或删除文件的命令的请求，仍会等你答复。能确定只删除工作文件夹内内容的命令除外，允许哪些由你在设置中选择。这类删除不经过废纸篓，未提交的文件无法恢复。设置、已保存的登录信息和浏览器数据仍会询问。（[详情](docs/wiki/AI-Agents.md#skip-cozzles-cards-in-that-mode)）

**代理读到的内容一律当作数据。** 网页、文件、终端输出和其他代理的输出里，可能藏着为操纵代理而写的文字。cozzle 的指南要求代理只听你的指示，遇到来自内容的请求，先问你再行动。（[详情](docs/wiki/Security-and-Privacy.md#content-that-agents-read)）

**代理启动代理有上限。** 一次请求最多启动 4 个代理，每个仓库最多保留 8 个这样产生的 worktree，而且每当有代理启动其他代理，你都会收到通知。任务以数据形式传递，绝不会当作命令执行。（[详情](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task)）

**用智能体修复和询问智能体只在你点击时发送代码。** 一次性回答可以读取文件，但不能运行命令，也不能修改文件；默认 3 分钟后停止，提出的修改只有在你点击 **应用** 后才会生效。（[详情](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent)）

**项目文件无法运行代码。** 仓库自带的设置文件只能改外观和便利性设置，语言服务器只在你信任的文件夹中启动。（[详情](docs/wiki/Security-and-Privacy.md#workspace-settings-file)）

**保守的 Git 操作。** Git 图在 hard reset、强制推送以及每次删除分支或标签之前都会询问。强制推送只用安全的方式，不会覆盖你还没 fetch 的远程提交。（[详情](docs/wiki/Security-and-Privacy.md#git-graph)）

**开源，许可证宽松。** cozzle 是 [MIT 许可证](LICENSE) 下的单一 Rust 代码库，你可以自己阅读、构建和审计。企业可以在内部或商业场景中使用、修改和再分发，无需付费、注册或按席位计数，也永远不必公开自己的代码。唯一的条件是在副本中保留版权和许可声明；软件按原样提供，不附带任何担保。没有任何依赖是仅限 GPL 的。（[详情](docs/wiki/Security-and-Privacy.md#license)）

## cozzle 如何检查

- **每次推送和拉取请求**都会在 macOS、Linux 和 Windows 上构建并测试 cozzle，并运行把警告视为错误的 Clippy。
- **依赖**只来自 crates.io，并用 cargo-deny 对照 RustSec 安全公告数据库和与 MIT 相容的许可证白名单检查。Dependabot 每周提出更新。
- **静态分析**使用 CodeQL，OpenSSF Scorecard 每周为仓库的安全实践打分（见上方徽章）。
- **属性测试和模糊测试**向读取外部数据的解析器（Git 输出、服务器响应、远程 URL、代码片段）输入随机数据，在发布前找出畸形输入导致的崩溃。模糊测试在每个提交到 `main` 的拉取请求上运行，另外每周运行一次。
- **发布**由发布工作流产出，附带签名的校验和、Sigstore 签名、SLSA Build Level 3 来源证明和 CycloneDX SBOM。

详情：[Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md)。

## 面向组织

- **由 IT 团队固定的设置。** 通过 MDM 下发的 macOS 配置描述文件、Windows 注册表项或 Linux 文件，可以关闭跳过权限确认、扩展、用户脚本、已保存的登录、更新检查、用智能体修复 / 询问智能体、远程文件夹和设计模式，让 **代理使用存储的登录信息前询问** 保持开启，并限定 cozzle 配合哪些代理、一次最多启动几个。还可以禁止代理向其他标签页输入，让代理只在容器中运行或关闭代理容器，并指定自动检查更新的时间。这些设置行会显示 **由你的组织管理**，用户无法更改。
- **可验证的下载。** 每个发布文件都带有 GitHub 构建来源证明（`gh attestation verify <file> -R teamBuzzle/cozzle`）和签名的校验和，因此即使还没有平台代码签名，安全团队也能批准使用 cozzle（[详情](docs/wiki/Security-and-Privacy.md#update-signatures)）。
- **本地审计日志。** 代理的每个操作（命令、打开的页面、权限回答、登录填充、worktree 合并）记一行，写入只留在本机的文件。密码和输入的文字从不写入。可以用策略强制开启并指定写入位置。
- **在公司代理服务器后面也能用。** 终端保留你的代理服务器和证书设置，cozzle 自己的更新检查遵循系统的代理服务器设置。

设置方法和示例文件：[For organizations](docs/wiki/For-Organizations.md)。用于安全问卷：[Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md)。

## 从源码构建

需要较新的稳定版 Rust 工具链（edition 2024）。

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # 生成 target/release/cozzle 和 target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # 把文件夹作为工作区打开；不带参数则恢复上次会话
```

在 macOS 上，`scripts/bundle-dev.sh release` 会构建并打开开发用的 `cozzle.app`。所需环境和详细说明：[Getting started](docs/wiki/Getting-Started.md#build-from-source)。

## 平台支持

- **macOS** 是主要平台，团队在上面开发，每天都在用。
- **Linux**（x86_64、aarch64）**和 Windows**（x86_64）同样是一等支持：每次推送到 `main`、每个拉取请求以及每周，CI 都会构建和测试它们。终端、代理、Git、文件、浏览器、**立即更新**（就地替换并校验签名）、防止睡眠、通知和已保存的登录，用起来和 macOS 一样。
- **仅限 macOS 和 Windows：** 浏览器扩展。**仅限 macOS：** 菜单栏，以及打开扩展的工具栏弹出窗口。在 Windows 上，终端要在重启后继续运行，需要 Windows 10 1803 或更高版本。
- 代理集成需要 zsh、bash 或 sh。界面提供英语、韩语、日语、简体中文、西班牙语、葡萄牙语（巴西）、德语和法语，在 设置 → 通用 → 语言 中选择。

完整表格：[Platform support](docs/wiki/Platform-Support.md)。

## 贡献与反馈

cozzle 由 Buzzle 团队开发，欢迎任何人提交拉取请求。较大的改动请先开议题商定方案，再按[拉取请求步骤](CONTRIBUTING.md#pull-requests)提交。你也可以[提交议题](https://github.com/teamBuzzle/cozzle/issues/new/choose)，报告错误、提出功能需求或提问，用什么语言都可以。使用指南在 [wiki](https://github.com/teamBuzzle/cozzle/wiki)。

cozzle 运行在你的终端、浏览器会话和凭据旁边，所以外部拉取请求的每一行都由团队成员审查，也只有团队成员能合并。这样每个改动在发布前都经过检查，隐私承诺也始终可以核实；同时 MIT 许可证仍然允许你审计、fork 和修改一切。[了解更多](CONTRIBUTING.md#why-cozzle-works-this-way)。

Buzzle 团队自 2022 年 2 月起持续开发和运营 Buzzle，cozzle 就是团队每天做这件事时用的工具。正因为团队自己离不开它，它会一直得到维护：频繁发布签名版本，每周检查依赖和上游变化，许可证也让你的组织随时可以自行构建并签名一份副本。[详情](SECURITY.md#who-maintains-cozzle-and-for-how-long)。

安全漏洞请通过[安全公告](https://github.com/teamBuzzle/cozzle/security/advisories/new)私下报告，不要提交公开议题。另见 [SECURITY.md](SECURITY.md) 和 [CONTRIBUTING.md](CONTRIBUTING.md)。

项目文档：[治理](GOVERNANCE.md)、[行为准则](CODE_OF_CONDUCT.md)、[路线图](ROADMAP.md)、[架构](docs/ARCHITECTURE.md)、[保障案例](docs/ASSURANCE_CASE.md)。

## 许可证

MIT。见 [LICENSE](LICENSE)。cozzle 所含开源软件的许可证在下载文件中的 `THIRD-PARTY-NOTICES.txt` 里。

Claude Code、Codex 等产品名称是其各自所有者的商标。cozzle 与这些所有者没有关联。
