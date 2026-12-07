[English](README.md) | [한국어](README.ko.md) | **日本語** | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="cozzle アイコン"></p>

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

cozzle はエージェント開発環境（ADE: Agentic Development Environment）です。ひとつのネイティブウィンドウの中で、あなたとコーディングエージェント（Claude Code、Codex）がターミナル・ブラウザ・Git 履歴・ファイルを共有します。チーム Buzzle が Rust と [gpui](https://www.gpui.rs/) で開発しています。

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="エージェントがページ上のはみ出したボタンを示し、直して確かめる様子、複数のエージェントの状態が並んで見える様子、権限リクエストをカードで許可する様子"></p>

## 特長

- **エージェントはあなたが見ているブラウザを使います。** Claude Code と Codex は、目の前のブラウザタブでページを開き、クリックし、フォームに入力し、コンソールとネットワークを読み、ページ上にボックスやラベルを描きます。
- **同じ作業を複数のエージェントに任せて比べます。** エージェントはそれぞれ自分の git worktree で作業します。**複数のエージェントで試す…** で同じ作業を始め、**並べて比較** で結果を列に並べ、**これをマージして他を閉じる** でいちばん良いものを残します。
- **複数のエージェントを並行して動かすために。** 画面をペインに分割できます。あなたの応答を待つエージェントのタブには黄色の点が付き、タブには未読数が表示され、通知の一番上に **確認待ち** がまとまります。
- **ターミナルを探さずに権限確認に答えられます。** Claude Code の権限リクエストや質問、Qwen Code・GitHub Copilot CLI・OpenCode の権限リクエストはカードで表示されます。**許可**、**拒否** や選択肢をクリックするか、**ターミナルへ移動** でそのタブに移るか、システム通知のボタンで答えます。
- **エディタからコードをエージェントに渡せます。** 問題に対する **エージェントで修正** と、選択範囲に対する **エージェントに質問** は、クリックしたときだけコードを送ります。提案された変更は、あなたが承認したときだけ適用されます。
- **セッションが戻ります。** cozzle を開き直すと、ワークスペース・タブ・ペイン・ブラウザの URL が戻り、エージェントは続きから再開します。**バックグラウンドで続ける** で終了すれば、ターミナルは動き続けます。
- **ステータスバーにプランの利用枠とコンテキスト。** 実行中のエージェントごとに 5 時間・週間の利用枠と残りコンテキストを表示します。Claude Code のステータスラインからローカルに読み取ります。
- **ネイティブ、ローカルファースト、MIT。** Rust + gpui、Ghostty ターミナルエンジン、OS の Web ビュー。アカウントも cozzle のサーバーもテレメトリもありません。

<table>
  <tr>
    <td><img src="assets/screenshots/main-window.png" alt="ターミナル・ファイルツリー・ステータスバー"></td>
    <td><img src="assets/screenshots/graph-tab.png" alt="Git グラフタブ"></td>
  </tr>
</table>

## インストール

macOS(Apple シリコン、Intel)。ターミナルで実行します(推奨):

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

最新リリースをダウンロードし、`SHA256SUMS.txt` で確認してから `cozzle.app` を `/Applications`(または `~/Applications`)に入れます。新しいバージョンが出ると cozzle が **今すぐアップデート**(지금 업데이트)を表示し、同じ方法で自分を更新します。

Homebrew の場合:
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

[リリース](https://github.com/teamBuzzle/cozzle/releases)から `.dmg` をダウンロードしてもかまいません。Apple Developer ID で署名していないため初回起動は macOS に止められ、macOS 15 以降は右クリック → 開く でも開けません。上のインストールコマンドはダウンロードの隔離属性を消すので、この手順は要りません。`.dmg` を使う場合は、一度 cozzle を開こうとしてから システム設定 → プライバシーとセキュリティ で **このまま開く** をクリックするか、`xattr -dr com.apple.quarantine /Applications/cozzle.app` を実行してください。

Linux（x86_64・aarch64。Ubuntu 24.04 などの glibc 2.39 以降と WebKitGTK 4.1 が必要）: 同じコマンドで `cozzle` と `cozzle-cli` を `~/.local/bin` に、メニュー項目を `~/.local/share/applications` に入れます。更新するにはもう一度実行します。更新カードの **今すぐアップデート** でも両方のファイルをその場で置き換えます。

Windows（x86_64）: [Releases](https://github.com/teamBuzzle/cozzle/releases) から `cozzle-<バージョン>-windows-x86_64.zip` をダウンロードして展開し、`cozzle.exe` を実行します。コード署名がないため、初回起動時に SmartScreen が警告することがあります（詳細情報 → 実行）。

## 機能

すべての機能を 1 行ずつ挙げています。コマンド、オプション、設定名は [wiki](docs/wiki/Home.md) にあります。

**ワークスペース、タブ、ペイン** （[詳細](docs/wiki/Workspaces-and-Tabs.md)）
- 複数のプロジェクトフォルダをワークスペースとして開けます。タブはワークスペースごとに持ちます。
- **リモートフォルダを開く…** で `user@host:/パス` をシステムの `ssh` で開けます。ターミナルとエージェントはそのホストで動き、再起動後も再接続します。ファイル・検索・ソース管理のパネルとエディタも同じ接続でサーバー上のファイルと Git を扱います（[詳細](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)）。
- **リモートフォルダを開く…** で `user@host:/パス` をシステムの `ssh` で開けます。ターミナルとエージェントはそのホストで動き、再起動後も再接続します(ファイルと Git のパネルはローカルフォルダのみ)（[詳細](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)）。
- **コンテナで新しいエージェント** は Claude Code や Codex を、ワークスペースフォルダだけが見える `docker`・`podman` コンテナで動かします。ホームフォルダ、SSH 鍵、ほかのリポジトリは見えず、すべての capability を外し、ログインはボリュームに残ります（[詳細](docs/wiki/Agent-Containers.md)）。
- タブは 4 種類: ターミナル、ブラウザ、Git グラフ、ファイルエディタ。
- 画面をペインに分割でき、ペインごとにタブバーがあります。タブをペインの端にドラッグするとそこで分割され、境界をドラッグするとサイズが変わります。
- タブの名前変更、並べ替え、複製、クローズ。タブのアイコンは中のプログラムやページを表します。
- タブの右クリックメニューやコマンドパレットの **タブIDをコピー** で、エージェントが使う番号をコピーできます。「タブ7を操作して」と伝えられます。タブのツールチップにも表示されます。
- コマンドパレットから、どの操作も名前で実行できます。
- `⌘` を数秒押し続けると、ボタンやタブにショートカットが表示されます。
- 左のサイドバーと右のパネルは、幅を変えたり隠したりできます。
- セッション復元: cozzle を開き直すと、ワークスペース、タブ、ペイン、ブラウザの URL、開いていたファイルが戻ります。
- システムの「視差効果を減らす」がオンのときは、アニメーションを止めます。

**エージェントを並行して** （[詳細](docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent)）
- エージェントごとに git worktree をひとつ: リポジトリの右クリックメニューから、Claude Code・Codex・ターミナルを専用の worktree とブランチで起動します。
- worktree はリポジトリの下にワークスペースとして開き、ブランチと未コミットの変更数を表示します。
- **マージしてworktreeを閉じる** はブランチをリポジトリに取り込んで後片付けをします。**worktreeを閉じる** はブランチを残します。
- **複数のエージェントで試す…** は、同じ作業を最大 4 つのエージェントに、それぞれの worktree で任せます。
- **並べて比較** は、試行ごとに 1 列ずつ、変更内容とページのプレビューを表示します。
- **このファイルを取り込む** は、別の試行からファイルを 1 つだけコピーします。
- **これをマージして他を閉じる** は、選んだ試行だけを残します。
- 強制的な操作はしません。コンフリクトが起きたら止まって Git グラフを開き、未コミットの作業を確認なしに捨てることはありません。
- エージェント自身も cozzle CLI で worktree を作成・マージできます。

**GitHub, GitLab, Gitea, Forgejo, Bitbucket** （[詳細](docs/wiki/GitHub.md)）
- Git パネルが、ログイン済みの `gh` を使ってブランチのプルリクエストとチェック、レビュー結果、未解決コメントを表示します。**PRを作成**、その場で確認する **マージ**、失敗したチェックのログやレビューコメントをワンクリックでエージェントに送れます。
- **Issue** にリポジトリのオープンな Issue が並び、**開始** で worktree を作り `#123` タブを開いてその Issue でエージェントを起動します。エージェントの上限を超えた分は待ち行列で待ちます。
- GitLab（gitlab.com とセルフホスト）ではログイン済みの `glab`、Gitea と Forgejo では `tea` で（レビューコメントとログを除き）同じことができます。Bitbucket はリンクのみです。セルフホストのサーバーは名前か `gitHosts` 設定で判別し、それ以外のサーバーは通常の git として扱います。

**エージェントと通知** （[詳細](docs/wiki/AI-Agents.md)）
- cozzle のターミナルでいつもどおり `claude` や `codex` を実行すると、ブラウザ・ターミナル・エディタの使い方を cozzle がエージェントに伝えます。設定は要りません。
- エージェントのタブ行に、ブランチと状態（点滅する **作業中**、**入力待ち**、**完了**）が表示されます。
- ターンの完了、権限リクエスト、エージェントからのメッセージを、アプリ内とシステム通知で知らせます。通知をクリックするとそのタブに移動します。
- システム通知は種類ごと（**入力が必要なとき**、**ターン完了**、**失敗**）にオフにでき、**サウンド** もオフにできます（[詳細](docs/wiki/Settings.md#general)）。
- 複数のタブが同じ Claude Code セッションを再開したときは、最後に起動したタブだけがその状態と通知を受け取ります（[詳細](docs/wiki/AI-Agents.md#subagents)）。
- タブごとに未読数が表示され、通知の一番上の **確認待ち** に未回答のリクエストがすべて集まります。
- 権限カード: 権限、質問、プランの承認に **許可**、**セッション中は許可**、**拒否** や選択肢の行で答えます（複数選択の質問はチェックして **送信**）。**ターミナルへ移動** で尋ねたタブを開き、**×** でカードを閉じます。どこかで答えるとカードは消えます。macOS と Linux ではシステム通知にもボタンがあります（[詳細](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)）。
- サブエージェントは、起動元のタブの下に状態（**実行中**、**入力待ち**、**完了**、**失敗**、**キャンセル**、**不明**）付きで一覧表示されます。クリックすると、読み取り専用のライブログが隣に開きます（[詳細](docs/wiki/AI-Agents.md#subagents)）。
- エージェントチームのメンバーは、リードの隣にターミナルタブとして開きます。
- エージェントはIDでどのタブも操作できます: ターミナルへの入力、Ctrl+C などのキー送信、出力の待機、エディタの未保存テキストの読み取り、保存・再読み込み・タブの移動。自分が作っていないターミナルタブに入力する前は、カードで確認します: **許可**、**このタブで許可**、**拒否**（[詳細](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)）。
- ステータスバーに、実行中の各エージェントのモデル、残りコンテキスト、プランの利用枠（5 時間、週間、モデル別の週間、追加利用分）を表示します。
- エージェントパネルは、Claude Code と Codex がそのワークスペースで読み込むもの（ルール、スキル、サブエージェント、コマンド、MCP サーバー、フック）を表示します。
- セッション一覧に最近のセッションが並び、**このセッションを再開** で続きから始められます。
- 再起動後、実行中だったエージェントは同じタブでセッションを再開します。
- スリープ防止: エージェントの作業中はコンピュータがスリープしません。
- 権限確認のスキップ: 必要なときだけ使うスイッチで、デフォルトはオフです。
- ほかのターミナルエージェント: Gemini CLI、Qwen Code、GitHub Copilot CLI、OpenCode は cozzle が起動時に渡すフックで作業中・入力待ち・完了を知らせ、Gemini CLI、Qwen Code、OpenCode はモデルとコンテキストもステータスバーに表示します。Goose、Amp、Aider、Cursor CLI、Kiro CLI、Crush はタブ名、出力による作業中、エージェント自身の通知・ベルによる入力待ちに対応します。文書化されていればどれもセッション復元に対応し、Qwen Code、GitHub Copilot CLI（既定のモード）、OpenCode の権限リクエストは **許可**・**拒否** のカードに出て各自のフックで答え、Gemini CLI、Codex などはターミナルで答えます（**ターミナルへ移動**）（[詳細](docs/wiki/AI-Agents.md#agent-support-levels)）。

**ターミナル** （[詳細](docs/wiki/Terminal.md)）
- ターミナルタブは Ghostty ターミナルエンジンで動き、お使いの Ghostty のフォントと配色を使えます。
- cozzle が再起動したりアップデートしたりしても、ターミナルは動き続けます。
- 何かが動いている間に終了するときは、**すべて終了して閉じる** か **バックグラウンドで続ける** を選びます。
- タブ名は、中で動いているプログラム（Claude Code、`npm run dev` など）に合わせて付きます。
- スクロールバックを含めて、ターミナル内のテキストを検索できます。
- リンクをクリックすると、cozzle のブラウザや既定のブラウザで開くか、コピーできます。
- 画像を貼り付けると Claude Code や Codex が読み取ります。ファイルはパスとして貼り付けられ、複数行の貼り付けは先に確認します。
- 右クリックメニュー: コピー、貼り付け、クリア、分割、同じフォルダで新しいターミナル。
- フォント、サイズ、カラーテーマ、カーソル、ベル、スクロール速度、スクロールバックの設定（[詳細](docs/wiki/Settings.md#terminal)）。
- `⌘←` や `⌥⌫` など、macOS の行編集キーが他のアプリと同じように使えます。
- プログラムが動いているタブを閉じるときは、先に確認します。

**ブラウザ** （[詳細](docs/wiki/Browser.md)）
- ブラウザタブは OS の Web ビューを使います。一度サインインすれば、すべてのタブで、再起動後もサインインしたままです。
- アドレスバーは Web アドレスとローカルファイルを開き、選んだ検索エンジンで検索します。
- デバイスプリセット: フィット、モバイル、タブレット、PC、TV の各サイズ。狭いペインでは列を横にスクロールします。
- エージェントは、あなたが見ているタブでクリックや入力を行い、ページ・コンソール・ネットワークを読みます。
- エージェントは、ページ上にボックス、ハイライト、矢印、ラベルを描いて、何を指しているかを示します。
- ページツール（WebMCP）: サイトが AI エージェント向けのツールを提供していれば、エージェントはページを操作する代わりにそれを使います。
- デザインモード（macOS）: ページの要素をクリックして変えたい内容を書くと、エージェントにその要素のセレクタ・スタイル・スクリーンショットが届きます（[詳細](docs/wiki/Browser.md#design-mode)）。
- ページのダイアログ（alert、confirm、prompt）はそのタブ内のカードで表示されるので、他のタブは使い続けられます（macOS）。
- ダウンロードしたファイルは「ダウンロード」フォルダに保存されます。
- 保存したログイン（macOS）: パスワードはキーチェーンに保管され、エージェントは中身を見ることなく、完全に一致するサイトでだけ入力できます。デフォルトでは使う前に cozzle が確認します。手でサインインすると、パスワードを保存・更新するかを尋ねるバーが出ます（[詳細](docs/wiki/Browser.md#saved-logins)）。
- パスキーはあなただけのものです。パスキーのリクエストを始められるのはあなただけで、エージェントにはできません（macOS では Apple のパスキー権限を持つビルドが必要で、現在のリリースにはありません）。
- 機能拡張（macOS 15.4 以降）とユーザースクリプトは、あなたがインストールしたものだけが動きます。
- Web インスペクタ、ズーム、新しいタブの開始ページ、macOS での印刷。

**Git** （[詳細](docs/wiki/Git-Graph.md)）
- Git グラフタブ: コミットのレーン、ブランチとタグのラベル、作者のアバター、検索、変更ファイル付きのコミット詳細、ドラッグで幅を変えられる列(狭いタブでは表とツールバーが横にスクロール)。
- グラフはバックグラウンドで fetch して、常に最新の状態を保ちます。
- ツールバー: fetch、pull、push、ブランチの公開、ブランチ作成、stash。
- 右クリックメニューからのグラフ操作: チェックアウト、ブランチとタグの作成、cherry-pick、revert、マージ、rebase、reset、squash、コミットの削除、メッセージの編集、コミットの比較、コードホスト（GitHub、GitLab、Bitbucket、Gitea、Forgejo）で開く。
- stash はグラフ上に表示され、適用、pop、内容の表示、ブランチ作成、削除ができます。
- コンフリクトバー: 進行中の操作とコンフリクトしたファイルを表示し、ファイル単位またはコンフリクト単位で **現在側を採用**、**取り込む側を採用**、**両方を採用** を選べます。
- 答えが明らかなコンフリクトは自動で解決し、一度行った解決は次回も使われます。
- 作業を失う可能性がある操作（hard reset、強制プッシュ、ブランチやタグの削除）は、先に確認します。
- ソース管理パネル: リポジトリごとの変更の確認、ステージ、ステージ解除、破棄、コミット、**コミットしてプッシュ**、**コミットして同期**、直前のコミットの修正、ブランチの切り替え、stash。
- そのパネルで変更の行にコメントを付け、**送信**でそのファイルを最後に編集したエージェントにまとめて送れます（[詳細](docs/wiki/Side-Panels.md#source-control)）。

**ファイルとエディタ** （[詳細](docs/wiki/File-Editor.md)）
- Git の状態が色でわかるファイルツリー。右クリックメニューで作成、名前変更、移動、コピー、削除（ゴミ箱へ）ができます。
- ツリーの下の **AI が編集中** に、エージェントが編集中または編集したばかりのファイルが、エージェント名とともに並びます。
- エディタタブは、TypeScript、Python、Go、Rust、Java、Swift、C/C++、Dart、Vue、Dockerfile など 35 言語のシンタックスハイライトに対応しています。
- オプションの Vim キー: ノーマル・挿入・ビジュアルモード、移動やテキストオブジェクトと組み合わせる演算子、回数、`.` での繰り返し、レジスタ、`:w`/`:q`([詳細](docs/wiki/File-Editor.md#vim-keys))。
- ツリーの下の **チェックポイント**: エージェントのターンごとにファイルを Git 履歴とは別に保存し、その後の変更を見たり、その時点にファイルを戻したりできます。
- 編集: 複数カーソルと矩形選択、構文単位の選択拡大、ファイルへ移動、シンボルへ移動、戻る・進む、前回のコミットとの差分バーと**変更を元に戻す**。
- 言語サーバ: 補完、型とドキュメントのホバーカードとシグネチャカード、定義へ移動、参照と実装の検索、プレビュー付きの複数ファイルにまたがる名前変更、フォーマット(保存時にも)、ワークスペースのシンボル。すべて右クリックメニューとコマンドパレットにあります。
- 大きな作業はエディタの隣のエージェントに任せます: **エージェントに質問**、**エージェントで修正**、またはターミナルの Claude Code・Codex。
- Python(debugpy)と C・C++・Rust・Swift(lldb-dap)のデバッガ: 条件付きブレークポイント、ステップ実行、コールスタック、変数、ウォッチ式、デバッグコンソール([詳細](docs/wiki/File-Editor.md#debugger))。
- 大きなファイル: 20 MB まで編集でき、50 MB まで読み取り専用で開きます。入力が遅くならないよう、大きなファイルでは折り返しと言語サーバーをオフにします（[詳細](docs/wiki/File-Editor.md)）。
- 問題は行内に表示されます。重大度ごとに色分けされ、行末にメッセージが出ます。
- 隅に問題の件数が表示され、`F8` と `⇧F8` で次・前の問題に移動します。
- 問題のホバーカードやキーボードから、クイック修正を選べます。
- **エージェントで修正** は、問題を Claude Code や Codex に渡します。
- **エージェントに質問** は、選択した行について質問します。提案された変更は差分で表示され、**適用** か **破棄** を選びます。
- 単発の回答はデフォルトで 3 分たつと止まります。この時間は設定で変えられます（[詳細](docs/wiki/File-Editor.md#fix-with-agent-and-ask-agent)）。
- カーソル行のコミット情報: 誰が、いつ、どのコミットで変更したかを表示し、ホバーすると詳細が出ます。
- ファイルのエラーは、わかりやすい言葉と対処ボタンで示します。ディスク上でファイルが変わったら **ディスクから再読み込み** か **自分の変更を残す**、保存に失敗したら **再試行**。
- 言語サーバの案内はワンクリックで対応できます: フォルダを **信頼**、足りないサーバを **インストール**、止まったサーバを **再試行**。
- 未保存の変更があるタブには印が付き、閉じるときは先に確認します。

**検索** （[詳細](docs/wiki/Side-Panels.md#search)）
- 入力するそばからワークスペース全体を検索します。大文字と小文字の区別、単語単位、正規表現を選べます。
- 含めるファイルと除外するファイルで検索範囲を絞れます。
- 1 件だけ、1 ファイルだけ、またはすべてを置換できます。

**設定とアップデート** （[詳細](docs/wiki/Settings.md)）
- 設定は画面上部で **全体に保存** か **プロジェクトに保存**（チームで共有できるファイル）を選んで保存します。
- 設定を名前で検索できます。
- インターフェースは 8 言語に対応し、デフォルトではシステムの言語に従います。
- **権限** で、macOS で cozzle が使えるものを確認できます。**カメラ** と **マイク** は、必要とするウェブサイトのために先に macOS へアクセスを求めます（[詳細](docs/wiki/Settings.md)）。
- **今すぐアップデート** は、新しいバージョンをダウンロードして署名とチェックサムを検証し、ターミナルを動かしたまま元の場所で再起動します（[詳細](docs/wiki/Security-and-Privacy.md#update-signatures)）。
- すべてのショートカットの一覧と、macOS ではフルのメニューバーがあります。
- cozzle が異常終了したりウィンドウが応答しなくなったりすると、レポートをこのコンピュータにだけ保存し（送信はしません）、次の起動時に知らせます。クリックでファイルを表示し、Issue に添付できます（[詳細](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)）。

**プライバシー**: すべてがあなたのマシン上で動き、テレメトリはありません。cozzle が行うネットワークリクエストはすべて[企業が cozzle を安心して使える理由](#enterprise)に記載しています。

## エージェント向け cozzle CLI

`cozzle` は、cozzle のターミナルの中からアプリを操作するコマンドです。タブ、ブラウザ、ファイル、worktree、通知を扱えます。cozzle のターミナルで `claude` や `codex` を起動すると、エージェントはこのコマンドとガイドを自動的に受け取るので、設定は要りません。たとえば `cozzle browser open http://localhost:3000` は、あなたが見ているブラウザタブでページを開きます。

すべてのコマンドは wiki の [cozzle CLI](docs/wiki/Cozzle-CLI.md) ページにあります。

## キーボードショートカット

| 操作 | macOS |
|---|---|
| コマンドパレット | `⇧⌘P` |
| 新しいターミナル / ブラウザ / Git グラフタブ | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| 新しいターミナルで右 / 下に分割 | `⌘D` / `⇧⌘D` |
| 次 / 前のタブ | `⇧⌘]` / `⇧⌘[` |
| タブ 1–10 / ワークスペース 1–10 へ移動 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| ファイル / ソース管理 / 検索 / エージェント | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| エージェントに質問（エディタ内） | `⇧⌘I` |
| 設定 | `⌘,` |

すべてのショートカットと、Linux・Windows でのキーは、wiki の [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md) にあります。

<a id="enterprise"></a>
## 企業が cozzle を安心して使える理由

**ローカルファースト。** cozzle はすべてあなたのマシン上で動きます。cozzle のアカウントもサーバーもなく、コード・ファイル・ターミナル出力・プロンプトをどこにもアップロードしません。エージェントが自分のプロバイダに送る内容はあなたとそのツールの間のことで、cozzle はそれを中継も記録もしません。

**テレメトリなし。** cozzle のソースには分析・利用状況の追跡・クラッシュレポートのコードはありません。外部へのリクエストはすべて以下に記載しているので、ご自身で確認できます。

<a id="network-access"></a>
**ネットワークアクセスの全一覧。** あなた（またはエージェント）がブラウザタブで開くページ以外に、cozzle が行うリクエストはこれだけです。

| いつ | リクエスト | 送信する内容 |
|---|---|---|
| Git グラフタブがコミット作成者を表示するとき | Gravatar（`gravatar.com/avatar/<md5>`）のアバター画像。`users.noreply.github.com` のアドレスは GitHub（`avatars.githubusercontent.com`、`github.com`）。リポジトリの `origin` が github.com のときは、まず `GET https://api.github.com/repos/<owner>/<repo>/commits` で作成者の GitHub アバターを探します | Gravatar：作成者メールアドレスの MD5 ハッシュのみ。GitHub noreply：アドレスにすでに公開されているユーザー ID またはログイン名。GitHub API：リポジトリ名とコミットハッシュ。メールアドレスとサインイントークンは送りません。画像は `~/.cache/cozzle/avatars-v2` にキャッシュします。「画像なし」の応答は 1 日覚えておき、ネットワークエラーは覚えません。 |
| ブラウザのアドレスバーに URL ではない文字列を入力したとき | 設定 → ブラウザ → 検索エンジン で選んだ先で検索: Google（既定）、Bing、DuckDuckGo、Naver、Daum、Nate、Yahoo! JAPAN、Baidu、Qwant、WEB.DE、UOL | 入力した文字列だけ |
| cozzle が新しいバージョンを確認するとき。起動の 10 秒後、その後 6 時間ごと、メニューの「업데이트 확인…」（アップデートを確認）を選んだとき | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`。「今すぐアップデート」を押すと、`github.com`、`release-assets.githubusercontent.com`、`objects.githubusercontent.com` からリリースの zip と `SHA256SUMS.txt` をダウンロードします。ソースからビルドしたアプリでは、**インストール** を押すと表示中のターミナルタブで `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` を実行し、`raw.githubusercontent.com` からスクリプトを、続いて上記のリリースファイルを取得します. | 何も送りません。認証情報はなく、`User-Agent: cozzle/<version>` ヘッダーだけが付きます。自動確認は 設定 → 一般 →「업데이트 자동 확인」（アップデートを自動確認）をオフにするか、`~/.config/cozzle/settings.json` に `"updateCheck": false` と書くと止まります。ワークスペースの設定ファイルではオン・オフできません。 |

**Claude の利用状況はネットワークを使わずに取得します。** cozzle は Claude Code のログイントークンもキーチェーンも読まず、利用状況の API も呼びません。モデル、コンテキスト、プランの利用枠は、あなたのマシン上で Claude Code 自身のステータスラインから受け取り、Codex の利用状況はセッションログから読みます。（[しくみ](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage)）

**CLI はローカル限定で範囲も限定的。** `cozzle` コマンドはこのコンピュータの中でだけアプリに届き、cozzle が開いたターミナルだけが受け取るランダムなトークンを使います。他のコンピュータからは届かず、トークンのないリクエストは拒否されます。（[詳細](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel)）

**スマートフォンからの遠隔操作は意図的に入れていません。** cozzle には、スマートフォンや別のネットワークからエージェントを操作するモバイルアプリ、中継サーバー、端末ペアリング機能がありません。こうした機能は、コードや認証情報を持つターミナルに入力できるクラウド中継や開いたポートを意味するため、企業での利用を考えて省いています。操作はすべて cozzle が動いているコンピューターで行います。

**アップデートは署名済み。** リリースごとにチェックサムファイルをチーム独自の鍵で署名し、署名やチェックサムが合わないアップデートはインストールしません。([詳しく](docs/wiki/Security-and-Privacy.md#update-signatures))

**cozzle がディスクに残すもの。** 設定、復元用の状態、そしてサインインを保つためのブラウザの Cookie とサイトデータです。Claude や Codex のトークンや鍵は保存しません。設定 → ブラウザ → 詳細 → サイトデータ → **消去…** でブラウザのデータを削除できます。（[すべてのファイル](docs/wiki/Security-and-Privacy.md#what-stays-on-disk)）

**エージェントは保存したパスワードを見られず、ログインの保存は macOS だけです。** パスワードは macOS のキーチェーンに保管され、キーチェーンの項目は保存したアプリに結び付けられます。Linux と Windows のパスワード保管庫は、同じユーザーで動くアプリなら読めてしまうため、cozzle はそこにログインを保存しません。エージェントは完全に一致するサイトで入力できるだけで中身は読めず、パスキーのリクエストを始められるのはあなただけです。（[詳細](docs/wiki/Browser.md#saved-logins)）

**エージェントの権限はあなたが決める。** 権限確認のスキップはデフォルトでオフで、オンにできるのは設定を開いたあなただけです。プロジェクトに付いてくる設定ファイルは、これをオフにはできてもオンにはできません。（[詳細](docs/wiki/AI-Agents.md#skip-permission-prompts)）

**エージェントが読んだ内容はデータとして扱います。** Web ページ、ファイル、ターミナルの出力、他のエージェントの出力には、エージェントを操ろうとする文章が含まれることがあります。cozzle のガイドは、指示はあなたからだけ受け取り、読んだ内容に由来する依頼は実行前に確認するよう、エージェントに伝えます。（[詳細](docs/wiki/Security-and-Privacy.md#content-that-agents-read)）

**エージェントがエージェントを起動する数には上限があります。** 1 回の依頼で起動できるのは最大 4 つ、こうして作られる worktree はリポジトリごとに最大 8 つで、エージェントが他のエージェントを起動するたびに通知が届きます。作業内容はデータとして渡され、コマンドとして実行されることはありません。（[詳細](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task)）

**エージェントで修正とエージェントに質問は、クリックしたときだけコードを送ります。** 単発の回答はファイルを読めますが、コマンドの実行やファイルの変更はできません。提案された変更は、**適用** をクリックしたときだけ反映されます。（[詳細](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent)）

**プロジェクトのファイルはコードを実行できません。** リポジトリに付いてくる設定ファイルが変えられるのは見た目と使い勝手の設定だけで、言語サーバはあなたが信頼したフォルダでしか起動しません。（[詳細](docs/wiki/Security-and-Privacy.md#workspace-settings-file)）

**慎重な Git 操作。** Git グラフは hard reset、強制プッシュ、ブランチ・タグ削除の前に必ず確認します。強制プッシュには、まだ取得していないリモートのコミットを上書きしない安全な方式だけを使います。（[詳細](docs/wiki/Security-and-Privacy.md#git-graph)）

**監査可能なオープンソース。** cozzle は MIT ライセンスです。アプリ全体がひとつの Rust コードベースなので、自分で読み、ビルドし、監査できます。

**業務で使いやすいライセンス。** cozzle は [MIT ライセンス](LICENSE) で公開しています。企業は社内利用・商用利用・改変・再配布を、費用も登録もシート数の制限もなく行え、自社のコードを公開する義務も生じません。条件は、cozzle の複製に著作権表示とライセンス表示を残すことだけで、無保証で現状のまま提供されます。GPL のみの依存関係はありません。（[詳細](docs/wiki/Security-and-Privacy.md#license)）

## cozzle の検査

- **プッシュとプルリクエストのたびに** macOS、Linux、Windows でビルドとテストを行い、警告をエラーとして扱う Clippy を実行します。
- **依存関係**は cargo-deny で RustSec のアドバイザリデータベースと MIT に合うライセンス許可リストに照らして検査し、crates.io からのみ取得します。Dependabot が毎週更新を提案します。
- **静的解析**は CodeQL で行い、OpenSSF Scorecard がリポジトリのセキュリティ慣行を毎週採点します（上のバッジ）。
- **プロパティテストとファジング**で、外部データを読むパーサー（Git の出力、サーバーの応答、リモート URL、スニペット）にランダムな入力を与え、不正な入力でアプリが落ちないようにしています。ファジングはプルリクエストごとと毎週実行されます。
- **リリース**はリリースワークフローがビルドし、署名付きチェックサム、Sigstore 署名、SLSA ビルドレベル 3 の来歴、CycloneDX 形式の SBOM が付きます。

詳細：[Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md)。

## 組織での利用

- **IT が固定する設定。** MDM で配布する macOS 構成プロファイル、Windows レジストリ、Linux のファイルで、権限確認の省略、拡張機能、ユーザースクリプト、保存したログイン、アップデート確認、エージェントで修正・エージェントに質問、リモートフォルダ、デザインモードをオフにでき、**エージェントが保存済みログインを使う前に確認** をオンに固定し、連携するエージェントと同時に起動できる数も決められます。その行には **組織によって管理されています** と表示され、ユーザーは変更できません。
- **検証できるダウンロード。** すべてのリリースファイルに GitHub のビルド証明（`gh attestation verify <ファイル> -R teamBuzzle/cozzle`）と署名付きチェックサムが付くため、OS のコード署名がなくてもセキュリティチームが承認の根拠にできます（[詳細](docs/wiki/Security-and-Privacy.md#update-signatures)）。
- **ローカルの監査ログ。** エージェントの操作(コマンド、開いたページ、権限への回答、ログインの入力、worktree のマージ)をこのコンピュータのファイルに 1 行ずつ記録します。パスワードや入力したテキストは記録しません。
- **社内プロキシの内側でも動作。** ターミナルはプロキシと証明書の設定をそのまま受け取り、cozzle のアップデート確認はシステムのプロキシに従います。

設定方法とサンプルファイル: [For organizations](docs/wiki/For-Organizations.md)。

セキュリティ質問票向け：[Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md)。

## ソースからビルド

最新の安定版 Rust ツールチェーン（edition 2024）が必要です。

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # target/release/cozzle と target/release/cozzle-cli をビルド
./target/release/cozzle <folder> [<folder> ...]   # フォルダをワークスペースとして開く。引数なしなら前回のセッションを復元
```

macOS では、`scripts/bundle-dev.sh release` が開発用の `cozzle.app` をビルドして開きます。必要なものと詳細は wiki の [Getting started](docs/wiki/Getting-Started.md#build-from-source) にあります。

## 対応プラットフォーム

- **macOS**: 主要プラットフォームです。cozzle は macOS で開発し、日常的に使っています。
- **Linux**（x86_64、aarch64）・**Windows**（x86_64）も macOS と同じく正式にサポートしています。`main` へのプッシュ、プルリクエスト、毎週の CI でビルドとテストをしています。ターミナル、エージェント、Git、ファイル、ブラウザー、**今すぐアップデート**（その場で置き換え、署名を確認）、スリープ防止、通知、ログインの保存が macOS と同じように使えます。ログインはマスターパスワードで開く暗号化された保管庫に置きます。これらの OS のパスワード保管先は、実行中のどのプログラムからでも読めるためです。macOS だけのもの: デザインモード、ブラウザー拡張、ページのダイアログカード、`browser screenshot`、パスワード保存バー、エージェントが保存したログインを使う前の確認カード、メニューバー。Windows ではアプリを終了するとターミナルも終わります（ターミナルホストなし）。一覧: [対応プラットフォーム](docs/wiki/Platform-Support.md)。エージェント統合には zsh、bash、sh のいずれかが必要です。
- 画面は日本語、英語、韓国語、簡体字中国語、スペイン語、ポルトガル語（ブラジル）、ドイツ語、フランス語で表示できます。設定 → 一般 → 言語 で選び、既定ではシステムの言語に従います。

## コントリビューション / フィードバック

cozzle は Buzzle チームが開発しており、どなたからのプルリクエストも歓迎します。大きな変更は、先に Issue で進め方を合意してから、[プルリクエストの手順](CONTRIBUTING.md#pull-requests)に沿って送ってください。バグ報告・機能リクエスト・質問として [Issue を作成](https://github.com/teamBuzzle/cozzle/issues/new/choose)することもできます。質問はどの言語で書いても構いません。使い方は [Wiki](https://github.com/teamBuzzle/cozzle/wiki) にあります。

理由: cozzle はターミナル、ログイン済みのブラウザ、認証情報のすぐそばで動くため、外部からのプルリクエストはチームメンバーがすべての行をレビューし、マージできるのもチームメンバーだけです。これによりサプライチェーン攻撃の経路を閉じたまま、プライバシーの約束を確かめ続けられます。MIT ライセンスなので、誰でも監査・フォーク・改変できます。[詳しく](CONTRIBUTING.md#why-cozzle-works-this-way)

誰が保守しているか: 2022年2月から Buzzle を途切れずに開発・運用してきた Buzzle チームです。cozzle はチームが毎日 Buzzle を作るのに使うツールなので、チームが使う限り保守されます。署名付きリリースを頻繁に出し、依存関係と上流の変化を毎週確認し、MIT ライセンスなので組織はいつでも自前でビルドして署名できます。[詳細](SECURITY.md#who-maintains-cozzle-and-for-how-long)。

セキュリティ上の問題は、公開 Issue ではなく[非公開のセキュリティアドバイザリ](https://github.com/teamBuzzle/cozzle/security/advisories/new)で報告してください。[SECURITY.md](SECURITY.md) と [CONTRIBUTING.md](CONTRIBUTING.md) も参照してください。

プロジェクト文書: [ガバナンス](GOVERNANCE.md)、[行動規範](CODE_OF_CONDUCT.md)、[ロードマップ](ROADMAP.md)、[アーキテクチャ](docs/ARCHITECTURE.md)、[保証ケース](docs/ASSURANCE_CASE.md)(英語)。

## ライセンス

MIT。[LICENSE](LICENSE) を参照してください。
