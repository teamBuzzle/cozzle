[English](README.md) | [한국어](README.ko.md) | **日本語** | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<h1 align="center"><img src="assets/icon/cozzle-512.png" width="56" height="56" alt="" align="absmiddle"> cozzle</h1>

<h3 align="center">Web 開発者のための ADE</h3>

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

<p align="center">エージェントが Web の画面を直すと、あなたが見ているそのブラウザタブで結果を自分で確かめます。ターミナル、ブラウザ、Git はひとつのウィンドウにあります。エージェントはログイン済みのサイトでも作業でき、パスワードは見えません。</p>

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="エージェントがページ上のはみ出したボタンに印を付け、直して確かめる。複数のエージェントの状態が並んで見え、権限リクエストにはカードから答える"></p>

<a id="install"></a>
## インストール

**macOS**（Apple シリコン、Intel）。ターミナルで次を実行します。

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

スクリプトが最新リリースをダウンロードし、`SHA256SUMS.txt` と照合してから、`cozzle.app` を `/Applications`（または `~/Applications`）に入れます。新しいバージョンが出ると cozzle が **今すぐアップデート** を表示し、同じ方法で自分を更新します。

Homebrew でも入れられます。

```sh
brew install --cask teambuzzle/cozzle/cozzle
```

[Releases](https://github.com/teamBuzzle/cozzle/releases) から `.dmg` をダウンロードしてもかまいません。アプリは Apple Developer ID で署名していないため初回起動は macOS に止められ、macOS 15 以降は右クリック → 開く でも通りません。インストールコマンドと Homebrew はダウンロードの隔離フラグを消すので、この問題は起きません。`.dmg` を使う場合は、一度 cozzle を開こうとしてから システム設定 → プライバシーとセキュリティ で **このまま開く** をクリックするか、`xattr -dr com.apple.quarantine /Applications/cozzle.app` を実行してください。

**Linux**（x86_64、aarch64。Ubuntu 24.04 などの glibc 2.39 以降と WebKitGTK 4.1 が必要）。同じコマンドで `cozzle` と `cozzle-cli` を `~/.local/bin` に、メニュー項目を `~/.local/share/applications` に入れます。更新するにはもう一度実行するか、更新カードの **今すぐアップデート** をクリックします。どちらも両方のファイルをその場で置き換えます。パッケージマネージャーで全ユーザー向けにインストール・更新するには、cozzle の署名付きリポジトリを一度だけ追加し（[手順](docs/wiki/Getting-Started.md#install-with-apt-or-dnf-linux)）、`sudo apt install cozzle`（Ubuntu 24.04 以降、Debian 13）または `sudo dnf install cozzle`（Fedora 44 以降）を実行します。署名キーは `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B` で、有効期限は 2031-12-26 です。

**Windows**（x86_64）。[Releases](https://github.com/teamBuzzle/cozzle/releases) から `cozzle-v<version>-windows-x86_64.zip` をダウンロードして展開し、`cozzle.exe` を実行します。バイナリにコード署名がないため、初回起動時に SmartScreen が警告することがあります（詳細情報 → 実行）。

**プロンプトでインストール**（macOS、Linux、Windows）。Claude Code、Codex、Gemini CLI などのコーディングエージェントをすでに使っているなら、次のプロンプトを貼り付けます。cozzle のインストールを頼む内容で、返答は自分の言語で返ってきます。

```text
Install cozzle (https://github.com/teamBuzzle/cozzle) on this computer.
Download https://raw.githubusercontent.com/teamBuzzle/cozzle/main/docs/AGENT_INSTALL.md with curl, read all of it, then follow it.
Ask me before anything that needs my password or replaces an installed cozzle.
Answer in my language.
```

エージェントは[エージェント向けのインストール手順](docs/AGENT_INSTALL.md)に従います。ダウンロードを `SHA256SUMS.txt` と照合し、インストール済みの cozzle を置き換える前に確認を求めます。最後にバージョン、場所、削除方法を伝えます。入るファイルは上の方法と同じなので、署名がないことについての説明もそのまま当てはまります。

詳しい手順とトラブルシューティングは [Getting started](docs/wiki/Getting-Started.md#1-install) にあります。

Claude Code、Codex などのターミナルエージェントと一緒に使えます。ADE はエージェント開発環境（Agentic Development Environment）のことです。チーム Buzzle が Rust と [gpui](https://www.gpui.rs/) で作っていて、Buzzle の開発に毎日使っています。

すべてあなたのコンピュータの上で動きます。cozzle アプリはローカルで動き、つないだエージェントはそれぞれの提供元の API と通信します。

## 特長

- **Agent Browser Point: エージェントがページを直接指し示します。** 問題を言葉だけで説明するのではなく、いま見ているブラウザタブのその場所に枠、矢印、ラベルを描きます。頼まなくても自分から示します。
- **エージェントが作っているページを、その場で見られます。** エージェントはコードを書き、あなたの目の前のブラウザタブでページを確かめます。クリックはすべて見えますし、指したいものはボックスで囲んで示せます。おかしなところがあれば直して、もう一度確かめます。
- **残す前に、何が変わったかを確かめられます。** cozzle は Claude Code のターンごとにファイルを保存し、エージェントがいま編集しているファイルを一覧にします。差分には行コメントを付けてエージェントに返せます。
- **どのエージェントがあなたを待っているかわかります。** 応答待ちのタブはサイドバーで黄色になります。権限リクエストはカードで届くので、ターミナルを探さずにその場で答えられます。
- **ひとつの作業を複数のエージェントに任せて、いちばん良い結果を残せます。** エージェントごとに専用の git worktree があるので、試行どうしがぶつかりません。並べて比べ、気に入ったものをマージして、残りは閉じます。
- **中断したところから再開できます。** cozzle を再起動しても、アップデートしても、ターミナルは動き続けます。ワークスペース、タブ、ブラウザのページが戻り、エージェントはセッションの続きから始めます。
- **コードは手元から出ていきません。** アカウントも cozzle のサーバーもテレメトリもありません。ライセンスは MIT です。

## 機能

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>Agent Browser Point</h3>
      <p>エージェントが何を指しているのかを、ページの上でそのまま見せます。見ているブラウザタブに枠、矢印、ラベルを描くので、どのボタンの話なのか推測する必要がありません。</p>
      <ul>
        <li>バグの説明、デザインの意見、レビューに使えます。要素そのものに印を付け、1 行の説明を添えます。</li>
        <li>マークのその場で答えられます。エージェントは「こちらのボタンですか、あちらですか」と聞けます。不要なマークは自分で消せます。</li>
        <li>印はスクロールに合わせて動き、クリックを妨げません。</li>
        <li>再読み込みや再起動のあとも残り、タブが別のアドレスに移動するか、エージェントが消すと消えます。</li>
      </ul>
      <p><a href="docs/wiki/Browser.md#agent-browser-point">詳しく →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/browser.gif" width="480" alt="エージェントがカードからはみ出したボタンを赤い枠とラベルで示し、修正後に緑の枠で示す様子"></td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>エージェントを並べて動かす</h3>
      <p>リポジトリの右クリックメニューから、インストール済みの対応コーディングエージェントや普通のターミナルを専用の git worktree とブランチで起動できます。<b>複数のエージェントで試す…</b> は、同じ作業を最大 4 つのエージェントに同時に任せます。終わったら <b>並べて比較</b> で試行ごとに 1 列ずつ、変更内容とページのプレビューを見比べ、<b>これをマージして他を閉じる</b> で選んだ結果だけを残します。</p>
      <ul>
        <li><b>このファイルを取り込む</b> は、別の試行からファイルを 1 つだけコピーします。</li>
        <li><b>マージしてworktreeを閉じる</b> はブランチを取り込んで後片付けまでします。<b>worktreeを閉じる</b> はブランチを残します。 <code>.env</code> のように Git が無視するファイルを含むフォルダは、ゴミ箱に移します。</li>
        <li>コンフリクトが起きたら止まって Git グラフを開きます。未コミットの作業を断りなく捨てることはありません。</li>
        <li>エージェント自身も cozzle CLI で worktree を作り、マージできます。</li>
      </ul>
      <p><a href="docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent">詳しく →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/agents.gif" width="480" alt="3 つのエージェントが別々の worktree で同じ作業を進め、結果を列に並べて比べる"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>内蔵ブラウザ</h3>
      <p>ブラウザタブは OS の Web ビューを使い、エージェントはあなたが見ているのと同じタブを操作します。ページを開き、クリックし、入力し、コンソールとネットワークを読み、ボックスや矢印、ラベルを描いて何を指しているかを示します。一度サインインすれば、再起動後もすべてのタブでサインインしたままです。 AppleシリコンのMacでは、任意でダウンロードするChromiumでタブを開くこともできます。ログインはエンジンごとに別です。</p>
      <ul>
        <li><b>デザインモード</b>: 要素をクリックして変えたい内容を書くと、エージェントにセレクタ・スタイル・スクリーンショットが届きます。</li>
        <li>モバイル・タブレット・PC・TV のデバイスサイズ。サイトがエージェント向けにページツール（WebMCP）を用意していれば、それも使えます。アドレスバーの WebMCP バッジを押すと一覧が出ます。</li>
        <li>サイトがエージェント向けに印を付けたフォームもページツールになります。エージェントがフォームに入力し、送信は内容を確認してあなたが行います。サイトが許可したフォームだけはエージェントがそのまま送信します。サイトのページツールの設定に誤りがあれば、cozzle がエージェントとページのコンソールに知らせます。</li>
        <li>保存したログインは macOS ではキーチェーンに、Linux と Windows では暗号化された保管庫に入ります。エージェントは完全に一致するサイトで入力できますが、中身は見られません。手でサインインや新規登録をすると、パスワードを保存するかを尋ねるバーが出ます。</li>
        <li>パスキーのリクエストを始められるのはあなただけで、エージェントにはできません。macOS では Apple のパスキー権限を持つビルドが必要で、現在のリリースにはありません。</li>
        <li>ログイン、認証コード、CAPTCHA など、エージェントがあなたの操作を必要とするときは、ブラウザタブのページ上に依頼内容と「あとで」「完了しました」ボタンが表示され、タブのアイコンが手の形に変わり、音付きの通知が届きます。</li>
        <li>別のアカウントで確認するエージェントは、Cookie とストレージが分かれた別セッション（<code>browser open --session qa</code>）でサイトを開くので、あなた自身のログインはそのまま残ります。そのタブには Cookie のアイコンが付き、サイドバーには<b>別ログイン</b>とセッション名も表示されます。</li>
        <li>ログインのポップアップが呼び出し元のページの上に開き、一般的なブラウザと同じように結果をページに返します。上部には常に本当のアドレスが表示され、エージェントはほかのタブと同じように操作できます。</li>
        <li>アドレスバーはアドレスとローカルファイルを開き、選んだ検索エンジンで検索します。ダウンロードは「ダウンロード」フォルダに入ります。</li>
        <li>あなたがインストールしたものだけが動く機能拡張（macOS 15.4 以降、Windows）とユーザースクリプト、Web インスペクタ、ズーム、開始ページ、macOS での印刷。ページのダイアログはそのタブ内のカードで出るので、他のタブは使い続けられます。</li>
      </ul>
      <p><a href="docs/wiki/Browser.md">詳しく →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/browser.png" width="480" alt="エージェントがターミナルで作業しながら、隣のブラウザタブのローカルページを再読み込みする様子"><br><br><img src="assets/screenshots/features/webmcp-badge.png" width="480" alt="アドレスバーの WebMCP バッジを押し、ページが用意した 2 つのツール（search_flights と book_flight）の一覧を開いた画面"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Git グラフ</h3>
      <p>Git グラフタブには、コミットのレーン、ブランチとタグのラベル、作者のアバター、各コミットで変わったファイルが表示されます。バックグラウンドで fetch するので、エージェントが push しても最新のままです。よく使う操作は右クリックひとつで届き、作業を失うおそれがある操作は先に確認します。</p>
      <ul>
        <li>チェックアウト、ブランチ、タグ、cherry-pick、revert、マージ、rebase、reset、squash、コミットの削除、メッセージの編集、コミットの比較、コードホストで開く。</li>
        <li>fetch、pull、push、ブランチの公開、ブランチ作成、stash のツールバー。stash はグラフ上に並びます。</li>
        <li><b>現在側を採用</b>、<b>取り込む側を採用</b>、<b>両方を採用</b> を選べるコンフリクトバー。答えが決まっているコンフリクトは自動で解決し、一度行った解決は次から使い回します。</li>
        <li>ローカルの <code>.env</code> のように Git が無視するファイルが上書きされそうなときは、cozzle が先に止まり、そのファイル名を知らせます。</li>
        <li>検索と、ドラッグで幅を変えられる列。タブが狭いときは横にスクロールします。</li>
      </ul>
      <p><a href="docs/wiki/Git-Graph.md">詳しく →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/git-graph.gif" width="480" alt="ブランチのレーン、コミットの詳細、右クリックメニューが見える Git グラフタブ"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>ファイルエディタ</h3>
      <p>ツリーからファイルを開き、エージェントの隣で編集できます。35 言語のシンタックスハイライトに対応し、言語サーバで補完、定義へ移動、参照、名前変更、フォーマットが使えます。問題は行内に表示され、<b>エージェントで修正</b> でそのままエージェントに渡せます。行を選んで <b>エージェントに質問</b> すると、提案された変更が差分で出るので、<b>適用</b> か <b>破棄</b> を選びます。</p>
      <ul>
        <li>Git の状態が色でわかるファイルツリー。作成、名前変更、移動、コピー、削除（ゴミ箱へ）ができます。</li>
        <li>複数カーソル、矩形選択、構文単位の選択拡大、ファイルやシンボルへの移動、戻る・進む。前回のコミットとの差分バーからは <b>変更を元に戻す</b> が使えます。</li>
        <li>言語サーバはホバーカードとシグネチャカード、実装の検索、プレビュー付きの名前変更、保存時のフォーマット、ワークスペースのシンボルにも対応します。案内に出る <b>信頼</b>、<b>インストール</b>、<b>再試行</b> はワンクリックで済みます。</li>
        <li>隅に問題の件数が出て、<code>F8</code> と <code>⇧F8</code> で問題を順に移動します。クイック修正はホバーカードかキーボードから選べます。</li>
        <li>プロジェクトに設定があれば ESLint・Biome・Ruff が言語サーバーと並んで動き、その問題とクイックフィックスが同じ場所に出ます。</li>
        <li>信頼したフォルダーでプロジェクトにフォーマッターの設定があれば、保存時にそれ（Prettier、Biome、Ruff、rustfmt、Go は gofmt）で整形します。</li>
        <li><b>問題</b>パネルは開いているファイルの問題をファイルごとに一覧します。クリックでその場所へ、<b>エージェントで修正</b>でエージェントに任せます。</li>
        <li>オプションの Vim キーと、Python および C・C++・Rust・Swift 向けのデバッガ。</li>
        <li>カーソル行を誰が、いつ、どのコミットで変えたか。</li>
        <li>20 MB までのファイルは編集でき、50 MB までは読み取り専用で開きます。入力が遅くなる場面では、長い行の折り返しと言語サーバを切ります。</li>
        <li>エラーはわかりやすい言葉と対処法で伝えます。ディスク上でファイルが変わったら <b>ディスクから再読み込み</b> か <b>自分の変更を残す</b>、保存に失敗したら <b>再試行</b>。未保存のタブには印が付き、閉じる前に確認します。</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md">詳しく →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/editor.gif" width="480" alt="ファイルエディタが問題を行内に表示し、エージェントで修正でエージェントに送る"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>画像と動画</h3>
      <p>cozzle の中で画像や動画をすぐに確認できます。画像は拡大・縮小とアニメーションに対応したビューアで開き、サイズ、カラー、カメラ、撮影日、位置情報などの詳細も表示します。</p>
      <ul>
        <li>ターミナルに出た画像のパスにポインタを置くと、横に画像が表示されます。⌘クリックするとビューアで開きます。</li>
        <li>SVG は画像とテキストを切り替えられます。</li>
        <li>Claude Code に添付した画像、Claude Code が読んだ画像、mod が描く画像も、ターミナルに表示されます。</li>
        <li>動画（MP4、MOV、WebM）も同じビューアで再生でき、長さ、コーデック、フレームレート、ビットレートを表示します。タイトル、作成者、キーワード、撮影日の変更や位置情報の削除は <code>cozzle media</code> で行えます。</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md#view-an-image">詳しく →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/images.png" width="480" alt="ターミナルでスクリプトが保存したスクリーンショットの一覧を表示し、最後のファイルパスの下にショップページのプレビューが出て、隣の画像ビューアに夕暮れの山の画像とサイズ、撮影日、カメラが表示されている画面"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>ターミナル、タブ、ペイン</h3>
      <p>ターミナルタブは Ghostty エンジンで動き、お使いの Ghostty のフォントと配色をそのまま使えます。cozzle を再起動してもアップデートしても動き続け、タブ名は Claude Code や <code>npm run dev</code> のように中で動いているものに合わせて付きます。画面をペインに分け、タブをペイン間でドラッグし、複数のプロジェクトをワークスペースとして開いておけます。</p>
      <ul>
        <li>スクロールバックの検索、リンクを cozzle のブラウザか既定のブラウザで開く、画像を貼り付けてエージェントに読ませる。ファイルは貼り付けてもターミナルにドロップしてもパスとして入り、複数行の貼り付けは先に確認します。</li>
        <li>コピー、貼り付け、クリア、分割、同じフォルダでターミナルを開く右クリックメニュー。<code>⌘←</code> や <code>⌥⌫</code> など macOS の行編集キー。フォント、テーマ、カーソル、ベル、スクロール、スクロールバックの設定。</li>
        <li>プログラムが動いているタブを閉じるときは先に確認します。何かが動いている間に終了するときは、<b>すべて終了して閉じる</b> か <b>バックグラウンドで続ける</b> を選びます。</li>
        <li>タブはターミナル、ブラウザ、Git グラフ、ファイルエディタの 4 種類。名前変更、並べ替え、複製、クローズができ、アイコンで中身がわかります。左右のサイドバーは幅を変えたり隠したりできます。</li>
        <li><b>サブワークスペース</b>で、1 つの作業のタブをサイドバーに名前付きでまとめられます。名前をクリックするとそのタブだけが表示され、折りたたむことも、通知を絞り込むこともできます。エージェントが開いたタブは、そのターミナルのグループに入ります。</li>
        <li><b>タブIDをコピー</b>は、エージェントに貼り付けられる 1 行をコピーします。どのタブか、操作するコマンドが入っています。</li>
        <li>タブを右クリックすると、そのタブを担当するエージェントが表示され、そこへ移動できます。</li>
        <li>どの操作も呼び出せるコマンドパレットと、<code>⌘</code> を押し続けると出るショートカットのヒント。</li>
      </ul>
      <p><a href="docs/wiki/Terminal.md">詳しく →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/terminal.gif" width="480" alt="ペインに分割したターミナルタブ。タブを新しいペインへドラッグしている"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>エージェントの変更を確かめる</h3>
      <p>ファイルツリーの下の <b>AI が編集中</b> に、エージェントがいま編集しているファイルがエージェント名と一緒に並びます。cozzle は Claude Code, Gemini CLI, Qwen Code、GitHub Copilot CLI のターンが始まる前に、ワークスペースのファイルのチェックポイントを Git 履歴とは別に保存します。そのためターンごとに何が変わったかを見られ、ファイルを以前のどのターンにも戻せます。「変更」パネルでは変更の行にコメントを付け、そのファイルを最後に編集したエージェントに送れます。</p>
      <ul>
        <li>リポジトリごとのステージ、ステージ解除、破棄、コミット、直前のコミットの修正、<b>コミットしてプッシュ</b>、<b>コミットして同期</b>。</li>
        <li>プルリクエストのカードにはチェック、レビュー結果、未解決のコメントが出ます。失敗したログやコメントはワンクリックでエージェントに送れます。</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#checkpoints">詳しく →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/review.gif" width="480" alt="チェックポイントにエージェントのターンで変わったファイルが並び、そこまでファイルを戻す"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>エージェントが読み込む設定</h3>
      <p>エージェントパネルには、コンピューターまたはプロジェクトで見つかったエージェントごとにタブがあります。頼む前に、何を読み込んで作業するのかを確かめられます。</p>
      <ul>
        <li>指示、ルール、スキル、サブエージェント、コマンド、MCP サーバー、フックと、それぞれが入っているファイルを表示します。</li>
        <li><b>セッション</b> で以前のセッションをクリックすると再開できます。</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#agent">詳しく →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/agent-panel.png" width="480" alt="5 つのエージェントのタブが並ぶエージェントパネルで、Claude Code がプロジェクトで読み込むスキルを表示している画面"></td>
  </tr>
</table>

### ほかにもこんなことができます

**エージェントと通知**（[詳細](docs/wiki/AI-Agents.md)）
- cozzle のターミナルでいつもどおり `claude` や `codex` を実行してください。ブラウザ・ターミナル・エディタの使い方は cozzle がエージェントに伝えるので、設定は要りません。
- エージェントのタブにはブランチと、**作業中**・**入力待ち**・**完了** のバッジが出ます。タブには未読の通知数が付き、未回答のリクエストは通知の一番上の **確認待ち** にまとまります。
- 権限リクエスト、質問、プランの承認はカードで届き、**許可**、**セッション中は許可**、**拒否** か選択肢で答えます。**ターミナルへ移動** で尋ねてきたタブに移れます。プランでは、Claude Code に自動で進めさせるか、編集ごとに確認させるかを選べます。どのモードで進むかはボタンに書かれています。カードにはリクエスト全体が表示され、macOS・Linux・Windows のシステム通知には **拒否** ボタンがあります（[詳細](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)）。
- エージェントのプロンプトがターミナルに出ていない間は、カードのボタンがオフになり、**ターミナルで回答してください** と表示されます。プロンプトが出るとボタンは元に戻ります。
- ターンの完了、リクエスト、失敗をシステム通知で知らせます。種類ごとにも、音だけでもオフにできます（[詳細](docs/wiki/Settings.md#general)）。複数のタブが同じ Claude Code セッションを再開したときは、いちばん新しいタブだけが知らせます。 macOS ではワークスペースごと、タブごと、またはひとつにまとめて表示します。
- サブエージェントは起動元のタブの下に状態付きで並び、作業中の Claude Code サブエージェントはクリックするとエージェントのターミナルに移動し、そこでメッセージを送れます。それ以外はリードの隣にログが開きます（[詳細](docs/wiki/AI-Agents.md#subagents)）。ターンの後も Claude Code が動かし続けるコマンドとモニターも、ここに並びます。エージェントチームのメンバーはリードの隣にタブで開き、リードのタブの下に並びます。終了したメンバーは1クリックでまとめて閉じられます。
- バックグラウンドに送った Claude Code のセッションは、状態とともにサイドバーに表示されます。クリックするとタブで開き、入力が必要になると通知が届きます（[詳細](docs/wiki/AI-Agents.md#see-background-sessions)）。 macOS と Linux で使えます。
- エージェントは ID でどのタブも操作できます。入力、Ctrl+C などのキー送信、出力の待機、エディタの未保存テキストの読み取り、保存・再読み込み・タブの移動。自分が開いていないターミナルに入力する前には、あなたが **許可**、**このタブで許可**、**拒否** を選びます（[詳細](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)）。 **このタブで許可** は cozzle を再起動しても続きます。
- エージェントは `cozzle git` と `cozzle pr` でコミット、プッシュ、プルリクエストの作成ができます。変更のたびに、先に許可を求めます（[詳細](docs/wiki/Cozzle-CLI.md)）。
- エージェントは新しいタブを開く前に、使い終わったタブを使い回します。あなたが開いたタブ、見ているタブ、操作したタブには手を付けません（[詳細](docs/wiki/Cozzle-CLI.md#reused-tabs)）。
- エージェントは `cozzle settings set` で設定を変更できます。貼り付け確認をオフにするなど保護を弱める変更は、あなたが **許可** を選ぶまで適用されません（[詳細](docs/wiki/Cozzle-CLI.md#change-settings)）。
- エージェントは、Git操作、ファイル、プルリクエスト、ブレークポイント、言語サーバー、保存済みログインなど、あなたと同じ機能を使えます。削除、公開、インストールは、あなたが許可するまで実行されません（[詳細](docs/wiki/Cozzle-CLI.md#other-commands)）。
- ステータスバーには、実行中の各エージェントのモデル、残りコンテキスト、プランの利用枠（5 時間、週間、モデル別の週間、追加利用分）が出ます。
- エージェントの作業中はコンピュータがスリープしません。権限確認のスキップはオプションのスイッチで、デフォルトはオフです。
- 設定にルールを一度書けば、cozzle で起動するエージェントすべてがそれを受け取ります。すべてのワークスペース向けにも、1 つのワークスペースだけにも書けます。

**プルリクエストと Issue**（[詳細](docs/wiki/GitHub.md)）
- 「変更」パネルには、ログイン済みの `gh` を通してブランチのプルリクエストが出ます。**PRを作成** と **マージ**（その場で確認）が使えます。
- **Issue** にオープンな Issue が並びます。**開始** を押すと worktree を作り、`#123` タブを開いて、その Issue でエージェントを起動します。エージェントの上限を超えた分は待ち行列で待ちます。
- GitLab（gitlab.com とセルフホスト）では `glab`、Gitea と Forgejo では `tea` で同じことができます。ただしレビューコメントとログは除きます。Bitbucket はリンクだけです。セルフホストのサーバーは `gitHosts` 設定で指定し、それ以外のリモートは普通の git として扱います。

**リモートフォルダとコンテナ**
- サイドバーでワークスペースをドラッグして並べ替えられます。worktree はリポジトリと一緒に動きます。
- worktree を閉じるとき、どのブランチにもないコミットがあれば先に確認し、新しいブランチに残せます。
- **リモートフォルダを開く…** は、システムの `ssh` で `user@host:/path` を開きます。ターミナルとエージェントはそのホストで動き、再起動後に再接続します。ファイル・検索・「変更」のパネル、ファイルエディタ、Git グラフも同じ接続でサーバー上で動きます（[詳細](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)）。
- **SSHログイン**（設定 → ターミナル）を保存すると、ターミナルとファイルタブに入力なしでサインインします。**テスト**を押すと、サーバーでシェルとSFTPのどちらが使えるかがわかります。ファイルタブは SFTP でアップロードとダウンロードをします。ファイルをドロップし、進み具合を見て、同じ名前があるときの扱いを選べます。パスワードと鍵のパスフレーズは macOS のキーチェーンか暗号化された保管庫だけに置き、エージェントが使うときは許可が必要です（[詳細](docs/wiki/Security-and-Privacy.md#saved-ssh-logins)）。
- **コンテナで新しいエージェント** は、Claude Code や Codex を `docker` か `podman` で動かします。マウントするのはワークスペースフォルダだけで、ホームフォルダも SSH 鍵もほかのリポジトリも見えません。capability はすべて外し、ログインはボリュームに残します（[詳細](docs/wiki/Agent-Containers.md)）。
- **コンピュータ操作**（macOS、Linux（X11）と Windows は試験的、初期設定はオフ）では、エージェントがメモやメールなど他のアプリを見て操作します。アプリごとにあなたが許可し、動作はバーに表示され、`⌃⌥Esc` で止まります。macOS では、アプリの上に印を付け、その場で質問することもできます（[詳細](docs/wiki/Computer-Use.md)）。

**検索**（[詳細](docs/wiki/Side-Panels.md#search)）
- 入力するそばからワークスペース全体を検索します。大文字と小文字の区別、単語単位、正規表現、含める・除外するフィルタを使えます。置換は 1 件、1 ファイル、すべての中から選べます。

**設定、アップデート、レポート**（[詳細](docs/wiki/Settings.md)）
- 設定は項目ごとに、すべてのプロジェクト向けに保存するか、チームで共有できるプロジェクトのファイルに保存するかを選べます。設定は検索でき、ショートカットは一覧で確認でき、macOS ではフルのメニューバーがあります。
- インターフェースは 8 言語に対応し、システムの言語に従います。システムで「視差効果を減らす」をオンにしていると、アニメーションを止めます。
- **権限** で、macOS で cozzle が使えるものを確認できます。**カメラ** と **マイク** は、必要とするサイトのために先に macOS に許可を求めます。
- **今すぐアップデート** は新しいバージョンをダウンロードし、署名とチェックサムを確かめてから、ターミナルを動かしたまま元の状態で再起動します（[詳細](docs/wiki/Security-and-Privacy.md#update-signatures)）。
- cozzle は起動後と 6 時間ごとに新しいバージョンを確認します。設定 → 一般 の **自動確認の時刻** で確認する時刻を 1 つ選べ、**アップデートを自動的に確認** をオフにすると確認しません。
- cozzle が異常終了したり応答しなくなったりすると、レポートをこのコンピュータに保存します。どこにも送らず、次の起動時にファイルを示すので、Issue に添付できます（[詳細](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)）。

cozzle が行うネットワークリクエストは、すべて[セキュリティとリリースの検証](#security)に載せています。

## 対応エージェント

cozzle のターミナルで次のエージェントを実行すると、cozzle がそれを認識します。インストールとサインインはご自身で行ってください。どのエージェントでも、タブに名前が出て、**作業中** バッジが付き、作業中はコンピュータがスリープせず、フック・通知・ターミナルのベルであなたを呼ぶと **入力待ち** になります。それ以外に cozzle が何をするかは、各エージェントが文書で公開している内容に基づいて下の表にまとめました。

| エージェント | コマンド | 作業中 / 入力待ちの判定元 | 権限リクエスト | ステータスバー | 再起動後 | cozzle のコマンドを知っているか |
|---|---|---|---|---|---|---|
| **Claude Code** | `claude` | 自身の状態とフック | カード: 許可、拒否、選択肢 | モデル、コンテキスト、プランの利用枠 | 同じセッション | はい |
| **Codex** | `codex` | 自身の状態と通知 | ターミナル内 | モデル、コンテキスト、利用枠 | 同じセッション | はい |
| **Gemini CLI** | `gemini` | フック | ターミナル内 | モデル、コンテキスト | 同じセッション | 設定から入れる拡張機能で |
| **Qwen Code** | `qwen` | 自身の状態とフック | カード: 許可または拒否 | コンテキスト | 同じセッション | 起動時の短いメモとスキル |
| **GitHub Copilot CLI** | `copilot` | フック | カード: 許可または拒否（既定のモード） | — | 同じセッション | 起動時に cozzle スキル |
| **OpenCode** | `opencode` | プラグイン（1.x） | カード: 許可または拒否 | モデル、コンテキスト | 同じセッション | — |
| **Goose** | `goose` | 自身の状態とベル | ターミナル内 | — | 最新のセッション | 起動時の短いメモ |
| **Amp** | `amp` | 出力とベル | ターミナル内 | — | 最新のセッション | — |
| **Aider** | `aider` | 出力とベル | ターミナル内 | — | 最新のセッション | — |
| **Cursor CLI** | `cursor-agent` | 出力と、オンにした場合は通知 | ターミナル内 | — | 最新のセッション | — |
| **Kiro CLI** | `kiro-cli` | 出力と、オンにした場合は通知 | ターミナル内 | — | 最新のセッション | — |
| **Crush** | `crush` | 出力と、オンにした場合は通知 | ターミナル内 | — | 最新のセッション | — |

サイドバーのサブエージェントは Claude Code、Codex、Gemini CLI、Qwen Code、GitHub Copilot CLI、OpenCode で表示されます。cozzle は起動時に自前のファイルを通してフックを渡すだけで、エージェントの設定やリポジトリを書き換えることはありません。それぞれのつなぎ方は [Agent support levels](docs/wiki/AI-Agents.md#agent-support-levels) にあります。

## エージェント向け cozzle CLI

`cozzle` は、cozzle のターミナルの中からアプリを操作するコマンドです。タブ、ブラウザ、ファイル、worktree、通知を扱えます。cozzle のターミナルで `claude` や `codex` を起動すると、エージェントはこのコマンドとガイドを自動で受け取ります。たとえば `cozzle browser open http://localhost:3000` は、あなたが見ているブラウザタブでページを開きます。

すべてのコマンドは wiki の [cozzle CLI](docs/wiki/Cozzle-CLI.md) ページにあります。

## キーボードショートカット

| 操作 | macOS |
|---|---|
| コマンドパレット | `⇧⌘P` |
| 新しいターミナル / ブラウザ / Git グラフタブ | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| 新しいターミナルで右 / 下に分割 | `⌘D` / `⇧⌘D` |
| 次 / 前のタブ | `⇧⌘]` / `⇧⌘[` |
| タブ 1–10 / ワークスペース 1–10 へ移動 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| ファイル / 変更 / 検索 / エージェント | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| エージェントに質問（エディタ内） | `⇧⌘I` |
| 設定 | `⌘,` |

すべてのショートカットと Linux・Windows でのキーは [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md) にあります。

<a id="security"></a>
<a id="enterprise"></a>
## セキュリティとリリースの検証

**ローカルファースト。** cozzle はすべてあなたのマシン上で動きます。cozzle のアカウントもサーバーもなく、コード・ファイル・ターミナル出力・プロンプトをどこにもアップロードしません。エージェントが自分のプロバイダに送る内容はあなたとそのツールの間のことで、cozzle は中継も記録もしません。

**テレメトリなし。** ソースには分析・利用状況の追跡・クラッシュレポートのコードがありません。外部へのリクエストはすべて下に載せているので、ご自身で確かめられます。

<a id="network-access"></a>
**ネットワークアクセスの全一覧。** あなた（またはエージェント）がブラウザタブで開くページを除けば、cozzle が行うリクエストはこれだけです。

| いつ | リクエスト | 送信する内容 |
|---|---|---|
| Git グラフタブがコミットの作者を表示するとき | Gravatar（`gravatar.com/avatar/<md5>`）のアバター画像。`users.noreply.github.com` のアドレスは GitHub（`avatars.githubusercontent.com`、`github.com`）から。リポジトリの `origin` が github.com にあるときは、まず `GET https://api.github.com/repos/<owner>/<repo>/commits` で作者の GitHub アバターを探します | Gravatar: 作者のメールアドレスの MD5 ハッシュだけ。GitHub noreply: アドレスにもともと公開されているユーザー ID かログイン名。GitHub API: リポジトリ名とコミットハッシュ。メールアドレスとサインイントークンは送りません。画像は `~/.cache/cozzle/avatars-v2` にキャッシュします。「画像なし」の応答は 1 日覚えておき、ネットワークエラーは覚えません。 |
| ブラウザのアドレスバーにアドレスではない言葉を入力したとき | 設定 → ブラウザ → 検索エンジン で選んだエンジンでの検索: Google（既定）、Bing、DuckDuckGo、Naver、Daum、Nate、Yahoo! JAPAN、Baidu、Qwant、WEB.DE、UOL | 入力した文字列だけ。 |
| cozzle が新しいバージョンを確認するとき。起動の 10 秒後、その後 6 時間ごと、メニューで「アップデートを確認…」を選んだとき | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`。**今すぐアップデート** を押すと、`github.com`、`release-assets.githubusercontent.com`、`objects.githubusercontent.com` からリリースの zip と `SHA256SUMS.txt` をダウンロードします。ソースからビルドしたアプリでは、代わりに **インストール** が表示中のターミナルタブで `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` を実行し、`raw.githubusercontent.com` からスクリプトを、続いて上のリリースファイルを取得します。 | 何も送りません。サインインはなく、`User-Agent: cozzle/<version>` ヘッダーだけが付きます。自動確認を止めるには、設定 → 一般 →「アップデートを自動的に確認」をオフにするか、`~/.config/cozzle/settings.json` に `"updateCheck": false` と書きます。ワークスペースの設定ファイルではオンにもオフにもできません。 決まった時刻だけ確認するには、設定 → 一般 →「自動確認の時刻」で時刻を選びます(`"updateHour": 3`)。 |

**Claude の利用状況にネットワークは要りません。** cozzle は Claude Code のサインイントークンもキーチェーンも読まず、利用状況の API も呼びません。モデル、コンテキスト、プランの利用枠は、あなたのマシン上の Claude Code 自身のステータスラインから、Codex の利用状況はそのセッションログから得ます。（[しくみ](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage)）

**CLI はローカル限定で、範囲も限られています。** `cozzle` コマンドがアプリに届くのはこのコンピュータの中だけで、cozzle が開いたターミナルだけが受け取るランダムなトークンを使います。他のコンピュータからは届かず、トークンのないリクエストは拒否されます。（[詳細](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel)）

**スマートフォンからの遠隔操作は、あえて入れていません。** cozzle には、スマートフォンや別のネットワークからエージェントを操作するためのモバイルアプリ、中継サーバー、ペアリング機能がありません。そうした機能には、コードや認証情報を抱えたターミナルに入力できるクラウド中継か開いたポートが必要になるため、cozzle は入れていません。操作はすべて、cozzle が動いているコンピュータで行います。

**アップデートは署名済みです。** どのリリースもチェックサムファイルをチーム独自の鍵で署名しており、署名やチェックサムが合わないアップデートを cozzle は受け付けません。（[詳細](docs/wiki/Security-and-Privacy.md#update-signatures)）

**cozzle がディスクに残すもの。** 設定、復元用の状態、そしてサインインを保つためのブラウザの Cookie とサイトデータです。Claude や Codex のトークンや鍵は保存しません。設定 → ブラウザ → 詳細 → サイトデータ → **消去…** でブラウザのデータを消せます。（[すべてのファイル](docs/wiki/Security-and-Privacy.md#what-stays-on-disk)）

**cozzle は保存したパスワードをエージェントに渡しません。** macOS ではパスワードはキーチェーンに入り、項目は保存したアプリに属します。Linux と Windows では、同じユーザーで動くプログラムならどれでもシステムのパスワード保管先を読めてしまいます。そこで cozzle は、マスターパスワードで開く自前の暗号化された保管庫にログインを置きます。エージェントは完全に一致するサイトでログインを入力できますが、パスワードは受け取りません。パスキーのリクエストを始められるのはあなただけです。あなたが許可した拡張機能やユーザースクリプトは、それが動くページに入力された内容を読めます。エージェントの依頼で追加を許可したものも同じです。（[詳細](docs/wiki/Browser.md#saved-logins)）

**エージェントの権限はあなたが決めます。** 権限確認のスキップはデフォルトでオフで、オンにできるのは設定を開いたあなただけです。プロジェクトに付いてくる設定ファイルは、これをオフにはできてもオンにはできません。（[詳細](docs/wiki/AI-Agents.md#skip-permission-prompts)）エージェントがその状態で動く間、自分のシェルでもできるファイル・Git・プルリクエストの操作は cozzle が改めて確認せず、ひとつずつ通知に残します。このモードでも Claude Code が出す確認のほとんどは、cozzle がすぐに許可します。質問、計画の承認、ファイルを消すコマンドの確認は、あなたの返答を待ちます。作業フォルダ内だけを消すと確実にわかるコマンドはすぐに許可します。この削除はゴミ箱を通らないため、コミットしていないファイルは元に戻せません。どこまで許可するかは設定で選べます。設定・保存したログイン・ブラウザのデータは引き続き確認します。（[詳細](docs/wiki/AI-Agents.md#skip-cozzles-cards-in-that-mode)）

**エージェントが読んだ内容はデータとして扱います。** Web ページ、ファイル、ターミナルの出力、他のエージェントの出力には、エージェントを操ろうとする文章が紛れていることがあります。cozzle のガイドはエージェントに、指示はあなたからだけ受け取り、読んだ内容から来た依頼は実行前に確認するよう伝えています。（[詳細](docs/wiki/Security-and-Privacy.md#content-that-agents-read)）

**エージェントが起動するエージェントには上限があります。** 1 回の依頼で起動できるのは最大 4 つ、こうして作られる worktree はリポジトリごとに最大 8 つです。エージェントが他のエージェントを起動するたびに通知が届きます。作業内容はデータとして渡され、コマンドとして実行されることはありません。（[詳細](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task)）

**エージェントで修正とエージェントに質問がコードを送るのは、クリックしたときだけです。** 単発の回答はファイルを読めますが、コマンドを実行したりファイルを変えたりはできません。デフォルトでは 3 分で止まり、提案された変更は **適用** をクリックしたときだけ反映されます。（[詳細](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent)）

**プロジェクトのファイルはコードを実行できません。** リポジトリに付いてくる設定ファイルが変えられるのは見た目と使い勝手の設定だけで、言語サーバはあなたが信頼したフォルダでしか起動しません。（[詳細](docs/wiki/Security-and-Privacy.md#workspace-settings-file)）

**慎重な Git 操作。** Git グラフは hard reset、強制プッシュ、ブランチやタグの削除の前に必ず確認します。強制プッシュは、まだ fetch していないリモートのコミットを上書きしない安全な形だけを使います。（[詳細](docs/wiki/Security-and-Privacy.md#git-graph)）

**寛容なライセンスのオープンソース。** cozzle は [MIT ライセンス](LICENSE) で公開している単一の Rust コードベースで、自分で読み、ビルドし、監査できます。企業は社内でも商用でも使え、改変も再配布もできます。費用も登録もシート数もなく、自社のコードを公開する必要もありません。条件は複製に著作権表示とライセンス表示を残すことだけで、無保証で現状のまま提供されます。GPL のみの依存関係はありません。（[詳細](docs/wiki/Security-and-Privacy.md#license)）

## cozzle の検査

- **プッシュとプルリクエストのたびに** macOS、Linux、Windows で cozzle をビルド・テストし、警告をエラーとして扱う Clippy を実行します。
- **依存関係**は crates.io からだけ取得し、cargo-deny で RustSec のアドバイザリデータベースと、MIT に合うライセンスの許可リストに照らして検査します。Dependabot が毎週更新を提案します。
- **静的解析**は CodeQL で行い、OpenSSF Scorecard がリポジトリのセキュリティ慣行を毎週採点します（上のバッジ）。
- **プロパティテストとファジング**で、外部のデータを読むパーサー（Git の出力、サーバーの応答、リモート URL、スニペット）にランダムな入力を与えます。壊れた入力でアプリが落ちる不具合を、リリース前に見つけます。ファジングは `main` へのプルリクエストごとと週に 1 回実行します。
- **リリース**はリリースワークフローから出し、署名付きチェックサム、Sigstore 署名、SLSA Build Level 3 の来歴、CycloneDX 形式の SBOM が付きます。

詳細: [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md)。

## 組織での利用

- **IT 部門が固定できる設定。** MDM で配布する macOS 構成プロファイル、Windows のレジストリキー、Linux のファイルで、権限確認のスキップ、機能拡張、ユーザースクリプト、保存したログイン、アップデート確認、エージェントで修正 / エージェントに質問、リモートフォルダ、デザインモードをオフにできます。**エージェントが保存済みログインを使う前に確認** をオンのまま固定し、cozzle で使えるエージェントと同時に起動できる数も絞れます。エージェントが他のタブへ入力するのを止める、エージェントをコンテナの中だけで動かすかエージェントコンテナをオフにする、アップデートを自動確認する時刻を決める、といった設定もできます。こうした行には **組織によって管理されています** と出て、ユーザーは変えられません。
- **検証できるダウンロード。** すべてのリリースファイルに GitHub のビルド来歴（`gh attestation verify <file> -R teamBuzzle/cozzle`）と署名付きチェックサムが付きます。プラットフォームのコード署名がまだなくても、セキュリティチームは cozzle を承認できます（[詳細](docs/wiki/Security-and-Privacy.md#update-signatures)）。
- **ローカルの監査ログ。** エージェントの操作（コマンド、開いたページ、権限への回答、ログインの入力、worktree のマージ）を 1 件 1 行で、このコンピュータに残るファイルに記録します。パスワードと入力したテキストは書きません。ポリシーで常にオンにし、保存先を決められます。
- **社内プロキシの内側でも動きます。** ターミナルはプロキシと証明書の設定をそのまま引き継ぎ、cozzle 自身のアップデート確認はシステムのプロキシに従います。

サンプルファイル付きの設定方法: [For organizations](docs/wiki/For-Organizations.md)。セキュリティ質問票向け: [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md)。

## ソースからビルド

最新の安定版 Rust ツールチェーン（edition 2024）が必要です。

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # target/release/cozzle と target/release/cozzle-cli をビルド
./target/release/cozzle <folder> [<folder> ...]   # フォルダをワークスペースとして開く。引数なしなら前回のセッションを復元
```

macOS では、`scripts/bundle-dev.sh release` が開発用の `cozzle.app` をビルドして開きます。必要なものと詳細: [Getting started](docs/wiki/Getting-Started.md#build-from-source)。

## 対応プラットフォーム

- **macOS** が主要プラットフォームです。チームは macOS で開発し、毎日使っています。
- **Linux**（x86_64、aarch64）**と Windows**（x86_64）も正式にサポートしています。`main` へのプッシュとプルリクエストのたびに、そして毎週、CI がビルドとテストを行います。ターミナル、エージェント、Git、ファイル、ブラウザ、**今すぐアップデート**（その場で置き換え、署名を確認）、スリープ防止、通知、保存したログインは macOS と同じように動きます。
- **macOS と Windows だけのもの:** ブラウザの機能拡張。**macOS だけのもの:** メニューバー、機能拡張のツールバーのポップアップを開くこと。Windows で再起動後もターミナルを残すには、Windows 10 バージョン 1803 以降が必要です。
- エージェント連携には zsh、bash、sh のいずれかが必要です。インターフェースは英語、韓国語、日本語、簡体字中国語、スペイン語、ポルトガル語（ブラジル）、ドイツ語、フランス語に対応しています。設定 → 一般 → 言語 で選べます。

詳しい表: [Platform support](docs/wiki/Platform-Support.md)。

## コントリビューションとフィードバック

cozzle は Buzzle チームが開発しており、どなたからのプルリクエストも歓迎します。大きな変更は、先に Issue で進め方を相談してから、[プルリクエストの手順](CONTRIBUTING.md#pull-requests)に沿って送ってください。バグ報告、機能リクエスト、質問のために [Issue を作成](https://github.com/teamBuzzle/cozzle/issues/new/choose)することもできます。言語は問いません。使い方のガイドは [wiki](https://github.com/teamBuzzle/cozzle/wiki) にあります。

cozzle はターミナル、ブラウザのセッション、認証情報のすぐそばで動きます。そのため外部からのプルリクエストはチームメンバーが全行をレビューし、マージもチームメンバーだけが行います。こうしてすべての変更をリリース前に確認し、プライバシーの約束を確かめられる状態に保っています。それでも MIT ライセンスなので、誰でもすべてを監査し、フォークし、変えられます。[詳しく](CONTRIBUTING.md#why-cozzle-works-this-way)。

Buzzle チームは 2022 年 2 月から Buzzle を途切れなく開発・運用してきました。cozzle はそのために毎日使っているツールです。チーム自身が頼っているから保守を続けています。署名付きリリースを頻繁に出し、依存関係と上流の変化を毎週確認しています。ライセンス上、組織はいつでも自前でビルドして署名できます。[詳細](SECURITY.md#who-maintains-cozzle-and-for-how-long)。

セキュリティ上の脆弱性は、公開 Issue ではなく[セキュリティアドバイザリ](https://github.com/teamBuzzle/cozzle/security/advisories/new)で非公開に報告してください。[SECURITY.md](SECURITY.md) と [CONTRIBUTING.md](CONTRIBUTING.md) も参照してください。

プロジェクト文書: [ガバナンス](GOVERNANCE.md)、[行動規範](CODE_OF_CONDUCT.md)、[ロードマップ](ROADMAP.md)、[アーキテクチャ](docs/ARCHITECTURE.md)、[保証ケース](docs/ASSURANCE_CASE.md)。

## ライセンス

MIT。[LICENSE](LICENSE) を参照してください。cozzle に含まれるオープンソースソフトウェアのライセンスは、ダウンロードしたファイル内の `THIRD-PARTY-NOTICES.txt` にあります。

Claude Code、Codex などの製品名は、それぞれの所有者の商標です。cozzle はこれらの所有者と提携関係にありません。
