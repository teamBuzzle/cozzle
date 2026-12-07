[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | **Deutsch** | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="cozzle-Symbol"></p>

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

cozzle ist eine agentische Entwicklungsumgebung (ADE, Agentic Development Environment): ein einziges natives Fenster, in dem du und deine Coding-Agenten (Claude Code und Codex) Terminals, einen Browser, die Git-Historie und Dateien gemeinsam nutzen. Entwickelt wird es vom Team Buzzle in Rust mit [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="Ein Agent markiert einen überlaufenden Button auf der Seite, behebt ihn und prüft ihn; mehrere Agenten zeigen ihren Status nebeneinander; eine Berechtigungsanfrage wird über eine Karte beantwortet"></p>

## Auf einen Blick

- **Agenten nutzen den Browser, den du siehst.** Claude Code und Codex öffnen Seiten, klicken, füllen Formulare aus, lesen Konsole und Netzwerk und zeichnen Rahmen und Beschriftungen auf die Seite, alles im Browser-Tab vor dir.
- **Eine Aufgabe mit mehreren Agenten probieren, dann vergleichen.** Jeder Agent arbeitet in seinem eigenen git worktree. **Mit mehreren Agenten versuchen…** startet sie mit derselben Aufgabe, **Nebeneinander vergleichen** zeigt die Ergebnisse in Spalten, und **Diesen mergen und die anderen schließen** behält das beste.
- **Für mehrere Agenten gleichzeitig gemacht.** Teile die Ansicht in Bereiche. Der Tab eines Agenten, der auf dich wartet, bekommt einen gelben Punkt, Tabs zeigen ihre ungelesenen Benachrichtigungen, und **Wartet auf dich** steht oben in den Benachrichtigungen.
- **Berechtigungsabfragen beantworten, ohne das Terminal zu suchen.** Berechtigungsanfragen und Fragen von Claude Code sowie Berechtigungsanfragen von Qwen Code, GitHub Copilot CLI und OpenCode erscheinen als Karte; klicke **Erlauben**, **Ablehnen** oder eine Option, springe mit **Zum Terminal** zum Tab, oder nutze die Buttons der Systembenachrichtigung.
- **Code direkt aus dem Editor an einen Agenten geben.** **Mit Agent beheben** bei einem Problem und **Agent fragen** bei einer Auswahl senden Code nur, wenn du klickst, und eine vorgeschlagene Änderung wird nur übernommen, wenn du zustimmst.
- **Sitzungen kommen zurück.** Öffne cozzle erneut, und Workspaces, Tabs, Bereiche und Browser-Adressen sind wieder da; Agenten machen dort weiter, wo sie waren. Beendest du mit **Im Hintergrund weiterlaufen**, laufen die Terminals weiter.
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

Linux (x86_64 und aarch64; glibc 2.39 oder neuer, etwa Ubuntu 24.04, mit WebKitGTK 4.1): Derselbe Befehl legt `cozzle` und `cozzle-cli` in `~/.local/bin` und einen Menüeintrag in `~/.local/share/applications` ab. Zum Aktualisieren erneut ausführen; **Jetzt aktualisieren** auf der Update-Karte ersetzt beide Dateien ebenfalls an Ort und Stelle.

Windows (x86_64): `cozzle-<Version>-windows-x86_64.zip` von [Releases](https://github.com/teamBuzzle/cozzle/releases) herunterladen, entpacken und `cozzle.exe` starten. Die Programme sind nicht codesigniert, daher kann SmartScreen beim ersten Start warnen (Weitere Informationen → Trotzdem ausführen).

## Funktionen

Hier steht jede Funktion in einer Zeile. Befehle, Optionen und die Namen der Einstellungen findest du im [Wiki](docs/wiki/Home.md).

**Workspaces, Tabs und Bereiche** ([Details](docs/wiki/Workspaces-and-Tabs.md))
- Öffne mehrere Projektordner als Workspaces, jeder mit eigenen Tabs.
- **Remote-Ordner öffnen …** öffnet `benutzer@host:/pfad` über das `ssh` des Systems: Terminals und Agenten laufen auf diesem Host und verbinden sich nach einem Neustart wieder; Dateien-, Such- und Quellcodeverwaltungs-Panel und der Editor arbeiten über dieselbe Verbindung auf dem Server ([Details](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Remote-Ordner öffnen …** öffnet `benutzer@host:/pfad` über das `ssh` des Systems: Terminals und Agenten laufen auf diesem Host und verbinden sich nach einem Neustart wieder (Datei- und Git-Panels nur für lokale Ordner) ([Details](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Neuer Agent im Container** führt Claude Code oder Codex in `docker` oder `podman` aus und sieht nur den Workspace-Ordner: keinen Home-Ordner, keine SSH-Schlüssel, keine anderen Repositorys, alle Capabilities entzogen, die Anmeldung bleibt in einem Volume ([Details](docs/wiki/Agent-Containers.md)).
- Vier Arten von Tabs: Terminal, Browser, Git-Graph und Dateieditor.
- Teile die Ansicht in Bereiche, jeder mit eigener Tableiste; zieh einen Tab an den Rand eines Bereichs, um dort zu teilen, und zieh an einer Grenze, um die Größe zu ändern.
- Tabs umbenennen, umsortieren, duplizieren und schließen; das Symbol eines Tabs zeigt das Programm oder die Seite darin.
- **Tab-ID kopieren** im Kontextmenü eines Tabs oder in der Befehlspalette kopiert die Nummer, die Agenten verwenden, damit du „steuere Tab 7“ sagen kannst; der Tooltip des Tabs zeigt sie auch.
- Die Befehlspalette führt jede Aktion über ihren Namen aus.
- Halte `⌘` ein paar Sekunden gedrückt, um die Tastenkürzel an Buttons und Tabs zu sehen.
- Die linke Seitenleiste und das rechte Panel lassen sich in der Breite ändern oder ausblenden.
- Sitzungswiederherstellung: Öffne cozzle erneut, und Workspaces, Tabs, Bereiche, Browser-Adressen und geöffnete Dateien sind wieder da.
- Animationen sind aus, wenn im System „Bewegung reduzieren“ aktiviert ist.

**Agenten parallel** ([Details](docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent))
- Ein git worktree pro Agent: Starte Claude Code, Codex oder ein Terminal über das Rechtsklick-Menü eines Repositorys in einem eigenen Worktree und Branch.
- Der Worktree öffnet sich als Workspace unter seinem Repository und zeigt seinen Branch und die nicht committeten Änderungen.
- **Mergen und Worktree schließen** holt den Branch ins Repository zurück und räumt auf; **Worktree schließen** behält den Branch.
- **Mit mehreren Agenten versuchen…** gibt dieselbe Aufgabe an bis zu vier Agenten, jeder in seinem eigenen Worktree.
- **Nebeneinander vergleichen** zeigt eine Spalte pro Versuch, mit dessen Änderungen und einer Vorschau seiner Seite.
- **Diese Datei übernehmen** kopiert eine einzelne Datei aus einem anderen Versuch.
- **Diesen mergen und die anderen schließen** behält den Versuch, den du auswählst.
- Nichts wird erzwungen: Bei einem Konflikt hält cozzle an und öffnet den Git-Graph, und nicht committete Arbeit wird nie ohne Nachfrage verworfen.
- Agenten können Worktrees mit der cozzle-CLI auch selbst anlegen und mergen.

**GitHub, GitLab, Gitea, Forgejo, Bitbucket** ([Details](docs/wiki/GitHub.md))
- Das Git-Panel zeigt den Pull Request des Branches mit Checks, Review-Entscheidung und offenen Kommentaren, über dein angemeldetes `gh`. **PR erstellen**, **Zusammenführen** (direkt bestätigt) und fehlgeschlagene Check-Logs oder Review-Kommentare mit einem Klick an den Agenten senden.
- **Issues** listet die offenen Issues des Repositorys; **Starten** legt einen Worktree an, öffnet einen Tab `#123` und startet deinen Agenten mit dem Issue. Mehr Issues als das Agentenlimit warten in einer Warteschlange.
- Dasselbe geht mit GitLab (gitlab.com und selbst gehostet) über dein angemeldetes `glab` und mit Gitea und Forgejo über `tea` (ohne Review-Kommentare und Logs). Bitbucket bekommt nur Links. Selbst gehostete Server werden am Namen oder an der Einstellung `gitHosts` erkannt; jeder andere Server ist einfaches git.

**Agenten und Hinweise** ([Details](docs/wiki/AI-Agents.md))
- Starte `claude` oder `codex` wie gewohnt in einem cozzle-Terminal; cozzle erklärt dem Agenten, wie er Browser, Terminals und Editor nutzt, ganz ohne Einrichtung.
- Die Tab-Zeile jedes Agenten zeigt seinen Branch und seinen Zustand: ein pulsierendes **Arbeitet**, **Wartet auf Eingabe** oder **Fertig**.
- Benachrichtigungen für abgeschlossene Durchgänge, Berechtigungsanfragen und Nachrichten von Agenten, in der App und als Systembenachrichtigung; ein Klick führt zum zugehörigen Tab.
- Systembenachrichtigungen lassen sich je Art abschalten (**Eingabe nötig**, **Antwort fertig**, **Fehler**), ebenso ihr **Ton** ([Details](docs/wiki/Settings.md#general)).
- Setzen mehrere Tabs dieselbe Claude-Code-Sitzung fort, bekommt nur der neueste Tab ihren Zustand und ihre Benachrichtigungen ([Details](docs/wiki/AI-Agents.md#subagents)).
- Jeder Tab zeigt, wie viele du noch nicht gelesen hast, und **Wartet auf dich** sammelt alle offenen Anfragen oben in den Benachrichtigungen.
- Berechtigungskarte: Beantworte eine Berechtigung, eine Frage oder eine Planfreigabe mit **Erlauben**, **Für Sitzung erlauben**, **Ablehnen** oder einer Optionszeile (bei Mehrfachauswahl mehrere ankreuzen und **Senden**); **Zum Terminal** öffnet den fragenden Tab, **×** schließt die Karte, und sie verschwindet, sobald die Anfrage irgendwo beantwortet ist. Unter macOS und Linux hat auch die Systembenachrichtigung die Buttons ([Details](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)).
- Subagenten stehen mit ihrem Zustand unter dem Tab, der sie gestartet hat: **Läuft**, **Wartet auf Eingabe**, **Fertig**, **Fehlgeschlagen**, **Abgebrochen** oder **Unbekannt**; ein Klick zeigt ihr Live-Protokoll, nur lesbar, neben dem Hauptagenten ([Details](docs/wiki/AI-Agents.md#subagents)).
- Mitglieder eines Agenten-Teams öffnen sich als Terminal-Tabs neben ihrem Lead.
- Agenten steuern jeden Tab über seine ID: in Terminals tippen, Tasten wie Strg+C senden, auf Ausgaben warten, ungespeicherten Text eines Editors lesen, speichern, neu laden und Tabs verschieben. Bevor ein Agent in einen Terminal-Tab tippt, den er nicht erstellt hat, fragt dich eine Karte: **Erlauben**, **Für diesen Tab erlauben** oder **Ablehnen** ([Details](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)).
- Die Statusleiste zeigt Modell, verbleibenden Kontext und Plan-Limits jedes laufenden Agenten (5 Stunden, Woche, Woche pro Modell und Zusatznutzung).
- Das Agent-Panel zeigt, was Claude Code und Codex im Workspace laden: Regeln, Skills, Subagenten, Befehle, MCP-Server und Hooks.
- Die Sitzungsliste zeigt die letzten Sitzungen; **Diese Sitzung fortsetzen** macht mit einer weiter.
- Nach einem Neustart setzen Agenten, die liefen, ihre Sitzung im selben Tab fort.
- Wach bleiben: Der Rechner geht nicht in den Ruhezustand, solange ein Agent arbeitet.
- Berechtigungsabfragen überspringen: ein optionaler Schalter, standardmäßig aus.
- Andere Terminal-Agenten: Gemini CLI, Qwen Code, GitHub Copilot CLI und OpenCode melden „Arbeitet“, „Wartet“ und „Fertig“ über Hooks, die cozzle ihnen beim Start übergibt, und Gemini CLI, Qwen Code und OpenCode zeigen zusätzlich Modell und Kontext in der Statusleiste. Goose, Amp, Aider, Cursor CLI, Kiro CLI und Crush bekommen Tab-Namen, „Arbeitet“ aus der Ausgabe und „Wartet“ aus ihren eigenen Benachrichtigungen oder der Glocke. Alle bekommen Sitzungswiederherstellung, wo sie eine dokumentieren; Berechtigungsanfragen von Qwen Code, GitHub Copilot CLI (im Standardmodus) und OpenCode erscheinen in der Karte mit **Erlauben** und **Ablehnen** und werden über ihre eigenen Hooks beantwortet, Gemini CLI, Codex und die übrigen im Terminal (**Zum Terminal**) ([Details](docs/wiki/AI-Agents.md#agent-support-levels)).

**Terminal** ([Details](docs/wiki/Terminal.md))
- Terminal-Tabs laufen auf der Ghostty-Terminal-Engine und können deine Ghostty-Schrift und -Farben verwenden.
- Terminals laufen weiter, wenn cozzle neu startet oder sich aktualisiert.
- Beendest du cozzle, während etwas läuft, wählst du **Alles beenden und schließen** oder **Im Hintergrund weiterlaufen**.
- Ein Tab heißt wie das Programm, das darin läuft, etwa Claude Code oder `npm run dev`.
- Text im Terminal suchen, auch im Scrollback.
- Ein Klick auf einen Link öffnet ihn im cozzle-Browser oder im Standardbrowser oder kopiert ihn.
- Füge ein Bild ein, damit Claude Code oder Codex es lesen; Dateien werden als Pfade eingefügt, und mehrzeiliges Einfügen fragt vorher nach.
- Rechtsklick-Menü: Kopieren, Einfügen, Leeren, Teilen und ein neues Terminal im selben Ordner.
- Einstellungen für Schrift, Größe, Farbschema, Cursor, Glocke, Scrollgeschwindigkeit und Scrollback ([Details](docs/wiki/Settings.md#terminal)).
- Die Zeilenbearbeitungstasten von macOS wie `⌘←` und `⌥⌫` funktionieren wie in anderen Apps.
- Vor dem Schließen eines Tabs mit laufendem Programm fragt cozzle nach.

**Browser** ([Details](docs/wiki/Browser.md))
- Browser-Tabs nutzen die Web-Ansicht des Betriebssystems; melde dich einmal an, und alle Tabs bleiben angemeldet, auch nach einem Neustart.
- Die Adressleiste öffnet Webadressen und lokale Dateien und sucht mit der Suchmaschine deiner Wahl.
- Gerätevorgaben: Anpassen, Mobil, Tablet, PC und TV; in einem schmalen Bereich scrollt die Leiste seitlich.
- Agenten klicken, tippen und lesen Seite, Konsole und Netzwerk in dem Tab, den du siehst.
- Agenten zeichnen Rahmen, Hervorhebungen, Pfeile und Beschriftungen auf die Seite, um dir zu zeigen, was sie meinen.
- Seitenwerkzeuge (WebMCP): Bietet eine Website Werkzeuge für KI-Agenten an, nutzen Agenten diese, statt sich durch die Seite zu klicken.
- Designmodus (macOS): Klicke auf ein Element der Seite und schreibe, was sich ändern soll; dein Agent erhält Selektor, Stile und einen Screenshot ([Details](docs/wiki/Browser.md#design-mode)).
- Dialoge der Seite (alert, confirm, prompt) erscheinen als Karte in ihrem Tab, sodass andere Tabs nutzbar bleiben (macOS).
- Downloads landen in deinem Downloads-Ordner.
- Gespeicherte Logins (macOS): Passwörter bleiben im Schlüsselbund, und Agenten füllen sie nur auf genau der passenden Website aus, ohne sie je zu sehen; standardmäßig fragt cozzle dich vorher; nach einer Anmeldung von Hand bietet eine Leiste an, das Passwort zu speichern oder zu aktualisieren ([Details](docs/wiki/Browser.md#saved-logins)).
- Passkeys bleiben bei dir: Nur du kannst eine Passkey-Anfrage starten, nie ein Agent (unter macOS braucht das einen Build mit Apples Passkey-Berechtigung, den die aktuellen Versionen nicht haben).
- Erweiterungen (macOS 15.4 oder neuer) und Benutzerskripte, nur von dir installiert.
- Web-Inspektor, Zoom, Startseite für neue Tabs und Drucken unter macOS.

**Git** ([Details](docs/wiki/Git-Graph.md))
- Git-Graph-Tab: Commit-Bahnen, Branch- und Tag-Labels, Avatare der Autoren, Suche, Commit-Details mit den geänderten Dateien und Spalten, deren Breite sich per Ziehen ändern lässt (in einem schmalen Tab scrollen Tabelle und Werkzeugleiste seitlich).
- Der Graph bleibt durch Fetch im Hintergrund aktuell.
- Symbolleiste: Fetch, Pull, Push, Branch veröffentlichen, Branch anlegen und Stash.
- Graph-Aktionen im Rechtsklick-Menü: auschecken, Branches und Tags anlegen, Cherry-Pick, Revert, Merge, Rebase, Reset, Squash, Commit entfernen, Nachricht bearbeiten, Commits vergleichen und beim Code-Host öffnen (GitHub, GitLab, Bitbucket, Gitea, Forgejo).
- Stashes erscheinen im Graph: anwenden, poppen, anzeigen, einen Branch daraus erstellen oder verwerfen.
- Konfliktleiste: zeigt den Vorgang und die Dateien mit Konflikten, mit **Aktuell übernehmen**, **Eingehend übernehmen** und **Beide übernehmen** pro Datei oder pro Konflikt.
- Konflikte mit eindeutiger Antwort werden für dich gelöst, und eine einmal getroffene Lösung wird wiederverwendet.
- Aktionen, bei denen Arbeit verloren geht (Hard-Reset, Force-Push, Löschen eines Branches oder Tags), fragen vorher nach.
- Panel Versionskontrolle: Änderungen pro Repository ansehen; stagen, unstagen, verwerfen, committen, **Commit und Push**, **Commit und Sync**, Amend, Branch wechseln und Stash.
- Kommentiere Zeilen einer Änderung in diesem Panel und schicke die Kommentare mit **Senden** an den Agenten, der die Datei zuletzt bearbeitet hat ([Details](docs/wiki/Side-Panels.md#source-control)).

**Dateien und Editor** ([Details](docs/wiki/File-Editor.md))
- Dateibaum mit Git-Statusfarben und einem Rechtsklick-Menü zum Anlegen, Umbenennen, Verschieben, Kopieren und Löschen (in den Papierkorb).
- **KI bearbeitet** unter dem Baum listet die Dateien, die ein Agent gerade bearbeitet oder eben bearbeitet hat, mit dem Namen des Agenten.
- Editor-Tabs mit Syntaxhervorhebung für 35 Sprachen, darunter TypeScript, Python, Go, Rust, Java, Swift, C/C++, Dart, Vue und Dockerfile.
- Optionale Vim-Tasten: Normal-, Einfüge- und Visual-Modus, Operatoren mit Bewegungen und Textobjekten, Zähler, Wiederholen mit `.`, Register und `:w`/`:q` ([Details](docs/wiki/File-Editor.md#vim-keys)).
- **Checkpoints** unter dem Baum: Die Dateien jedes Agent-Durchlaufs werden getrennt vom Git-Verlauf gesichert; sieh, was sich seitdem geändert hat, oder setze die Dateien darauf zurück.
- Bearbeiten: mehrere Cursor und Spaltenauswahl, Auswahl nach Syntax erweitern, Gehe zu Datei, Gehe zu Symbol, Zurück und Vorwärts sowie Änderungsbalken gegenüber dem letzten Commit mit **Änderung zurücksetzen**.
- Sprachserver: Vervollständigung, Typ- und Signaturkarten, Gehe zu Definition, Referenzen und Implementierungen finden, Umbenennen über mehrere Dateien mit Vorschau, Formatieren (auch beim Speichern) und Arbeitsbereichssymbole, alles im Kontextmenü und in der Befehlspalette.
- Die schwerste Arbeit gibst du an den Agenten neben dem Editor: **Agent fragen**, **Mit Agent beheben** oder Claude Code und Codex in einem Terminal.
- Debugger für Python (debugpy) sowie C, C++, Rust und Swift (lldb-dap): Haltepunkte mit Bedingungen, Einzelschritte, Aufrufliste, Variablen, Überwachungsausdrücke und eine Debugkonsole ([Details](docs/wiki/File-Editor.md#debugger)).
- Große Dateien: bis 20 MB bearbeitbar und bis 50 MB schreibgeschützt; bei großen Dateien sind Zeilenumbruch und Sprachserver aus, damit das Tippen nicht langsam wird ([Details](docs/wiki/File-Editor.md)).
- Probleme stehen direkt in der Zeile, farbig nach Schweregrad, mit der Meldung am Zeilenende.
- Ein Problemzähler in der Ecke; `F8` und `⇧F8` springen zum nächsten und vorherigen Problem.
- Schnellkorrekturen für ein Problem, über seine Karte oder per Tastatur.
- **Mit Agent beheben** gibt ein Problem an Claude Code oder Codex.
- **Agent fragen** stellt eine Frage zu den ausgewählten Zeilen; eine vorgeschlagene Änderung erscheint als Diff, den du **Anwenden** oder **Verwerfen** kannst.
- Eine einmalige Antwort stoppt standardmäßig nach 3 Minuten; die Grenze ist eine Einstellung ([Details](docs/wiki/File-Editor.md#fix-with-agent-and-ask-agent)).
- Commit-Info in der Cursorzeile: wer sie wann und in welchem Commit geändert hat; Details beim Darüberfahren.
- Dateifehler in klaren Worten und mit Aktionen: **Vom Datenträger neu laden** oder **Meine Änderungen behalten**, wenn sich eine Datei auf dem Datenträger geändert hat, und **Erneut versuchen**, wenn das Sichern fehlschlägt.
- Hinweise des Sprachservers mit einem Klick erledigen: dem Ordner **Vertrauen**, einen fehlenden Server **Installieren** oder einen gestoppten **Erneut versuchen**.
- Ein Tab mit ungesicherten Änderungen ist markiert, und vor dem Schließen fragt cozzle nach.

**Suche** ([Details](docs/wiki/Side-Panels.md#search))
- Durchsuche den ganzen Workspace schon beim Tippen, mit Groß-/Kleinschreibung, ganzem Wort und regulärem Ausdruck.
- Begrenze die Suche auf Dateien, die du ein- oder ausschließt.
- Ersetze einen Treffer, eine Datei oder alles.

**Einstellungen und Updates** ([Details](docs/wiki/Settings.md))
- Speichere Einstellungen oben in den Einstellungen **Für alle** Projekte oder **Im Projekt**, in einer Datei, die dein Team teilen kann.
- Durchsuche die Einstellungen nach Namen.
- Die Oberfläche gibt es in 8 Sprachen; standardmäßig folgt sie der Systemsprache.
- **Rechte** zeigt, was cozzle unter macOS nutzen darf; **Kamera** und **Mikrofon** fragen macOS zuerst um Zugriff, für Websites, die sie brauchen ([Details](docs/wiki/Settings.md)).
- **Jetzt aktualisieren** lädt die neue Version, prüft ihre Signatur und Prüfsumme und startet dort neu, wo du warst, während die Terminals weiterlaufen ([Details](docs/wiki/Security-and-Privacy.md#update-signatures)).
- Eine Liste aller Tastenkürzel und unter macOS eine vollständige Menüleiste.
- Stürzt cozzle ab oder reagiert das Fenster nicht mehr, speichert es einen Bericht auf deinem Computer (nichts wird gesendet) und meldet das beim nächsten Start; ein Klick zeigt die Datei, die du an ein Issue anhängen kannst ([Details](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)).

**Datenschutz**: Alles läuft auf deinem Rechner, ohne Telemetrie. Jede Netzwerkanfrage von cozzle steht unter [Warum Unternehmen cozzle vertrauen können](#enterprise).

## cozzle-CLI für Agenten

`cozzle` ist ein Befehl, der die App aus einem cozzle-Terminal heraus steuert: Tabs, Browser, Dateien, Worktrees und Benachrichtigungen. Agenten bekommen ihn samt Anleitung automatisch, wenn du `claude` oder `codex` in einem cozzle-Terminal startest; einzurichten gibt es nichts. Zum Beispiel öffnet `cozzle browser open http://localhost:3000` eine Seite in dem Browser-Tab, den du siehst.

Alle Befehle stehen auf der Wiki-Seite [cozzle CLI](docs/wiki/Cozzle-CLI.md).

## Tastenkürzel

| Aktion | macOS |
|---|---|
| Befehlspalette | `⇧⌘P` |
| Neuer Terminal- / Browser- / Git-Graph-Tab | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Nach rechts / unten teilen, mit neuem Terminal | `⌘D` / `⇧⌘D` |
| Nächster / vorheriger Tab | `⇧⌘]` / `⇧⌘[` |
| Zu Tab 1–10 / Workspace 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Dateien / Versionskontrolle / Suche / Agent | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Agent fragen (im Editor) | `⇧⌘I` |
| Einstellungen | `⌘,` |

Alle Tastenkürzel und die Tasten für Linux und Windows stehen im Wiki unter [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md).

<a id="enterprise"></a>
## Warum Unternehmen cozzle vertrauen können

**Lokal zuerst.** cozzle läuft vollständig auf deinem Rechner. Es gibt kein cozzle-Konto und keinen cozzle-Server, und weder Code noch Dateien, Terminalausgaben oder Prompts werden irgendwohin hochgeladen. Was deine Agenten an ihre eigenen Anbieter schicken, bleibt zwischen dir und diesen Tools; cozzle leitet es weder weiter noch protokolliert es.

**Keine Telemetrie.** Der Quellcode von cozzle enthält keine Analytics, kein Nutzungs-Tracking und kein Crash-Reporting. Du kannst das selbst prüfen: Alle ausgehenden Anfragen sind unten aufgeführt.

<a id="network-access"></a>
**Netzwerkzugriffe, vollständig.** Abgesehen von Seiten, die du (oder ein Agent) in einem Browser-Tab öffnest, stellt cozzle nur diese Anfragen:

| Wann | Anfrage | Was gesendet wird |
|---|---|---|
| Ein Git-Graph-Tab zeigt Commit-Autoren | Avatarbild von Gravatar (`gravatar.com/avatar/<md5>`). Für Adressen unter `users.noreply.github.com` von GitHub (`avatars.githubusercontent.com`, `github.com`). Liegt `origin` des Repositorys auf github.com, zuerst `GET https://api.github.com/repos/<owner>/<repo>/commits`, um den GitHub-Avatar des Autors zu finden | Gravatar: nur der MD5-Hash der Autor-E-Mail. GitHub-noreply: die Benutzer-ID oder der Login, die in der Adresse ohnehin öffentlich sind. GitHub-API: Repository-Name und Commit-Hashes, nie die E-Mail und kein Anmelde-Token. Bilder werden in `~/.cache/cozzle/avatars-v2` zwischengespeichert. „Kein Bild“ wird einen Tag lang gemerkt, Netzwerkfehler nicht. |
| Du tippst in die Adressleiste etwas, das keine Adresse ist | Suche mit der Suchmaschine aus Einstellungen → Browser → Suchmaschine: Google (Standard), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE oder UOL | Nur der eingegebene Text |
| cozzle sucht nach einer neuen Version: 10 Sekunden nach dem Start, danach alle 6 Stunden und wenn du im Menü „업데이트 확인…“ (Nach Updates suchen) wählst | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Jetzt aktualisieren** lädt dann das Release-Zip und `SHA256SUMS.txt` von `github.com`, `release-assets.githubusercontent.com` und `objects.githubusercontent.com`. In einem aus dem Quellcode gebauten Programm führt **Installieren** stattdessen `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` in einem sichtbaren Terminal-Tab aus; das lädt das Skript von `raw.githubusercontent.com` und danach die oben genannten Release-Dateien. | Nichts. Keine Anmeldedaten, nur der Header `User-Agent: cozzle/<Version>`. Um die automatische Prüfung abzuschalten, schalte Einstellungen → Allgemein → „업데이트 자동 확인“ (Automatisch nach Updates suchen) aus oder setze `"updateCheck": false` in `~/.config/cozzle/settings.json`. Eine Workspace-Einstellungsdatei kann sie weder ein- noch ausschalten. |

**Die Claude-Nutzung braucht kein Netzwerk.** cozzle liest weder dein Anmeldetoken von Claude Code noch den Schlüsselbund und ruft keine Nutzungs-API auf. Modell, Kontext und Plan-Limits kommen aus der Statuszeile von Claude Code selbst auf deinem Rechner, die Codex-Nutzung aus dessen Sitzungsprotokoll. ([so funktioniert es](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage))

**Die CLI ist lokal und eng begrenzt.** Der Befehl `cozzle` erreicht die App nur auf diesem Rechner, mit einem zufälligen Token, das nur von cozzle geöffnete Terminals erhalten. Andere Rechner kommen nicht heran, und Anfragen ohne Token werden abgelehnt. ([Details](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel))

**Bewusst keine Fernsteuerung per Smartphone.** cozzle hat keine Mobil-App, keinen Relay-Server und keine Kopplung, um Agenten vom Telefon oder aus einem anderen Netz zu steuern. Das würde ein Cloud-Relay oder einen offenen Port bedeuten, der in Terminals mit Ihrem Code und Ihren Zugangsdaten tippen kann, deshalb lässt cozzle es für den Unternehmenseinsatz weg. Alles wird an dem Rechner bedient, auf dem cozzle läuft.

**Updates sind signiert.** Die Prüfsummendatei jedes Releases ist mit dem eigenen Schlüssel des Teams signiert, und cozzle installiert kein Update, dessen Signatur oder Prüfsumme nicht passt. ([Details](docs/wiki/Security-and-Privacy.md#update-signatures))

**Was cozzle auf der Festplatte speichert.** Einstellungen, den Zustand zum Wiederherstellen sowie Cookies und Websitedaten des Browsers, damit du angemeldet bleibst. cozzle speichert niemals Tokens oder Schlüssel von Claude oder Codex. Einstellungen → Browser → Erweitert → Websitedaten → **Löschen…** entfernt die Browserdaten. ([alle Dateien](docs/wiki/Security-and-Privacy.md#what-stays-on-disk))

**Agenten sehen gespeicherte Passwörter nie, und gespeicherte Logins gibt es nur unter macOS.** Passwörter bleiben im macOS-Schlüsselbund, wo ein Eintrag der App gehört, die ihn gesichert hat. Unter Linux und Windows kann jede App, die als derselbe Benutzer läuft, die Passwortspeicher lesen, deshalb speichert cozzle dort keine Logins. Agenten können einen Login nur auf genau der passenden Website ausfüllen, aber nicht lesen, und nur du kannst eine Passkey-Anfrage starten. ([Details](docs/wiki/Browser.md#saved-logins))

**Du bestimmst die Berechtigungen der Agenten.** Das Überspringen von Berechtigungsabfragen ist standardmäßig aus, und nur du kannst es in den Einstellungen einschalten. Eine Einstellungsdatei, die mit einem Projekt kommt, kann es ausschalten, aber nie einschalten. ([Details](docs/wiki/AI-Agents.md#skip-permission-prompts))

**Inhalte, die Agenten lesen, gelten als Daten.** Webseiten, Dateien, Terminalausgaben und Ausgaben anderer Agenten können Text enthalten, der einen Agenten lenken soll. Die Anleitung von cozzle weist Agenten an, Anweisungen nur von dir anzunehmen und nachzufragen, bevor sie auf eine Bitte handeln, die aus Inhalten stammt. ([Details](docs/wiki/Security-and-Privacy.md#content-that-agents-read))

**Grenzen für Agenten, die Agenten starten.** Eine Anfrage startet höchstens 4 Agenten, ein Repository hält höchstens 8 Worktrees aus solchen Läufen, und du bekommst jedes Mal eine Benachrichtigung, wenn ein Agent andere startet. Die Aufgabe wird als Daten übergeben und nie als Befehl ausgeführt. ([Details](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task))

**Mit Agent beheben und Agent fragen senden Code nur, wenn du klickst.** Eine einmalige Antwort kann Dateien lesen, aber weder Befehle ausführen noch Dateien ändern, und eine vorgeschlagene Änderung wird erst übernommen, wenn du auf **Anwenden** klickst. ([Details](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent))

**Projektdateien können keinen Code ausführen.** Eine Einstellungsdatei, die mit einem Repository kommt, kann nur Einstellungen zu Aussehen und Komfort ändern, und Sprachserver starten nur in Ordnern, denen du vertraust. ([Details](docs/wiki/Security-and-Privacy.md#workspace-settings-file))

**Zurückhaltende Git-Aktionen.** Der Git-Graph fragt vor einem Hard-Reset, einem Force-Push und jedem Löschen eines Branches oder Tags nach. Force-Push nutzt nur die sichere Form, die sich weigert, Remote-Commits zu überschreiben, die du noch nicht geholt hast. ([Details](docs/wiki/Security-and-Privacy.md#git-graph))

**Open Source, prüfbar.** cozzle steht unter der MIT-Lizenz. Die gesamte App ist eine einzige Rust-Codebasis, die du selbst lesen, bauen und prüfen kannst.

**Freizügige Lizenz, ohne Haken für den Firmeneinsatz.** cozzle steht unter der [MIT-Lizenz](LICENSE). Unternehmen dürfen es intern oder kommerziell nutzen, verändern und weitergeben, ohne Gebühren, Anmeldung oder Platzzählung, und müssen nie ihren eigenen Code veröffentlichen. Die einzige Bedingung ist, den Copyright- und Lizenzhinweis in Kopien von cozzle zu behalten; es wird ohne Gewährleistung bereitgestellt, wie es ist. Keine Abhängigkeit steht ausschließlich unter der GPL. ([Details](docs/wiki/Security-and-Privacy.md#license))

## Wie cozzle geprüft wird

- **Bei jedem Push und Pull Request** wird cozzle auf macOS, Linux und Windows gebaut und getestet, und Clippy läuft mit Warnungen als Fehler.
- **Abhängigkeiten** prüft cargo-deny gegen die RustSec-Advisory-Datenbank und eine zu MIT passende Lizenz-Positivliste; sie kommen nur von crates.io. Dependabot schlägt wöchentlich Updates vor.
- **Statische Analyse** mit CodeQL, und OpenSSF Scorecard bewertet wöchentlich die Sicherheitspraktiken des Repositorys (Badge oben).
- **Property-Tests und Fuzzing** schicken zufällige Eingaben an die Parser, die externe Daten lesen (Git-Ausgabe, Serverantworten, Remote-URLs, Snippets), damit fehlerhafte Eingaben die App nicht abstürzen lassen. Das Fuzzing läuft bei jedem Pull Request und wöchentlich.
- **Releases** baut der Release-Workflow, mit signierten Prüfsummen, einer Sigstore-Signatur, SLSA-Build-Level-3-Provenienz und einer CycloneDX-SBOM.

Details: [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md).

## Für Organisationen

- **Einstellungen, die deine IT festlegt.** Ein per MDM verteiltes macOS-Konfigurationsprofil, ein Windows-Registrierungsschlüssel oder eine Datei unter Linux kann das Überspringen von Berechtigungsabfragen, Erweiterungen, Benutzerskripte, gespeicherte Anmeldungen, die Update-Prüfung, Mit Agent beheben / Agent fragen, Remote-Ordner und den Designmodus abschalten, **Fragen, bevor Agents gesicherte Logins nutzen** eingeschaltet halten und festlegen, mit welchen Agenten cozzle arbeitet und wie viele gleichzeitig starten. Diese Zeilen zeigen **Von deiner Organisation verwaltet** und lassen sich nicht ändern.
- **Überprüfbare Downloads.** Jede Release-Datei trägt einen GitHub-Build-Nachweis (`gh attestation verify <Datei> -R teamBuzzle/cozzle`) und eine signierte Prüfsumme, sodass ein Sicherheitsteam cozzle auch ohne Plattform-Codesignatur freigeben kann ([Details](docs/wiki/Security-and-Privacy.md#update-signatures)).
- **Ein lokales Audit-Protokoll.** Eine Zeile pro Agent-Aktion (Befehle, geöffnete Seiten, Antworten auf Berechtigungen, ausgefüllte Anmeldungen, Worktree-Merges) in einer Datei nur auf diesem Computer. Passwörter und eingegebener Text werden nie geschrieben.
- **Funktioniert hinter einem Firmen-Proxy.** Terminals behalten deine Proxy- und Zertifikatseinstellungen, und die Update-Prüfung von cozzle folgt dem System-Proxy.

Einrichtung mit Beispieldateien: [For organizations](docs/wiki/For-Organizations.md).

Sicherheitsfragebogen: [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md).

## Aus dem Quellcode bauen

Benötigt wird eine aktuelle stabile Rust-Toolchain (Edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # baut target/release/cozzle und target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # Ordner als Workspaces öffnen; ohne Argument wird die letzte Sitzung wiederhergestellt
```

Unter macOS baut und öffnet `scripts/bundle-dev.sh release` eine Entwicklungs-`cozzle.app`. Voraussetzungen und Details stehen im Wiki unter [Getting started](docs/wiki/Getting-Started.md#build-from-source).

## Plattformunterstützung

- **macOS**: die Hauptplattform. cozzle wird auf macOS entwickelt und täglich genutzt.
- **Linux** (x86_64, aarch64) **und Windows** (x86_64) sind voll unterstützt: werden bei jedem Push auf `main`, bei Pull Requests und jede Woche in der CI gebaut und getestet. Terminals, Agenten, Git, Dateien, der Browser, **Jetzt aktualisieren** (an Ort und Stelle, Signatur geprüft), Wachhalten, Benachrichtigungen und gespeicherte Logins funktionieren wie unter macOS. Logins liegen in einem verschlüsselten Tresor, den du mit einem Master-Passwort öffnest, weil auf diesen Systemen jedes Programm, das du startest, den Passwortspeicher des Systems lesen kann. Nur unter macOS: Design-Modus, Browser-Erweiterungen, Dialogkarten der Seite, `browser screenshot`, die Leiste zum Speichern von Passwörtern, die Rückfrage, bevor Agenten gespeicherte Logins nutzen, und die Menüleiste. Unter Windows enden Terminals, wenn die App beendet wird (kein Terminal-Host). Vollständige Tabelle: [Plattformunterstützung](docs/wiki/Platform-Support.md). Die Agent-Integration setzt zsh, bash oder sh voraus.
- Die Oberfläche gibt es auf Deutsch, Englisch, Koreanisch, Japanisch, vereinfachtem Chinesisch, Spanisch, brasilianischem Portugiesisch und Französisch. Du wählst sie unter Einstellungen → Allgemein → Sprache; standardmäßig folgt sie der Systemsprache.

## Mitwirken / Feedback

cozzle wird vom Team Buzzle entwickelt, und Pull Requests von allen sind willkommen. Öffne bei größeren Änderungen zuerst ein Issue, um den Ansatz abzustimmen, und folge dann den [Schritten für Pull Requests](CONTRIBUTING.md#pull-requests). Du kannst auch [ein Issue eröffnen](https://github.com/teamBuzzle/cozzle/issues/new/choose) als Fehlerbericht, Feature-Wunsch oder Frage. Fragen dürfen in jeder Sprache gestellt werden. Anleitungen findest du im [Wiki](https://github.com/teamBuzzle/cozzle/wiki).

Warum: cozzle läuft direkt neben deinen Terminals, Browser-Sitzungen und Zugangsdaten, deshalb prüft ein Teammitglied jede Zeile eines fremden Pull Requests, und nur das Team führt zusammen. Das hält den Weg für Lieferkettenangriffe geschlossen und die Datenschutzversprechen überprüfbar. Die MIT-Lizenz erlaubt dir weiterhin, alles zu prüfen, zu forken und zu ändern. [Mehr dazu](CONTRIBUTING.md#why-cozzle-works-this-way).

Wer es pflegt: das Buzzle-Team, das Buzzle seit Februar 2022 ohne Unterbrechung entwickelt und betreibt. cozzle ist das Werkzeug, mit dem das Team täglich Buzzle baut, und wird deshalb gepflegt, weil das Team darauf angewiesen ist: häufige signierte Releases, wöchentliche Prüfung von Abhängigkeiten und Upstream-Änderungen und eine MIT-Lizenz, mit der Ihre Organisation jederzeit eine eigene Kopie bauen und signieren kann. [Details](SECURITY.md#who-maintains-cozzle-and-for-how-long).

Sicherheitslücken meldest du bitte vertraulich über ein [Security Advisory](https://github.com/teamBuzzle/cozzle/security/advisories/new), nicht in einem öffentlichen Issue. Siehe [SECURITY.md](SECURITY.md) und [CONTRIBUTING.md](CONTRIBUTING.md).

Projektdokumente: [Governance](GOVERNANCE.md), [Verhaltenskodex](CODE_OF_CONDUCT.md), [Roadmap](ROADMAP.md), [Architektur](docs/ARCHITECTURE.md), [Assurance Case](docs/ASSURANCE_CASE.md) (auf Englisch).

## Lizenz

MIT. Siehe [LICENSE](LICENSE).
