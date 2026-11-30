[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | **Deutsch** | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="cozzle-Symbol"></p>

# cozzle

cozzle ist eine agentische Entwicklungsumgebung (ADE, Agentic Development Environment): ein einziges natives Fenster, in dem du und deine Coding-Agenten (Claude Code und Codex) Terminals, einen Browser, die Git-Historie und Dateien gemeinsam nutzen. Entwickelt wird es vom Team Buzzle in Rust mit [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo.gif" alt="Ein Agent markiert einen überlaufenden Button auf der Seite, behebt ihn und prüft ihn"></p>

## Auf einen Blick

- **Agenten nutzen den Browser, den du siehst.** Claude Code und Codex öffnen Seiten, klicken, füllen Formulare aus, lesen Konsole und Netzwerk und zeichnen Rahmen und Beschriftungen auf die Seite, alles im Browser-Tab vor dir.
- **Ein git worktree pro Agent.** Starte Claude Code, Codex oder ein Terminal aus der Seitenleiste in einem eigenen Worktree und hol die Arbeit mit **Mergen und Worktree schließen** zurück. Agenten machen dasselbe mit `cozzle worktree`.
- **Für mehrere Agenten gleichzeitig gemacht.** Teile die Ansicht in Bereiche. Der Tab eines Agenten, der auf dich wartet, bekommt einen gelben Rahmen, Tabs zeigen ihre ungelesenen Benachrichtigungen, und **Wartet auf dich** steht oben in den Benachrichtigungen.
- **Berechtigungsabfragen beantworten, ohne das Terminal zu suchen.** Berechtigungsanfragen und Fragen von Claude Code erscheinen als Karte; klicke **Erlauben**, **Ablehnen** oder eine Option, oder nutze die Buttons der Systembenachrichtigung.
- **Sitzungen kommen zurück.** Öffne cozzle erneut, und Workspaces, Tabs, Bereiche und Browser-Adressen sind wieder da; Agenten machen dort weiter, wo sie waren (`claude --resume`, `codex resume`). Beendest du mit **Im Hintergrund weiterlaufen**, laufen die Terminals weiter.
- **Plan-Limits und Kontext in der Statusleiste.** 5-Stunden- und Wochenlimits und der verbleibende Kontext jedes laufenden Agenten, lokal aus der Statuszeile von Claude Code gelesen.
- **Nativ, lokal zuerst, MIT.** Rust + gpui, die Ghostty-Terminal-Engine und die Web-Ansicht des Systems. Kein Konto, kein cozzle-Server, keine Telemetrie.

<table>
  <tr>
    <td><img src="assets/screenshots/main-window.png" alt="Terminal, Dateibaum und Statusleiste"></td>
    <td><img src="assets/screenshots/graph-tab.png" alt="Git-Graph-Tab"></td>
  </tr>
</table>

## Installation

macOS (Apple Silicon und Intel). Im Terminal ausführen (empfohlen):

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

Das Skript lädt die neueste Version, prüft sie mit `SHA256SUMS.txt` und legt `cozzle.app` in `/Applications` (oder `~/Applications`). Bei einer neuen Version zeigt cozzle **Jetzt aktualisieren** (지금 업데이트) und aktualisiert sich auf dieselbe Weise.

Mit Homebrew:
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

Du kannst auch die `.dmg` unter [Releases](https://github.com/teamBuzzle/cozzle/releases) laden. Die App ist nicht mit einer Apple Developer ID signiert, daher blockiert macOS den ersten Start, und ab macOS 15 hilft Rechtsklick → Öffnen nicht mehr. Der Installationsbefehl oben umgeht das, weil er das Quarantäne-Attribut des Downloads entfernt. Mit der `.dmg` versuchst du cozzle einmal zu öffnen, gehst dann zu Systemeinstellungen → Datenschutz & Sicherheit und klickst auf **Dennoch öffnen**, oder du führst `xattr -dr com.apple.quarantine /Applications/cozzle.app` aus.

Linux (x86_64 und aarch64; glibc 2.39 oder neuer, etwa Ubuntu 24.04, mit WebKitGTK 4.1): Derselbe Befehl legt `cozzle` und `cozzle-cli` in `~/.local/bin` und einen Menüeintrag in `~/.local/share/applications` ab. Zum Aktualisieren erneut ausführen; unter Linux bietet die Update-Karte **Herunterladen** für das neue `.tar.gz` an.

Windows (x86_64): `cozzle-<Version>-windows-x86_64.zip` von [Releases](https://github.com/teamBuzzle/cozzle/releases) herunterladen, entpacken und `cozzle.exe` starten. Die Programme sind nicht codesigniert, daher kann SmartScreen beim ersten Start warnen (Weitere Informationen → Trotzdem ausführen).

## Funktionen

**Agenten parallel** ([Details](docs/wiki/Workspaces-and-Tabs.md))
- Öffne mehrere Projektordner als Workspaces. Jeder Workspace hat eigene Tabs: Terminal, Browser, Git-Graph und Dateieditor.
- Ein git worktree pro Agent: Rechtsklick auf den Workspace eines Repositorys → **Neuer Worktree: Claude Code**, **Neuer Worktree: Codex** oder **Neuer Worktree: Terminal**. Der Worktree öffnet sich als Workspace unter seinem Repository und zeigt seinen Branch und die nicht committeten Änderungen. **Mergen und Worktree schließen** merged den Branch in den aktuellen Branch des Repositorys, entfernt den Worktree und löscht den Branch; erzwungen wird nichts, und bei Konflikten hält es an und öffnet den Git-Graphen. Agenten nutzen `cozzle worktree new|list|merge|remove`.
- Geteilte Ansicht: Die Mitte jedes Workspaces lässt sich in Bereiche teilen, jeder mit eigener Tableiste. `⌘D` / `⇧⌘D` öffnen ein Terminal rechts oder unten, `⌥⌘←` / `⌥⌘→` wechseln zwischen Bereichen, `⌘\` teilt oder vereint die Ansicht, und ein Tab, den du an den Rand eines Bereichs ziehst, teilt ihn auf dieser Seite.
- Die Befehlspalette (`⇧⌘P`) führt jede Aktion über ihren Namen aus.

**Agenten und Hinweise** ([Details](docs/wiki/AI-Agents.md))
- Wenn du `claude` oder `codex` in einem cozzle-Terminal (zsh, bash oder sh) startest, übergibt cozzle dem Agenten die Anleitung zur cozzle-CLI (eine kurze Notiz und ein Plugin mit dem Skill `cozzle` über `--plugin-dir` bei Claude Code; eine kurze Notiz in `developer_instructions` bei Codex, der Skill lässt sich in den Einstellungen installieren). So weiß der Agent, dass er Browser, Terminals und Editor steuern kann. Unterbefehle wie `claude mcp` oder `codex login` bleiben unverändert.
- Die Zeile jedes Agenten in der Seitenleiste zeigt seinen Branch und seinen Zustand: **Arbeitet**, **Wartet auf Eingabe** oder **Fertig**. Ein Tab, der auf dich wartet, hat einen gelben Rahmen, bis du ihn ansiehst.
- Benachrichtigungen: ein beendeter Turn von Claude Code (mit der ersten Zeile seiner letzten Antwort), Berechtigungsanfragen, Terminal-Benachrichtigungen und `cozzle notify` von Agenten. Für Tabs, die du gerade nicht ansiehst, kommen sie auch als Systembenachrichtigung. Jeder Tab zeigt seine ungelesenen, und **Wartet auf dich** sammelt offene Anfragen ganz oben.
- Berechtigungskarte: Wenn Claude Code eine Berechtigung, eine Antwort oder die Freigabe eines Plans braucht, zeigt eine Karte den Befehl, die Datei oder die Optionen. **Erlauben**, **Für Sitzung erlauben**, **Ablehnen** oder eine Option werden für dich in diesem Terminal beantwortet. Unter macOS hat die Benachrichtigung selbst **Erlauben** und **Ablehnen**.
- Subagenten und Agenten-Teams: Subagenten (das Agent-Tool von Claude Code, `spawn_agent` von Codex) stehen unter dem Tab, der sie gestartet hat; ein Klick öffnet ihr Live-Protokoll, schreibgeschützt, in einem Bereich neben dem Lead. Teammitglieder eines Agenten-Teams öffnen sich als Terminal-Tabs neben dem Lead statt in tmux-Panes.
- Die Statusleiste zeigt für jeden laufenden Agenten das Modell, den verbleibenden Kontext und die Plan-Limits (5 Stunden, wöchentlich, wöchentlich pro Modell und Zusatznutzung).
- Das Agent-Panel zeigt die Claude-Code- und Codex-Konfiguration des Workspaces (CLAUDE.md, AGENTS.md, Skills, Regeln, Befehle, Agenten, MCP, Plugins) und im Tab Sitzungen die letzten Sitzungen zum Fortsetzen.
- Andere Terminal-Agenten (Gemini CLI, GitHub Copilot CLI, Qwen Code, Goose, Amp, Cursor CLI, Kiro CLI, Aider, Crush, OpenCode) bekommen Tab-Namen, „Arbeitet“ und „Wartet“ aus ihren eigenen Benachrichtigungen oder der Glocke sowie Sitzungswiederherstellung, wo sie eine dokumentieren ([Details](docs/wiki/AI-Agents.md#other-terminal-agents)).
- Sitzungswiederherstellung: Nach Beenden und erneutem Öffnen von cozzle sind Workspaces, Tabs, Bereiche und Browser-Adressen wieder da, und laufende Agent-Sitzungen werden fortgesetzt (`claude --resume`, `codex resume`).
- Wach halten: Solange ein Agent arbeitet, verhindert cozzle den Ruhezustand (`caffeinate` unter macOS, `systemd-inhibit` unter Linux). Abschaltbar.
- Berechtigungsabfragen überspringen: ein Schalter, der Claude Code mit `--permission-mode bypassPermissions` und Codex mit `--dangerously-bypass-approvals-and-sandbox` startet. **Er ist standardmäßig aus**; du kannst ihn in den Einstellungen einschalten. Er gilt nur für Befehle, die du im Terminal eintippst (siehe [Warum Unternehmen cozzle vertrauen können](#enterprise)).

**Terminal** ([Details](docs/wiki/Terminal.md))
- Terminal-Tabs laufen auf der Ghostty-Terminal-Engine (über `gpui-cn`) und können Schrift und Farben aus deiner Ghostty-Konfiguration übernehmen.
- Terminals laufen in einem kleinen Hintergrund-Host, sodass Shells und Agenten weiterlaufen, wenn cozzle für ein Update neu startet. Beendest du cozzle, während Agenten arbeiten, fragt es: **Alles beenden und schließen** oder **Im Hintergrund weiterlaufen**.
- Suche im Terminal (`⌘F`), einstellbare Schriftgröße und die macOS-Zeilenbearbeitungstasten (`⌘←`, `⌘→`, `⌘⌫`, `⌥←`, `⌥→`, `⌥⌫`), übersetzt in das, was die Shell versteht.

**Browser** ([Details](docs/wiki/Browser.md))
- Browser-Tabs nutzen die Web-Ansicht des Betriebssystems (WKWebView unter macOS). Einmal anmelden, und alle Tabs bleiben angemeldet.
- Die Adressleiste öffnet Webadressen, lokale Dateien (`/pfad`, `~/pfad`, `file:///…`) und Suchen mit der Suchmaschine, die du in den Einstellungen wählst.
- Viewport-Vorgaben: Anpassen, Mobil 390×844, Tablet 820×1180, PC 1440×900, TV 1920×1080.
- Web-Inspektor sowie Konsole, Netzwerk, Speicher, Cookies und Performance, die Agenten abfragen können.
- Agenten können Rahmen, Hervorhebungen, Pfeile und Beschriftungen über die Seite zeichnen, um dir zu zeigen, was sie meinen. Die Zeichnungen blockieren keine Klicks und scrollen mit.
- Gespeicherte Logins legen das Passwort nur im macOS-Schlüsselbund ab; Agenten können sie auf genau dieser Website ausfüllen, sehen das Passwort aber nie. Erweiterungen (macOS 15.4 oder neuer) und Benutzerskripte installierst nur du.

**Git** ([Details](docs/wiki/Git-Graph.md))
- Git-Graph-Tab: Commit-Spuren, Branch- und Tag-Spalten, Suche und Commit-Details. Eine Werkzeugleiste für Fetch, Pull, Push, Branch und Stash sowie Kontextmenüs zum Auschecken, Anlegen von Branches und Tags, Cherry-Pick, Revert, Merge, Rebase, Squash, Verwerfen von Commits, Bearbeiten von Nachrichten und Vergleichen von Commits.
- Konflikte: Eine Leiste zeigt die Operation und die Dateien mit Konflikten, mit **Aktuell übernehmen**, **Eingehend übernehmen** und **Beide übernehmen** pro Datei oder pro Konflikt. Destruktive Aktionen (Hard Reset, Force Push, Löschen eines Branches oder Tags) fragen vorher nach.
- Panel Quellcodeverwaltung: Änderungen pro Repository, Stagen, Unstagen und Verwerfen, Commit (`⌘↩`), **Commit und Push**, **Commit und Sync** und Ändern des letzten Commits.
- Avatare der Autoren im Graphen (was genau gesendet wird, steht unter [Netzwerkzugriffe](#network-access)).

**Dateien und Suche** ([Details](docs/wiki/Side-Panels.md))
- Dateibaum mit Git-Status und einem Kontextmenü zum Anlegen, Umbenennen, Verschieben, Kopieren und Löschen (in den Papierkorb) innerhalb des Workspaces.
- **KI bearbeitet** unter dem Baum listet die Dateien, die Claude Code oder Codex gerade bearbeitet haben.
- Editor-Tabs mit Syntaxhervorhebung für Rust, TypeScript/TSX, JavaScript, Python, Go, HTML, CSS, JSON, TOML, YAML, Markdown und Bash sowie Sprachserver (Vervollständigung, Gehe zu Definition, Fehlermarkierungen) in Ordnern, denen du vertraust. Speichern mit `⌘S`.
- Suchpanel: Groß-/Kleinschreibung, ganzes Wort und reguläre Ausdrücke, Globs zum Ein- und Ausschließen und Ersetzen im ganzen Workspace (verfolgte und unverfolgte Dateien, auch außerhalb von Git).

**Datenschutz**: Alles läuft auf deinem Rechner, ohne Telemetrie. Jede Netzwerkanfrage von cozzle steht unter [Warum Unternehmen cozzle vertrauen können](#enterprise).

**Parallele Agenten mit Worktrees**
- Rechtsklick auf ein Repository und **Mit mehreren Agenten versuchen…** (oder `cozzle worktree new --agent claude --count 3 --prompt "<Aufgabe>"`): Jeder Agent bekommt einen eigenen Git-Worktree und Branch und startet mit derselben Aufgabe.
- **Nebeneinander vergleichen** zeigt pro Worktree eine Spalte mit den Änderungen seit dem Basis-Branch und einer Vorschau seines Dev-Servers; **Diese Datei übernehmen** kopiert eine einzelne Datei.
- **Diesen mergen und die anderen schließen** behält das beste Ergebnis. Bis zu 4 Agenten pro Lauf und 8 pro Repository; nichts wird erzwungen.

## cozzle-CLI für Agenten

In einem cozzle-Terminal steuert der Befehl `cozzle` die App. Agenten bekommen die vollständige Anleitung automatisch ([`src/agent_guide.md`](src/agent_guide.md)); du kannst sie mit `cozzle guide` anzeigen.

```sh
cozzle browser open http://localhost:3000   # im gemeinsamen Browser-Tab öffnen und auf das Laden warten
cozzle browser snapshot                     # klickbare Elemente mit Refs (e1, e2, ...)
cozzle browser click e3
cozzle browser fill e5 "hello@example.com"
cozzle browser draw box e7 --label "Dieser Button läuft über"
cozzle browser console                      # Konsolenausgabe und JS-Fehler
cozzle tab new terminal --name dev --run "pnpm dev"
cozzle tab read 4 --lines 40
cozzle open src/main.rs --line 42           # Datei in einem Editor-Tab zeigen
cozzle notify "Fertig" "Tests laufen durch"
```

Die Ausgabe ist [TOON](https://github.com/toon-format/toon), eine kompakte JSON-Notation, die Tokens spart. Fehler gehen mit Exit-Code 1 nach stderr. `cozzle tab list` gibt zum Beispiel Folgendes aus:

```
[2]{id,workspace,kind,title,cwd,active}:
  3,1,terminal,zsh,/Users/me/app,true
  4,1,browser,"localhost:3000",/Users/me/app,false
```

## Tastenkürzel

| Aktion | macOS |
|---|---|
| Befehlspalette | `⇧⌘P` |
| Neuer Terminal- / Browser- / Git-Graph-Tab | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Tab schließen / umbenennen | `⌘W` / `F2` |
| Rechts / unten mit neuem Terminal teilen | `⌘D` / `⇧⌘D` |
| Bereiche teilen oder zusammenführen / vorheriger oder nächster Bereich | `⌘\` / `⌥⌘←`, `⌥⌘→` |
| Nächster / vorheriger Tab | `⇧⌘]` / `⇧⌘[` (auch `⌃⇥` / `⌃⇧⇥`) |
| Zu Tab 1–10 / Workspace 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Neuer Workspace / schließen | `⌘N` / `⇧⌘W` |
| Linke Seitenleiste / rechtes Panel ein-/ausblenden | `⌘B` / `⌥⌘B` |
| Dateien / Versionsverwaltung / Suche / Agent | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Benachrichtigungen / alle löschen | `⇧⌘N` / `⌥⌘K` |
| Einstellungen | `⌘,` |
| Commit / Push | `⌘↩` / `⌥⌘P` |
| Browser: Adressleiste / neu laden / zurück / vor | `⌘L` / `⌘R` / `⌘[` / `⌘]` |
| Browser: Viewport-Größe wechseln | `⇧⌘M` |
| Datei speichern | `⌘S` |
| Im Terminal suchen / nächstes oder vorheriges Suchergebnis | `⌘F` / `F4`, `⇧F4` |

Tab duplizieren findest du in der Befehlspalette.

Unter Linux und Windows wird `⌘` zu `Ctrl`, und Buchstabentasten bekommen einen zusätzlichen Modifier, damit Shell-Tasten wie `Ctrl+W` und `Ctrl+L` weiter funktionieren. Das Einstellungspanel zeigt die genauen Tasten für dein System.

<a id="enterprise"></a>
## Warum Unternehmen cozzle vertrauen können

**Lokal zuerst.** cozzle läuft vollständig auf deinem Rechner. Es gibt kein cozzle-Konto und keinen cozzle-Server, und weder Code noch Dateien, Terminalausgaben oder Prompts werden irgendwohin hochgeladen. Was deine Agenten an ihre eigenen Anbieter schicken, bleibt zwischen dir und diesen Tools; cozzle leitet es weder weiter noch protokolliert es.

**Keine Telemetrie.** Der Quellcode von cozzle enthält keine Analytics, kein Nutzungs-Tracking und kein Crash-Reporting. Du kannst das selbst prüfen: Alle ausgehenden Anfragen sind unten aufgeführt.

<a id="network-access"></a>
**Netzwerkzugriffe, vollständig.** Abgesehen von Seiten, die du (oder ein Agent) in einem Browser-Tab öffnest, stellt cozzle nur diese Anfragen:

| Wann | Anfrage | Was gesendet wird |
|---|---|---|
| Ein Git-Graph-Tab zeigt Commit-Autoren | Avatarbild von Gravatar (`gravatar.com/avatar/<md5>`). Für Adressen unter `users.noreply.github.com` von GitHub (`avatars.githubusercontent.com`, `github.com`). Liegt `origin` des Repositorys auf github.com, zuerst `GET https://api.github.com/repos/<owner>/<repo>/commits`, um den GitHub-Avatar des Autors zu finden | Gravatar: nur der MD5-Hash der Autor-E-Mail. GitHub-noreply: die Benutzer-ID oder der Login, die in der Adresse ohnehin öffentlich sind. GitHub-API: Repository-Name und Commit-Hashes, nie die E-Mail und kein Anmelde-Token. Bilder werden in `~/.cache/cozzle/avatars` zwischengespeichert. „Kein Bild“ wird einen Tag lang gemerkt, Netzwerkfehler nicht. |
| Du tippst in die Adressleiste etwas, das keine Adresse ist | Suche mit der Suchmaschine aus Einstellungen → Browser → Suchmaschine: Google (Standard), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE oder UOL | Nur der eingegebene Text |
| cozzle sucht nach einer neuen Version: 10 Sekunden nach dem Start, danach alle 6 Stunden und wenn du im Menü „업데이트 확인…“ (Nach Updates suchen) wählst | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Jetzt aktualisieren** lädt dann das Release-Zip und `SHA256SUMS.txt` von `github.com`, `release-assets.githubusercontent.com` und `objects.githubusercontent.com`. In einem aus dem Quellcode gebauten Programm führt **Installieren** stattdessen `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` in einem sichtbaren Terminal-Tab aus; das lädt das Skript von `raw.githubusercontent.com` und danach die oben genannten Release-Dateien. | Nichts. Keine Anmeldedaten, nur der Header `User-Agent: cozzle/<Version>`. Um die automatische Prüfung abzuschalten, schalte Einstellungen → Allgemein → „업데이트 자동 확인“ (Automatisch nach Updates suchen) aus oder setze `"updateCheck": false` in `~/.config/cozzle/settings.json`. Eine Workspace-Einstellungsdatei kann sie weder ein- noch ausschalten. |

**Die Claude-Nutzung braucht kein Netzwerk.** cozzle liest weder dein Anmelde-Token von Claude Code noch den Schlüsselbund und ruft keine Nutzungs-API auf. Wenn du `claude` in einem cozzle-Terminal startest, hängt cozzle `--settings` an, das den Statuszeilen-Befehl auf `cozzle-cli statusline` setzt. Dieser Befehl speichert das Statuszeilen-JSON von Claude Code (Modell, Kontext, Plan-Limits) in `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json` (Modus 0600; Dateien, die älter als 7 Tage sind, werden gelöscht). Danach führt er deinen eigenen Statuszeilen-Befehl aus, aber nur einen aus der verwalteten Richtlinie oder deiner `~/.claude/settings.json`, nie einen aus der `.claude/settings*.json` eines Projekts. Die Codex-Nutzung wird aus dem Codex-Sitzungsprotokoll gelesen.

**Die CLI ist lokal und eng begrenzt.** Beim Start lauscht cozzle nur auf `127.0.0.1`, auf einem zufälligen freien Port, und erzeugt aus der Zufallsquelle des Betriebssystems ein zufälliges Token mit 48 Zeichen. Adresse und Token werden nur an Terminals übergeben, die cozzle öffnet, und zwar per Umgebungsvariablen. Anfragen ohne passendes Token werden abgelehnt, und die Anfragegröße ist begrenzt. Der `cozzle`-Link liegt in einem benutzereigenen Verzeichnis mit den Rechten `0700`, nicht in einem gemeinsamen Temp-Ordner.

**Was cozzle auf der Festplatte speichert.** Einstellungen und Wiederherstellungsstand liegen in `~/.config/cozzle/` (`settings.json`, `session.json`, installierte Erweiterungen und User-Skripte). cozzle schreibt niemals deine Claude- oder Codex-Tokens oder Schlüssel. Von im Browser gespeicherten Logins liegen nur Website, Benutzername und Notiz in `~/.config/cozzle/logins.json`; Passwörter und Geheimnisse für die Zwei-Faktor-Anmeldung kommen ausschließlich in den macOS-Schlüsselbund, als eigene Einträge von cozzle mit dem Dienstnamen `Cozzle Browser Login`. Wie jeder Browser behält der Browser-Tab Cookies und Website-Daten, damit du angemeldet bleibst: im Web-View-Speicher des Betriebssystems und, nur für Sitzungscookies, in `~/.config/cozzle/browser-session-cookies.plist` (nur für dich lesbar, Modus 600). Einstellungen → Browser → Erweitert → Websitedaten → „Löschen…“ entfernt beides. Avatare werden in `~/.cache/cozzle/avatars` zwischengespeichert.

**Du bestimmst die Berechtigungen der Agenten.** Das Überspringen von Berechtigungsabfragen ist standardmäßig aus. Um Freigaben zu überspringen, schalte den Schalter in den Einstellungen ein oder setze `"bypassPermissions": true` in `~/.config/cozzle/settings.json`. Das gilt ab dem nächsten Start von Claude Code oder Codex und nur für im Terminal eingetippte Befehle (nicht für `claude -p` oder `codex exec`, die ein Agent startet). Selbst übergebene Flags haben immer Vorrang.

**Zurückhaltende Git-Aktionen.** Der Git-Graph fragt vor einem Hard-Reset, einem Force-Push und jedem Löschen eines Branches oder Tags nach. Force-Push nutzt nur `--force-with-lease`, und beim Löschen eines nicht gemergten Branches warnt er, dass dessen Commits verloren gehen. Branch-, Tag- oder eingegebene Namen, die mit `-` beginnen, werden abgelehnt, damit Git sie nicht als Optionen liest.

**Open Source, prüfbar.** cozzle steht unter der MIT-Lizenz. Die gesamte App ist eine einzige Rust-Codebasis, die du selbst lesen, bauen und prüfen kannst.

**Freizügige Lizenz, ohne Haken für den Firmeneinsatz.** cozzle steht unter der [MIT-Lizenz](LICENSE). Unternehmen dürfen es intern oder kommerziell nutzen, ändern und weitergeben – ohne Gebühren, Registrierung oder Platzlizenzen. Es gibt kein Copyleft: Wer cozzle nutzt oder für sein Team anpasst, muss eigenen Code nie veröffentlichen. Einzige Bedingung ist, den Copyright- und Lizenzhinweis in Kopien von cozzle zu behalten. Wie jede MIT-Software wird es ohne Gewährleistung bereitgestellt. Auch die Rust-Abhängigkeiten stehen unter freizügigen Lizenzen (MIT, Apache-2.0, BSD, ISC, Zlib u. Ä.); einige wenige unter MPL-2.0, die nur für Änderungen an diesen Dateien gilt, und keine ist reine GPL. Mit `cargo metadata` lassen sie sich auflisten.

## Aus dem Quellcode bauen

Benötigt wird eine aktuelle stabile Rust-Toolchain (Edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # baut target/release/cozzle und target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # Ordner als Workspaces öffnen; ohne Argument wird die letzte Sitzung wiederhergestellt
```

macOS-App-Bundle:

```sh
cargo install cargo-bundle
cargo bundle --release                       # target/release/bundle/osx/cozzle.app
cp target/release/cozzle-cli target/release/bundle/osx/cozzle.app/Contents/MacOS/
```

Die `cozzle`-CLI steht in cozzle-Terminals nur zur Verfügung, wenn `cozzle-cli` neben der App-Binärdatei liegt – daher der Kopierschritt.

## Plattformunterstützung

- **macOS**: die Hauptplattform. cozzle wird auf macOS entwickelt und täglich genutzt.
- **Linux und Windows**: Releases enthalten ein Linux-Tarball (x86_64, aarch64) und ein Windows-Zip (x86_64), diese Builds werden aber noch nicht regelmäßig getestet, und einige Funktionen gibt es nur unter macOS (zum Beispiel das Ausfüllen gespeicherter Browser-Logins und das Ersetzen der App an Ort und Stelle beim Update). Die Agent-Integration setzt zsh, bash oder sh voraus.
- Die Oberfläche gibt es auf Deutsch, Englisch, Koreanisch, Japanisch, vereinfachtem Chinesisch, Spanisch, brasilianischem Portugiesisch und Französisch. Du wählst sie unter Einstellungen → Allgemein → Sprache; standardmäßig folgt sie der Systemsprache.

## Mitwirken / Feedback

cozzle wird vom Team Buzzle entwickelt; Pull Requests von außerhalb des Teams werden nicht angenommen (sie werden automatisch geschlossen). Helfen kannst du über Issues: [Eröffne eines](https://github.com/teamBuzzle/cozzle/issues/new/choose) als Fehlerbericht, Feature-Wunsch oder Frage. Fragen dürfen in jeder Sprache gestellt werden. Anleitungen findest du im [Wiki](https://github.com/teamBuzzle/cozzle/wiki).

Sicherheitslücken meldest du bitte vertraulich über ein [Security Advisory](https://github.com/teamBuzzle/cozzle/security/advisories/new), nicht in einem öffentlichen Issue. Siehe [SECURITY.md](SECURITY.md) und [CONTRIBUTING.md](CONTRIBUTING.md).

## Lizenz

MIT. Siehe [LICENSE](LICENSE).
