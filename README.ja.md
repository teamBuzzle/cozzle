[English](README.md) | [한국어](README.ko.md) | **日本語** | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="cozzle アイコン"></p>

# cozzle

cozzle はエージェント開発環境（ADE: Agentic Development Environment）です。ひとつのネイティブウィンドウの中で、あなたとコーディングエージェント（Claude Code、Codex）がターミナル・ブラウザ・Git 履歴・ファイルを共有します。チーム Buzzle が Rust と [gpui](https://www.gpui.rs/) で開発しています。

<p align="center"><img src="assets/screenshots/agent-demo.gif" alt="エージェントがページ上のはみ出したボタンを示し、直して確かめる様子"></p>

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

Linux（x86_64・aarch64。Ubuntu 24.04 などの glibc 2.39 以降と WebKitGTK 4.1 が必要）: 同じコマンドで `cozzle` と `cozzle-cli` を `~/.local/bin` に、メニュー項目を `~/.local/share/applications` に入れます。更新するにはもう一度実行します。Linux の更新カードには新しい `.tar.gz` を取得する **ダウンロード** ボタンが出ます。

Windows（x86_64）: [Releases](https://github.com/teamBuzzle/cozzle/releases) から `cozzle-<バージョン>-windows-x86_64.zip` をダウンロードして展開し、`cozzle.exe` を実行します。コード署名がないため、初回起動時に SmartScreen が警告することがあります（詳細情報 → 実行）。

## 機能

**ワークスペースとタブ**
- 複数のプロジェクトフォルダをワークスペースとして開けます。ワークスペースごとにターミナル・ブラウザ・Git グラフ・ファイル編集のタブを持ちます。
- 左サイドバーにはワークスペースとタブの一覧、右パネルにはファイル・ソース管理・検索・エージェント・通知・設定があります。
- タブアイコンは、ブラウザタブならサイトのファビコン、ターミナルタブなら実行中のプログラムを表示します。
- コマンドパレット（`⇧⌘P`）から、あらゆる操作を名前で検索して実行できます。

**ターミナル**
- ターミナルタブは Ghostty ターミナルエンジン（`gpui-cn` 経由）で動作します。
- フォントサイズを変更でき、macOS の行編集キー（`⌘←`、`⌘→`、`⌘⌫`、`⌥←`、`⌥→`、`⌥⌫`）をシェルが理解できるキーに変換して送ります。

**内蔵ブラウザ**
- ブラウザタブは OS の Web ビュー（macOS では WKWebView）を使います。
- 画面サイズのプリセット: フィット、モバイル 390×844、タブレット 820×1180、PC 1440×900、TV 1920×1080。
- Web インスペクタに加え、エージェントが取得できるコンソール・ネットワーク・ストレージ・Cookie・パフォーマンス情報。
- エージェントはページの上にボックス・ハイライト・矢印・ラベルを描いて、何を指しているかを示せます。描画はクリックを妨げず、スクロールに追従します。

**Git**
- Git グラフタブ: コミットのレーン、ブランチ・タグ列、検索、コミット詳細、ブランチ・タグ・コミットへの切り替え、ブランチ作成。取り消しにくい操作（hard reset、強制プッシュ、ブランチ・タグ削除）は実行前に確認します。
- ソース管理パネル: 変更の確認、すべての変更のコミット（`⌘↩`）、プッシュ。
- グラフ上のコミット作成者アバター（何が送信されるかは[ネットワークアクセス](#network-access)を参照）。

**ファイルと検索**
- ファイルアイコン付きのファイルツリー。隠しファイルは薄く表示されます。
- 編集タブは Rust、TypeScript/TSX、JavaScript、Python、Go、HTML、CSS、JSON、TOML、YAML、Markdown、Bash のシンタックスハイライトに対応します。`⌘S` で保存し、未保存のタブを閉じようとすると、もう一度閉じたときに初めて変更が破棄されます。2 MB を超えるファイルとバイナリファイルは開きません。
- 検索パネルはワークスペース全体で `git grep` を実行します（追跡・未追跡ファイルの両方）。

**Claude Code・Codex との統合**
- cozzle のターミナル（zsh、bash、sh）で `claude` や `codex` を実行すると、cozzle CLI のガイドをエージェントに渡します（Claude Code は短い案内と `--plugin-dir` で渡す `cozzle` スキルのプラグイン、Codex は短い `developer_instructions` と設定から入れられるスキル）。これでエージェントはブラウザ・ターミナル・エディタを操作できることを把握します。`claude mcp` や `codex login` などのサブコマンドには手を加えません。
- ステータスバーに、実行中のエージェントのモデル、残りコンテキスト、プランの残り利用枠（5 時間・週間）を表示します。
- エージェントパネルの「構成」タブでワークスペースの Claude Code・Codex 構成（CLAUDE.md・AGENTS.md・スキル・ルール・コマンド・エージェント・MCP・プラグイン）を、「セッション」タブで最近のセッションを一覧して再開できます。
- セッション復元: cozzle を終了して再起動すると、ワークスペース・タブ・ブラウザの URL が戻り、実行中だったエージェントセッションは `--resume` で続きから再開します。
- スリープ防止: エージェントの実行中はマシンがスリープしないようにします（macOS は `caffeinate`、Linux は `systemd-inhibit`）。オフにもできます。
- 権限確認のスキップ: Claude Code を `--permission-mode bypassPermissions`、Codex を `--dangerously-bypass-approvals-and-sandbox` で起動するトグルです。**デフォルトはオフ**で、設定からオンにできます。ターミナルで直接入力した起動にのみ付きます（[企業が cozzle を安心して使える理由](#enterprise)を参照）。

## エージェント向け cozzle CLI

cozzle のターミナル内では `cozzle` コマンドでアプリを操作できます。エージェントには完全なガイド（[`src/agent_guide.md`](src/agent_guide.md)）が自動で渡され、`cozzle guide` で表示することもできます。

```sh
cozzle browser open http://localhost:3000   # 共有のブラウザタブで開き、読み込み完了まで待つ
cozzle browser snapshot                     # クリック可能な要素と ref（e1, e2, ...）
cozzle browser click e3
cozzle browser fill e5 "hello@example.com"
cozzle browser draw box e7 --label "ボタンがはみ出している"
cozzle browser console                      # コンソール出力と JS エラー
cozzle tab new terminal --name dev --run "pnpm dev"
cozzle tab read 4 --lines 40
cozzle open src/main.rs --line 42           # 編集タブでファイルを開いて見せる
cozzle notify "完了" "テスト成功"
```

出力はトークンを節約できる JSON 表記 [TOON](https://github.com/toon-format/toon) です。エラーは stderr と終了コード 1 で返します。たとえば `cozzle tab list` の出力は次のとおりです。

```
[2]{id,workspace,kind,title,cwd,active}:
  3,1,terminal,zsh,/Users/me/app,true
  4,1,browser,"localhost:3000",/Users/me/app,false
```

## キーボードショートカット

| 操作 | macOS |
|---|---|
| コマンドパレット | `⇧⌘P` |
| 新しいターミナル / ブラウザ / Git グラフタブ | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| タブを閉じる / 複製 / 名前変更 | `⌘W` / `⇧⌘D` / `F2` |
| 次 / 前のタブ | `⇧⌘]` / `⇧⌘[`（`⌃⇥` / `⌃⇧⇥` も可） |
| 1〜10 番目のタブ / ワークスペース | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| 新規ワークスペース / 閉じる | `⌘N` / `⇧⌘W` |
| 左サイドバー / 右パネルの開閉 | `⌘B` / `⌥⌘B` |
| ファイル / ソース管理 / 検索 / エージェント | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| 通知 / すべて消去 | `⇧⌘N` / `⌥⌘K` |
| 設定 | `⌘,` |
| コミット / プッシュ | `⌘↩` / `⌥⌘P` |
| ブラウザ: アドレスバー / 再読み込み / 戻る / 進む | `⌘L` / `⌘R` / `⌘[` / `⌘]` |
| ブラウザ: 画面サイズの切り替え | `⇧⌘M` |
| ファイルを保存 | `⌘S` |

Linux と Windows では `⌘` が `Ctrl` になり、文字キーには修飾キーがもうひとつ加わるので、`Ctrl+W` や `Ctrl+L` といったシェルのキーはそのまま使えます。正確なキーは設定パネルに表示されます。

<a id="enterprise"></a>
## 企業が cozzle を安心して使える理由

**ローカルファースト。** cozzle はすべてあなたのマシン上で動きます。cozzle のアカウントもサーバーもなく、コード・ファイル・ターミナル出力・プロンプトをどこにもアップロードしません。エージェントが自分のプロバイダに送る内容はあなたとそのツールの間のことで、cozzle はそれを中継も記録もしません。

**テレメトリなし。** cozzle のソースには分析・利用状況の追跡・クラッシュレポートのコードはありません。外部へのリクエストはすべて以下に記載しているので、ご自身で確認できます。

<a id="network-access"></a>
**ネットワークアクセスの全一覧。** あなた（またはエージェント）がブラウザタブで開くページ以外に、cozzle が行うリクエストはこれだけです。

| いつ | リクエスト | 送信する内容 |
|---|---|---|
| Git グラフタブがコミット作成者を表示するとき | Gravatar（`gravatar.com/avatar/<md5>`）のアバター画像。`users.noreply.github.com` のアドレスは GitHub（`avatars.githubusercontent.com`、`github.com`）。リポジトリの `origin` が github.com のときは、まず `GET https://api.github.com/repos/<owner>/<repo>/commits` で作成者の GitHub アバターを探します | Gravatar：作成者メールアドレスの MD5 ハッシュのみ。GitHub noreply：アドレスにすでに公開されているユーザー ID またはログイン名。GitHub API：リポジトリ名とコミットハッシュ。メールアドレスとサインイントークンは送りません。画像は `~/.cache/cozzle/avatars` にキャッシュします。「画像なし」の応答は 1 日覚えておき、ネットワークエラーは覚えません。 |
| ブラウザのアドレスバーに URL ではない文字列を入力したとき | 設定 → ブラウザ → 検索エンジン で選んだ先で検索: Google（既定）、Bing、DuckDuckGo、Naver、Daum、Nate、Yahoo! JAPAN、Baidu、Qwant、WEB.DE、UOL | 入力した文字列だけ |
| cozzle が新しいバージョンを確認するとき。起動の 10 秒後、その後 6 時間ごと、メニューの「업데이트 확인…」（アップデートを確認）を選んだとき | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`。「今すぐアップデート」を押すと、`github.com`、`release-assets.githubusercontent.com`、`objects.githubusercontent.com` からリリースの zip と `SHA256SUMS.txt` をダウンロードします。ソースからビルドしたアプリでは、**インストール** を押すと表示中のターミナルタブで `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` を実行し、`raw.githubusercontent.com` からスクリプトを、続いて上記のリリースファイルを取得します. | 何も送りません。認証情報はなく、`User-Agent: cozzle/<version>` ヘッダーだけが付きます。自動確認は 設定 → 一般 →「업데이트 자동 확인」（アップデートを自動確認）をオフにするか、`~/.config/cozzle/settings.json` に `"updateCheck": false` と書くと止まります。ワークスペースの設定ファイルではオン・オフできません。 |

**Claude の利用状況はネットワークを使わずに取得します。** cozzle は Claude Code のログイントークンもキーチェーンも読まず、利用状況 API も呼びません。cozzle のターミナルで `claude` を実行すると、ステータスラインのコマンドを `cozzle-cli statusline` にする `--settings` を付けます。このコマンドは Claude Code から渡されたステータスラインの JSON（モデル、コンテキスト、プランの利用枠）を `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json` に保存します（権限 0600、7 日より古いファイルは削除）。そのあと、あなた自身のステータスラインコマンドを実行します。ただし管理ポリシーかユーザーの `~/.claude/settings.json` で設定したものだけで、プロジェクトの `.claude/settings*.json` のものは実行しません。Codex の利用状況は Codex のセッション記録から読みます。

**CLI はローカル限定で範囲も限定的。** cozzle は起動時に `127.0.0.1` のランダムな空きポートでのみ待ち受け、OS の乱数源から 48 文字のトークンを生成します。アドレスとトークンは、cozzle が開いたターミナルにだけ環境変数で渡されます。正しいトークンのないリクエストは拒否し、リクエストサイズにも上限があります。`cozzle` のリンクは共有の一時フォルダではなく、パーミッション `0700` のユーザー専用ディレクトリに置きます。

**cozzle がディスクに残すもの。** 設定と復元状態は `~/.config/cozzle/`（`settings.json`、`session.json`、インストールした拡張機能・ユーザースクリプト）に置きます。Claude・Codex のトークンと鍵は書き込みません。ブラウザに保存したログイン情報は、サイト・ユーザー名・メモだけを `~/.config/cozzle/logins.json` に置き、パスワードと 2 段階認証のシークレットは macOS キーチェーンにだけ、cozzle 専用の項目（サービス名 `Cozzle Browser Login`）として保存します。ブラウザタブは通常のブラウザと同じくログインを保つため、サイトの Cookie とデータを残します。OS の Web ビューのストアと、セッション Cookie だけを入れる `~/.config/cozzle/browser-session-cookies.plist`（本人のみ読める権限 600）です。設定 → ブラウザ → 詳細 → サイトデータ →「消去…」で両方を消せます。プロフィール画像は `~/.cache/cozzle/avatars` にキャッシュします。

**エージェントの権限はあなたが決める。** 権限確認のスキップはデフォルトでオフです。承認を省くには、設定でスイッチをオンにするか、`~/.config/cozzle/settings.json` に `"bypassPermissions": true` を設定してください。次に起動する Claude Code・Codex から、ターミナルで直接入力した起動にのみ適用されます（エージェントが実行する `claude -p`・`codex exec` には付きません）。自分で渡したフラグが常に優先されます。

**慎重な Git 操作。** Git グラフは hard reset、強制プッシュ、ブランチ・タグ削除の前に必ず確認します。強制プッシュは `--force-with-lease` だけを使い、マージされていないブランチを消すときはそのコミットが失われると知らせます。`-` で始まるブランチ名・タグ名・入力名は拒否し、Git がオプションとして解釈しないようにしています。

**監査可能なオープンソース。** cozzle は MIT ライセンスです。アプリ全体がひとつの Rust コードベースなので、自分で読み、ビルドし、監査できます。

**業務で使いやすいライセンス。** cozzle は [MIT ライセンス](LICENSE) で公開しています。企業は社内利用・商用利用・改変・再配布を、費用・登録・ユーザー数の制限なしで行えます。コピーレフトはないため、cozzle を使ったりチーム向けに改変したりしても、自社のコードを公開する義務は生じません。条件は cozzle の複製に著作権表示とライセンス表示を残すことだけです。他の MIT ソフトウェアと同様、無保証・現状有姿で提供します。利用している Rust の依存関係も MIT、Apache-2.0、BSD、ISC、Zlib などの寛容なライセンスです。一部は MPL-2.0 ですが、そのファイル自体を改変した場合にのみ適用され、GPL のみの依存関係はありません。`cargo metadata` で確認できます。

## ソースからビルド

最新の安定版 Rust ツールチェーン（edition 2024）が必要です。

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # target/release/cozzle と target/release/cozzle-cli をビルド
./target/release/cozzle <folder> [<folder> ...]   # フォルダをワークスペースとして開く。引数なしなら前回のセッションを復元
```

macOS アプリバンドル:

```sh
cargo install cargo-bundle
cargo bundle --release                       # target/release/bundle/osx/cozzle.app
cp target/release/cozzle-cli target/release/bundle/osx/cozzle.app/Contents/MacOS/
```

`cozzle` CLI は `cozzle-cli` がアプリの実行ファイルと同じ場所にあるときだけ cozzle のターミナルで使えるため、コピーの手順があります。

## 対応プラットフォーム

- **macOS**: 主要プラットフォームです。cozzle は macOS で開発し、日常的に使っています。
- **Linux・Windows**: リリースには Linux の tar.gz（x86_64、aarch64）と Windows の zip（x86_64）がありますが、まだ定期的にはテストしていません。保存したブラウザーのログイン情報の入力や、更新時にアプリをその場で置き換える機能など、macOS だけの機能もあります。エージェント統合には zsh、bash、sh のいずれかが必要です。
- 画面は日本語、英語、韓国語、簡体字中国語、スペイン語、ポルトガル語（ブラジル）、ドイツ語、フランス語で表示できます。設定 → 一般 → 言語 で選び、既定ではシステムの言語に従います。

## コントリビューション / フィードバック

cozzle は Buzzle チームが開発しており、チーム外からのプルリクエストは受け付けていません（自動的にクローズされます）。代わりに Issue で協力していただけます。バグ報告・機能リクエスト・質問のいずれかで [Issue を作成](https://github.com/teamBuzzle/cozzle/issues/new/choose)してください。質問はどの言語で書いても構いません。使い方は [Wiki](https://github.com/teamBuzzle/cozzle/wiki) にあります。

セキュリティ上の問題は、公開 Issue ではなく[非公開のセキュリティアドバイザリ](https://github.com/teamBuzzle/cozzle/security/advisories/new)で報告してください。[SECURITY.md](SECURITY.md) と [CONTRIBUTING.md](CONTRIBUTING.md) も参照してください。

## ライセンス

MIT。[LICENSE](LICENSE) を参照してください。
