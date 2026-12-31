[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | **Deutsch** | [Português (Brasil)](README.pt-BR.md)

<h1 align="center"><img src="assets/icon/cozzle-512.png" width="56" height="56" alt="" align="absmiddle"> cozzle</h1>

<h3 align="center">Die ADE für Webentwickler</h3>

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

<p align="center">Wenn dein Agent eine Weboberfläche korrigiert, prüft er das Ergebnis selbst, im selben Browser-Tab, den du gerade siehst. Terminal, Browser und Git sind in einem Fenster. Der Agent arbeitet auch auf Seiten, auf denen du angemeldet bist, und sieht deine Passwörter nie.</p>

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="Ein Agent markiert einen überlaufenden Button auf der Seite, behebt ihn und prüft ihn; mehrere Agenten zeigen ihren Status nebeneinander; eine Berechtigungsanfrage wird über eine Karte beantwortet"></p>

<a id="install"></a>
## Installation

**macOS** (Apple Silicon und Intel). Führe das in einem Terminal aus:

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

Das Skript lädt die neueste Version, prüft sie mit `SHA256SUMS.txt` und legt `cozzle.app` in `/Applications` (oder `~/Applications`). Gibt es eine neue Version, zeigt cozzle **Jetzt aktualisieren** und aktualisiert sich auf dieselbe Weise.

Oder mit Homebrew:

```sh
brew install --cask teambuzzle/cozzle/cozzle
```

Du kannst auch die `.dmg` unter [Releases](https://github.com/teamBuzzle/cozzle/releases) herunterladen. Die App ist nicht mit einer Apple Developer ID signiert, deshalb blockiert macOS den ersten Start, und seit macOS 15 kommst du mit Rechtsklick → Öffnen nicht mehr daran vorbei. Der Installationsbefehl und Homebrew umgehen das, weil sie das Quarantäne-Attribut des Downloads entfernen. Mit der `.dmg` versuchst du cozzle einmal zu öffnen, gehst dann zu Systemeinstellungen → Datenschutz & Sicherheit und klickst auf **Dennoch öffnen**, oder du führst `xattr -dr com.apple.quarantine /Applications/cozzle.app` aus.

**Linux** (x86_64 und aarch64; glibc 2.39 oder neuer, etwa Ubuntu 24.04, mit WebKitGTK 4.1). Derselbe Befehl legt `cozzle` und `cozzle-cli` in `~/.local/bin` und einen Menüeintrag in `~/.local/share/applications` ab. Zum Aktualisieren führst du ihn erneut aus oder klickst auf der Update-Karte auf **Jetzt aktualisieren**, das beide Dateien an Ort und Stelle ersetzt. Mit dem Paketmanager installierst und aktualisierst du cozzle für alle Benutzer: Füge einmal das signierte Repository von cozzle hinzu ([Anleitung](docs/wiki/Getting-Started.md#install-with-apt-or-dnf-linux)) und führe dann `sudo apt install cozzle` (Ubuntu 24.04 oder neuer, Debian 13) oder `sudo dnf install cozzle` (Fedora 44 oder neuer) aus. Der Signaturschlüssel ist `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B`, gültig bis 2031-12-26.

**Windows** (x86_64). Lade `cozzle-v<version>-windows-x86_64.zip` von [Releases](https://github.com/teamBuzzle/cozzle/releases) herunter, entpacke es und starte `cozzle.exe`. Die Programme sind nicht codesigniert, daher kann SmartScreen beim ersten Start warnen (Weitere Informationen → Trotzdem ausführen).

**Mit einem Prompt** (macOS, Linux und Windows). Wenn du schon einen Coding-Agenten wie Claude Code, Codex oder Gemini CLI nutzt, füge dort diesen Text ein. Er bittet den Agenten, cozzle zu installieren und in deiner Sprache zu antworten:

```text
Install cozzle (https://github.com/teamBuzzle/cozzle) on this computer.
Download https://raw.githubusercontent.com/teamBuzzle/cozzle/main/docs/AGENT_INSTALL.md with curl, read all of it, then follow it.
Ask me before anything that needs my password or replaces an installed cozzle.
Answer in my language.
```

Der Agent folgt den [Installationsschritten für Agenten](docs/AGENT_INSTALL.md). Er prüft den Download mit `SHA256SUMS.txt` und fragt, bevor er ein installiertes cozzle ersetzt. Am Ende nennt er dir die Version, den Speicherort und wie du cozzle wieder entfernst. Du bekommst dieselben Dateien wie oben, deshalb gelten die Hinweise zur fehlenden Signatur auch hier.

Details und Fehlerbehebung: [Getting started](docs/wiki/Getting-Started.md#1-install).

Es funktioniert mit Claude Code, Codex und anderen Terminal-Agenten. ADE steht für agentische Entwicklungsumgebung (Agentic Development Environment). Das Buzzle-Team baut cozzle in Rust mit [gpui](https://www.gpui.rs/) und nutzt es jeden Tag, um Buzzle zu entwickeln.

Alles läuft auf deinem Rechner. Die cozzle-App läuft lokal, und die Agenten, die du anbindest, sprechen mit den APIs ihrer eigenen Anbieter.

## Auf einen Blick

- **Agent Browser Point: Dein Agent zeigt direkt auf die Seite.** Statt ein Problem nur in Worten zu beschreiben, zeichnet er einen Rahmen, einen Pfeil und eine Beschriftung genau an die richtige Stelle in dem Browser-Tab, den du gerade ansiehst. Du musst nicht darum bitten.
- **Sieh die Seite, während dein Agent sie baut.** Dein Agent schreibt den Code und testet die Seite im Browser-Tab vor deinen Augen. Du siehst jeden Klick, und der Agent kann einen Rahmen um das zeichnen, was er meint. Stimmt etwas nicht, behebt er es und prüft noch einmal.
- **Prüfe, was sich geändert hat, bevor du es behältst.** cozzle sichert die Dateien vor jedem Durchlauf von Claude Code, listet die Dateien, die ein Agent gerade bearbeitet, und lässt dich Zeilenkommentare für den Agenten in seinem Diff hinterlassen.
- **Wisse, welcher Agent dich braucht.** Ein Tab, der auf dich wartet, wird in der Seitenleiste gelb, und Berechtigungsanfragen kommen als Karte, die du beantwortest, ohne das Terminal suchen zu müssen.
- **Gib eine Aufgabe an mehrere Agenten und behalte das beste Ergebnis.** Jeder Agent bekommt seinen eigenen git worktree, die Versuche kommen sich also nie in die Quere. Vergleiche sie nebeneinander, merge den, der dir gefällt, und schließ die übrigen.
- **Mach dort weiter, wo du aufgehört hast.** Terminals laufen weiter, wenn cozzle neu startet oder sich aktualisiert. Workspaces, Tabs und Browserseiten kommen zurück, und Agenten setzen ihre Sitzungen fort.
- **Dein Code bleibt bei dir.** Kein Konto, kein cozzle-Server, keine Telemetrie. Die Lizenz ist MIT.

## Funktionen

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>Agent Browser Point</h3>
      <p>Dein Agent zeigt dir direkt auf der Seite, was er meint. Er zeichnet Rahmen, Pfeile und Beschriftungen in den Browser-Tab, den du gerade ansiehst. So musst du nicht raten, um welchen Button es geht.</p>
      <ul>
        <li>Für Fehlerbeschreibungen, Design-Feedback und Reviews: Die Markierung sitzt auf dem Element selbst, mit einer einzeiligen Erklärung.</li>
        <li>Antworte direkt an der Markierung. Dein Agent kann dort fragen: „Dieser Button oder der andere?“ Markierungen, die du nicht brauchst, entfernst du selbst.</li>
        <li>Markierungen scrollen mit der Seite mit und blockieren nie deine Klicks.</li>
        <li>Sie bleiben nach einem Neuladen oder Neustart erhalten, bis der Tab zu einer anderen Adresse wechselt oder der Agent sie löscht.</li>
      </ul>
      <p><a href="docs/wiki/Browser.md#agent-browser-point">Mehr →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/browser.gif" width="480" alt="Ein Agent markiert einen Button, der über seine Karte hinausragt, mit rotem Rahmen und Beschriftung, behebt den Fehler und markiert ihn grün"></td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>Agenten nebeneinander</h3>
      <p>Starte jeden unterstützten, installierten Coding-Agenten oder ein einfaches Terminal in einem eigenen git worktree und Branch, direkt aus dem Rechtsklick-Menü eines Repositorys. <b>Mit mehreren Agenten versuchen…</b> gibt dieselbe Aufgabe an bis zu vier Agenten gleichzeitig. Sind sie fertig, zeigt <b>Nebeneinander vergleichen</b> eine Spalte pro Versuch mit dessen Änderungen und einer Vorschau seiner Seite, und <b>Diesen mergen und die anderen schließen</b> behält den Gewinner.</p>
      <ul>
        <li><b>Diese Datei übernehmen</b> kopiert eine einzelne Datei aus einem anderen Versuch.</li>
        <li><b>Mergen und Worktree schließen</b> holt einen Branch zurück und räumt auf; <b>Worktree schließen</b> behält den Branch. Ein Ordner mit Dateien, die Git ignoriert, etwa <code>.env</code>, kommt in den Papierkorb.</li>
        <li>Bei einem Konflikt hält alles an und der Git-Graph öffnet sich. Nicht committete Arbeit wird nie ohne Nachfrage verworfen.</li>
        <li>Agenten können Worktrees über die cozzle-CLI auch selbst anlegen und mergen.</li>
      </ul>
      <p><a href="docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent">Mehr →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/agents.gif" width="480" alt="Drei Agenten arbeiten in getrennten Worktrees an derselben Aufgabe, und ihre Ergebnisse werden in Spalten verglichen"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Eingebauter Browser</h3>
      <p>Browser-Tabs nutzen die Web-Ansicht des Systems, und Agenten steuern genau den Tab, den du gerade ansiehst. Sie öffnen Seiten, klicken, tippen, lesen Konsole und Netzwerk und zeichnen Rahmen, Pfeile und Beschriftungen, um zu zeigen, was sie meinen. Melde dich einmal an, und jeder Tab bleibt angemeldet, auch nach einem Neustart. Auf einem Mac mit Apple-Chip können Tabs stattdessen Chromium nutzen, ein optionaler Download mit eigenen Anmeldungen.</p>
      <ul>
        <li><b>Designmodus</b>: Klicke auf ein Element und beschreibe die Änderung; dein Agent bekommt Selektor, Stile und einen Screenshot.</li>
        <li>Gerätegrößen für Mobil, Tablet, PC und TV sowie Seitenwerkzeuge (WebMCP), wenn eine Website sie Agenten anbietet; ein WebMCP-Badge in der Adressleiste listet sie auf.</li>
        <li>Auch Formulare, die eine Website für Agenten markiert, werden zu Seitenwerkzeugen: Der Agent füllt das Formular aus, und Sie prüfen und senden es selbst ab, außer die Website erlaubt das Absenden. Sind die Seitenwerkzeuge einer Website falsch eingerichtet, meldet cozzle die Probleme dem Agenten und in der Konsole der Seite.</li>
        <li>Gespeicherte Logins bleiben im macOS-Schlüsselbund oder unter Linux und Windows in einem verschlüsselten Tresor. Agenten können sie auf genau der passenden Website ausfüllen, sehen sie aber nie, und nach einer Anmeldung oder Registrierung von Hand bietet eine Leiste an, das Passwort zu speichern.</li>
        <li>Nur du kannst eine Passkey-Anfrage starten, nie ein Agent. Unter macOS braucht das einen Build mit Apples Passkey-Berechtigung, den die aktuellen Releases nicht haben.</li>
        <li>Wenn ein Agent dich zum Anmelden, für einen Code oder ein Captcha braucht, zeigt der Browser-Tab das in einer Leiste über der Seite, mit den Knöpfen Später und Erledigt, einem Tab-Symbol, das zur Hand wird, und einer Benachrichtigung mit Ton.</li>
        <li>Ein Agent, der mit einem anderen Konto testet, öffnet die Seite in einer getrennten Sitzung (<code>browser open --session qa</code>) mit eigenen Cookies und eigenem Speicher, sodass deine Anmeldungen bleiben. Der Tab zeigt ein Cookie-Symbol, und die Seitenleiste ergänzt <b>Eigener Login</b> und den Sitzungsnamen.</li>
        <li>Ein Anmelde-Pop-up öffnet sich über der Seite, die es angefordert hat, und gibt das Ergebnis an sie zurück, wie in einem gängigen Browser. Oben steht immer die echte Adresse, und Agenten bedienen es wie jeden anderen Tab.</li>
        <li>Die Adressleiste öffnet Adressen und lokale Dateien und sucht mit der Suchmaschine deiner Wahl. Downloads landen in deinem Downloads-Ordner.</li>
        <li>Erweiterungen (macOS 15.4 oder neuer, Windows) und Benutzerskripte, die nur du installierst, Web-Inspektor, Zoom, eine Startseite, Drucken unter macOS und Seitendialoge als Karte in ihrem eigenen Tab, sodass andere Tabs nutzbar bleiben.</li>
      </ul>
      <p><a href="docs/wiki/Browser.md">Mehr →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/browser.png" width="480" alt="Ein Agent arbeitet im Terminal und lädt eine lokale Seite im Browser-Tab daneben neu"><br><br><img src="assets/screenshots/features/webmcp-badge.png" width="480" alt="Das WebMCP-Badge in der Adressleiste, geöffnet mit der Liste von zwei Werkzeugen der Seite: search_flights und book_flight"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Git-Graph</h3>
      <p>Der Git-Graph-Tab zeigt Commit-Bahnen, Branch- und Tag-Labels, Avatare der Autoren und die Dateien, die jeder Commit geändert hat. Er holt im Hintergrund per Fetch, bleibt also aktuell, während Agenten pushen. Die üblichen Aktionen liegen einen Rechtsklick entfernt, und alles, wobei Arbeit verloren gehen kann, fragt vorher nach.</p>
      <ul>
        <li>Auschecken, Branch, Tag, Cherry-Pick, Revert, Merge, Rebase, Reset, Squash, Commit entfernen, Nachricht bearbeiten, Commits vergleichen und beim Code-Host öffnen.</li>
        <li>Werkzeugleiste für Fetch, Pull, Push, Veröffentlichen, neuen Branch und Stash; Stashes erscheinen im Graph.</li>
        <li>Eine Konfliktleiste mit <b>Aktuell übernehmen</b>, <b>Eingehend übernehmen</b> und <b>Beide übernehmen</b>. Konflikte mit eindeutiger Antwort lösen sich selbst, und eine einmal getroffene Lösung wird wiederverwendet.</li>
        <li>Bevor Git eine ignorierte Datei wie eine lokale <code>.env</code> ersetzt, hält cozzle an und nennt die Datei.</li>
        <li>Suche und Spalten, deren Breite du per Ziehen änderst; ein schmaler Tab scrollt seitlich.</li>
      </ul>
      <p><a href="docs/wiki/Git-Graph.md">Mehr →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/git-graph.gif" width="480" alt="Der Git-Graph-Tab mit Branch-Bahnen, den Details eines Commits und dem Rechtsklick-Menü"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Dateieditor</h3>
      <p>Öffne eine Datei aus dem Baum und bearbeite sie neben deinen Agenten, mit Syntaxhervorhebung für 35 Sprachen und Sprachservern für Vervollständigung, Gehe zu Definition, Referenzen, Umbenennen und Formatieren. Probleme stehen direkt in der Zeile, und <b>Mit Agent beheben</b> gibt eines an deinen Agenten weiter. Markiere ein paar Zeilen und frag mit <b>Agent fragen</b> danach; eine vorgeschlagene Änderung erscheint als Diff, den du <b>Anwenden</b> oder <b>Verwerfen</b> kannst.</p>
      <ul>
        <li>Ein Dateibaum mit Git-Statusfarben, der anlegt, umbenennt, verschiebt, kopiert und löscht (in den Papierkorb).</li>
        <li>Mehrere Cursor, Spaltenauswahl, Auswahl nach Syntax erweitern, Gehe zu Datei oder Symbol, Zurück und Vorwärts sowie Änderungsbalken gegenüber dem letzten Commit mit <b>Änderung zurücksetzen</b>.</li>
        <li>Sprachserver liefern außerdem Hover- und Signaturkarten, Implementierungen, Umbenennen mit Vorschau, Formatieren beim Speichern und Arbeitsbereichssymbole. Hinweise bieten <b>Vertrauen</b>, <b>Installieren</b> oder <b>Erneut versuchen</b> mit einem Klick.</li>
        <li>Ein Problemzähler in der Ecke, <code>F8</code> und <code>⇧F8</code>, um durch die Probleme zu springen, und Schnellkorrekturen über die Hover-Karte oder die Tastatur.</li>
        <li>ESLint, Biome und Ruff laufen neben dem Sprachserver, wenn das Projekt ihre Konfiguration hat; ihre Probleme und Schnellkorrekturen erscheinen am selben Ort.</li>
        <li>Hat das Projekt eine Formatierer-Konfiguration, formatiert Speichern die Datei damit (Prettier, Biome, Ruff, rustfmt; gofmt für Go), in vertrauenswürdigen Ordnern.</li>
        <li>Ein Bereich <b>Probleme</b> listet die Probleme offener Dateien nach Datei; ein Klick springt hin, <b>Mit Agent beheben</b> gibt es an Ihren Agenten.</li>
        <li>Optionale Vim-Tasten und ein Debugger für Python sowie für C, C++, Rust und Swift.</li>
        <li>Wer die Cursorzeile geändert hat, wann und in welchem Commit.</li>
        <li>Dateien bis 20 MB öffnen sich zum Bearbeiten, bis 50 MB schreibgeschützt; Umbruch langer Zeilen und Sprachserver schalten sich dort ab, wo sie das Tippen bremsen würden.</li>
        <li>Fehler kommen in klaren Worten und mit einer Lösung: <b>Vom Datenträger neu laden</b> oder <b>Meine Änderungen behalten</b>, wenn sich eine Datei auf dem Datenträger geändert hat, <b>Erneut versuchen</b>, wenn das Speichern fehlschlägt. Ungespeicherte Tabs sind markiert und fragen vor dem Schließen nach.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md">Mehr →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/editor.gif" width="480" alt="Der Dateieditor zeigt ein Problem direkt in der Zeile, und Mit Agent beheben schickt es an den Agenten"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Bilder und Videos</h3>
      <p>Sieh dir ein Bild oder Video an, ohne cozzle zu verlassen. Bilder öffnen sich in einer Ansicht mit Zoom, Animation und Details wie Abmessungen, Farbe, Kamera, Datum und Ort.</p>
      <ul>
        <li>Lass den Zeiger im Terminal auf einem Bildpfad ruhen, um das Bild daneben zu sehen, und öffne es mit ⌘-Klick in der Ansicht.</li>
        <li>Ein SVG wechselt zwischen Bild und Text.</li>
        <li>Auch Bilder, die du an Claude Code anhängst, die es liest oder die seine Mods zeichnen, erscheinen im Terminal.</li>
        <li>Videos (MP4, MOV, WebM) laufen in derselben Ansicht, mit Dauer, Codec, Bildrate und Bitrate. Titel, Autor, Stichwörter und Datum änderst du mit <code>cozzle media</code>; damit entfernst du auch den Ort.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md#view-an-image">Mehr →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/images.png" width="480" alt="Im Terminal listet ein Skript die gespeicherten Screenshots auf, und unter dem letzten Dateipfad erscheint die Vorschau einer Shop-Seite; daneben zeigt die Bildansicht ein Bild von Bergen bei Sonnenuntergang mit Größe, Aufnahmedatum und Kamera"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Terminals, Tabs und Bereiche</h3>
      <p>Terminal-Tabs laufen auf der Ghostty-Engine und können deine Ghostty-Schrift und -Farben übernehmen. Sie laufen weiter, wenn cozzle neu startet oder sich aktualisiert, und jeder Tab heißt nach dem, was darin läuft, etwa Claude Code oder <code>npm run dev</code>. Teile die Ansicht in Bereiche, zieh Tabs zwischen ihnen hin und her und halte mehrere Projekte als Workspaces offen.</p>
      <ul>
        <li>Im Scrollback suchen, einen Link im cozzle-Browser oder deinem Standardbrowser öffnen und ein Bild einfügen, das der Agent lesen soll. Dateien, die du einfügst oder auf ein Terminal ziehst, kommen als Pfade an, und mehrzeiliges Einfügen fragt vorher nach.</li>
        <li>Ein Rechtsklick-Menü zum Kopieren, Einfügen, Leeren, Teilen oder Öffnen eines Terminals im selben Ordner; die Zeilenbearbeitungstasten von macOS wie <code>⌘←</code> und <code>⌥⌫</code>; Einstellungen für Schrift, Farbschema, Cursor, Glocke, Scrollen und Scrollback.</li>
        <li>Vor dem Schließen eines Tabs mit laufendem Programm fragt cozzle nach. Beendest du die App, während noch etwas läuft, wählst du <b>Alles beenden und schließen</b> oder <b>Im Hintergrund weiterlaufen</b>.</li>
        <li>Vier Arten von Tabs: Terminal, Browser, Git-Graph und Dateieditor. Du kannst sie umbenennen, umsortieren, duplizieren und schließen; das Symbol eines Tabs zeigt, was darin läuft. Beide Seitenleisten lassen sich in der Breite ändern oder ausblenden.</li>
        <li><b>Unter-Workspaces</b> fassen die Tabs einer Aufgabe in der Seitenleiste unter einem Namen zusammen. Ein Klick auf den Namen zeigt nur diese Tabs; du kannst sie einklappen und die Mitteilungen danach filtern. Ein Tab, den ein Agent öffnet, landet in der Gruppe seines Terminals.</li>
        <li><b>Tab-ID kopieren</b> kopiert eine Zeile zum Einfügen bei einem Agenten: welcher Tab es ist und mit welchem Befehl er ihn steuert.</li>
        <li>Ein Rechtsklick auf einen Tab zeigt, welcher Agent daran arbeitet, und springt zu diesem Agenten.</li>
        <li>Eine Befehlspalette für jede Aktion und Tastenkürzel-Hinweise, wenn du <code>⌘</code> gedrückt hältst.</li>
      </ul>
      <p><a href="docs/wiki/Terminal.md">Mehr →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/terminal.gif" width="480" alt="Terminal-Tabs, in Bereiche geteilt, wobei ein Tab in einen neuen Bereich gezogen wird"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Prüfen, was Agenten geändert haben</h3>
      <p><b>KI bearbeitet</b> unter dem Dateibaum listet die Dateien, die ein Agent gerade bearbeitet, mit dem Namen des Agenten. Vor jedem Durchlauf von Claude Code, Gemini CLI, Qwen Code und GitHub Copilot CLI sichert cozzle einen Checkpoint der Workspace-Dateien, getrennt von deiner Git-Historie. So siehst du, was ein Durchlauf geändert hat, und kannst die Dateien auf jeden früheren Durchlauf zurücksetzen. Im Panel Änderungen kommentierst du Zeilen einer Änderung und schickst die Kommentare an den Agenten, der die Datei zuletzt bearbeitet hat.</p>
      <ul>
        <li>Stagen, Unstagen, Verwerfen, Committen, Amend, <b>Commit und Push</b> und <b>Commit und Sync</b> pro Repository.</li>
        <li>Die Pull-Request-Karte zeigt Checks, die Review-Entscheidung und offene Kommentare und schickt ein fehlgeschlagenes Log oder die Kommentare mit einem Klick an den Agenten.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#checkpoints">Mehr →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/review.gif" width="480" alt="Checkpoints listen die Dateien, die ein Agent-Durchlauf geändert hat, und stellen sie auf diesen Stand zurück"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Was jeder Agent lädt</h3>
      <p>Das Agent-Panel hat einen Tab für jeden Agenten, der auf deinem Computer oder im Projekt gefunden wurde. So siehst du, womit er arbeitet, bevor du ihn beauftragst.</p>
      <ul>
        <li>Seine Anweisungen, Regeln, Skills, Subagenten, Befehle, MCP-Server und Hooks, jeweils mit der Datei, aus der sie stammen.</li>
        <li><b>Sitzungen</b> listet frühere Sitzungen, und ein Klick setzt eine fort.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#agent">Mehr →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/agent-panel.png" width="480" alt="Das Agent-Panel mit einem Tab für jeden von fünf Agenten zeigt die Skills, die Claude Code im Projekt lädt"></td>
  </tr>
</table>

### Außerdem

**Agenten und Hinweise** ([Details](docs/wiki/AI-Agents.md))
- Starte `claude` oder `codex` wie gewohnt in einem cozzle-Terminal. cozzle erklärt dem Agenten, wie er Browser, Terminals und Editor nutzt; einrichten musst du nichts.
- Der Tab jedes Agenten zeigt seinen Branch und ein Badge **Arbeitet**, **Wartet auf Eingabe** oder **Fertig**. Tabs zählen ungelesene Benachrichtigungen, und **Wartet auf dich** sammelt alle offenen Anfragen oben in den Benachrichtigungen.
- Berechtigungsanfragen, Fragen und Planfreigaben erscheinen als Karte mit **Erlauben**, **Für Sitzung erlauben**, **Ablehnen** oder den angebotenen Optionen, und **Zum Terminal** springt zu dem Tab, der gefragt hat. Bei einem Plan wählst du, ob Claude Code selbstständig weitermacht oder bei jeder Änderung fragt. Der Button nennt den Modus, in dem es weitergeht. Die Karte zeigt die ganze Anfrage, und die Systembenachrichtigung hat unter macOS, Linux und Windows **Ablehnen** ([Details](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)).
- Solange die Abfrage des Agenten nicht in seinem Terminal steht, sind die Buttons der Karte aus, und sie zeigt **Im Terminal antworten**. Sobald die Abfrage erscheint, sind sie wieder an.
- Systembenachrichtigungen für fertige Durchläufe, Anfragen und Fehler; jede Art und ihr Ton lassen sich einzeln abschalten ([Details](docs/wiki/Settings.md#general)). Setzen mehrere Tabs dieselbe Claude-Code-Sitzung fort, meldet sich nur der neueste. Unter macOS werden sie pro Workspace, pro Tab oder alle zusammen gruppiert.
- Subagenten erscheinen mit ihrem Zustand unter dem Tab, der sie gestartet hat, und ein Klick führt zu einem laufenden Claude-Code-Subagenten im Terminal seines Agenten, wo du ihm schreiben kannst; die anderen zeigen ihr Protokoll neben dem Hauptagenten ([Details](docs/wiki/AI-Agents.md#subagents)). Auch Befehle und Monitore, die Claude Code nach einem Zug weiterlaufen lässt, stehen dort. Mitglieder eines Agenten-Teams öffnen sich als Tabs neben ihrem Lead und stehen unter dessen Tab; ein Klick dort schließt alle fertigen.
- Claude-Code-Sitzungen, die du in den Hintergrund geschickt hast, erscheinen mit ihrem Zustand in der Seitenleiste. Ein Klick öffnet sie in einem Tab, und du bekommst eine Mitteilung, wenn sie dich brauchen ([Details](docs/wiki/AI-Agents.md#see-background-sessions)). Unter macOS und Linux.
- Agenten steuern jeden Tab über seine ID: Sie tippen, senden Tasten wie Strg+C, warten auf Ausgaben, lesen den ungespeicherten Text eines Editors und speichern, laden neu oder verschieben Tabs. Bevor ein Agent in ein Terminal tippt, das er nicht selbst geöffnet hat, wählst du **Erlauben**, **Für diesen Tab erlauben** oder **Ablehnen** ([Details](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)). **Für diesen Tab erlauben** gilt auch nach einem Neustart von cozzle.
- Agenten committen, pushen und öffnen Pull Requests mit `cozzle git` und `cozzle pr`; jede Änderung wartet zuerst auf deine Erlaubnis ([Details](docs/wiki/Cozzle-CLI.md)).
- Agenten nutzen einen Tab weiter, den sie nicht mehr brauchen, bevor sie einen neuen öffnen. Tabs, die du geöffnet hast, ansiehst oder benutzt hast, bleiben unberührt ([Details](docs/wiki/Cozzle-CLI.md#reused-tabs)).
- Agenten ändern Einstellungen mit `cozzle settings set`. Eine Änderung, die einen Schutz schwächt, etwa die Warnung beim Einfügen, wartet auf dein **Erlauben** ([Details](docs/wiki/Cozzle-CLI.md#change-settings)).
- Agenten können dieselben Funktionen nutzen wie du: Git-Aktionen, Dateien, Pull Requests, Haltepunkte, Sprachserver und gespeicherte Logins. Was löscht, veröffentlicht oder installiert, wartet auf deine Erlaubnis ([Details](docs/wiki/Cozzle-CLI.md#other-commands)).
- Die Statusleiste zeigt für jeden laufenden Agenten Modell, verbleibenden Kontext und Plan-Limits: 5 Stunden, Woche, Woche pro Modell und Zusatznutzung.
- Der Rechner bleibt wach, solange ein Agent arbeitet. Berechtigungsabfragen zu überspringen ist ein optionaler Schalter, standardmäßig aus.
- Schreib Regeln einmal in die Einstellungen, für alle Arbeitsbereiche oder nur einen, und jeder Agent, den du in cozzle startest, bekommt sie.

**Pull Requests und Issues** ([Details](docs/wiki/GitHub.md))
- Das Panel Änderungen zeigt den Pull Request des Branches über dein angemeldetes `gh`, mit **PR erstellen** und **Zusammenführen** (direkt bestätigt).
- **Issues** listet die offenen Issues; **Starten** legt einen Worktree an, öffnet einen Tab `#123` und setzt deinen Agenten auf das Issue an. Mehr Issues als das Agentenlimit warten in einer Warteschlange.
- GitLab (gitlab.com und selbst gehostet) funktioniert genauso über `glab`, Gitea und Forgejo über `tea`, jeweils ohne Review-Kommentare und Logs. Bitbucket bekommt nur Links. Einen selbst gehosteten Server trägst du in der Einstellung `gitHosts` ein; jedes andere Remote ist einfaches git.

**Remote-Ordner und Container**
- Ziehe Workspaces in der Seitenleiste, um sie neu zu ordnen; Worktrees bleiben bei ihrem Repository.
- Beim Schließen eines Worktrees gehen Commits nie stillschweigend verloren: Liegen sie auf keinem Branch, fragt cozzle nach und kann sie auf einem neuen behalten.
- **Remote-Ordner öffnen …** öffnet `benutzer@host:/pfad` über das `ssh` deines Systems. Terminals und Agenten laufen auf diesem Host und verbinden sich nach einem Neustart wieder, und die Panels Dateien, Suche und Änderungen, der Dateieditor und der Git-Graph arbeiten über dieselbe Verbindung auf dem Server ([Details](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **SSH-Anmeldungen** (Einstellungen → Terminal) melden dich ohne Tippen auf deinen Servern an, im Terminal und für Dateien. **Testen** zeigt dir, ob der Server eine Shell, SFTP oder beides erlaubt. Der Dateien-Tab lädt über SFTP hoch und herunter: Dateien hineinziehen, den Fortschritt sehen und wählen, was bei gleichem Namen passiert. Passwörter und Schlüssel-Passphrasen bleiben im macOS-Schlüsselbund oder im verschlüsselten Tresor, und Agenten brauchen deine Zustimmung ([Details](docs/wiki/Security-and-Privacy.md#saved-ssh-logins)).
- **Neuer Agent im Container** führt Claude Code oder Codex in `docker` oder `podman` aus, nur mit dem Workspace-Ordner eingebunden: kein Home-Ordner, keine SSH-Schlüssel, keine anderen Repositorys, alle Capabilities entzogen, und die Anmeldung bleibt in einem Volume ([Details](docs/wiki/Agent-Containers.md)).
- **Computersteuerung** (macOS, unter Linux mit X11 und unter Windows experimentell, standardmäßig aus) lässt einen Agenten eine andere App ansehen und bedienen, etwa Notizen oder Mail. Du bestätigst jede App, eine Leiste zeigt, was der Agent tut, und `⌃⌥Esc` stoppt ihn. Unter macOS können Agenten auch Stellen in der App markieren und dich dort etwas fragen ([Details](docs/wiki/Computer-Use.md)).

**Suche** ([Details](docs/wiki/Side-Panels.md#search))
- Durchsuche den ganzen Workspace schon beim Tippen, mit Groß-/Kleinschreibung, ganzem Wort, regulären Ausdrücken und Filtern zum Ein- oder Ausschließen. Ersetze einen Treffer, eine Datei oder alles.

**Einstellungen, Updates und Berichte** ([Details](docs/wiki/Settings.md))
- Speichere jede Einstellung für alle Projekte oder in einer Projektdatei, die dein Team teilen kann. Die Einstellungen sind durchsuchbar, alle Tastenkürzel sind aufgelistet, und unter macOS gibt es eine vollständige Menüleiste.
- Die Oberfläche gibt es in 8 Sprachen, und sie folgt der Systemsprache. Animationen sind aus, wenn im System „Bewegung reduzieren“ aktiviert ist.
- **Rechte** zeigt, was cozzle unter macOS nutzen darf; **Kamera** und **Mikrofon** fragen zuerst macOS, für Websites, die sie brauchen.
- **Jetzt aktualisieren** lädt die neue Version, prüft Signatur und Prüfsumme und startet dort neu, wo du warst, während die Terminals weiterlaufen ([Details](docs/wiki/Security-and-Privacy.md#update-signatures)).
- cozzle sucht nach dem Start und danach alle 6 Stunden nach einer neuen Version. Unter Einstellungen → Allgemein legt **Uhrzeit der automatischen Suche** die Suche auf eine Stunde des Tages, und **Automatisch nach Updates suchen** schaltet sie ab.
- Stürzt cozzle ab oder hängt es, speichert es einen Bericht auf deinem Rechner, sendet nichts und bietet dir die Datei beim nächsten Start an, damit du sie an ein Issue hängen kannst ([Details](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)).

Jede Netzwerkanfrage von cozzle steht unter [Sicherheit und Release-Prüfung](#security).

## Unterstützte Agenten

cozzle erkennt diese Agenten, wenn du sie in einem cozzle-Terminal startest; installieren und anmelden musst du sie selbst. Jeder bekommt seinen Namen auf dem Tab, ein Badge **Arbeitet**, einen wach gehaltenen Rechner, solange er arbeitet, und **Wartet auf Eingabe**, wenn er dich über seine Hooks, eine Benachrichtigung oder die Terminalglocke ruft. Die Tabelle zeigt, was cozzle darüber hinaus für jeden tut, je nachdem, was der Agent dokumentiert.

| Agent | Befehl | Arbeitet / Wartet auf Eingabe aus | Berechtigungsanfragen | Statusleiste | Nach einem Neustart | Kennt die cozzle-Befehle |
|---|---|---|---|---|---|---|
| **Claude Code** | `claude` | Eigener Zustand und Hooks | Karte: erlauben, ablehnen oder Option wählen | Modell, Kontext, Plan-Limits | Dieselbe Sitzung | Ja |
| **Codex** | `codex` | Eigener Zustand und eigene Benachrichtigungen | Im Terminal | Modell, Kontext, Limits | Dieselbe Sitzung | Ja |
| **Gemini CLI** | `gemini` | Hooks | Im Terminal | Modell, Kontext | Dieselbe Sitzung | Mit der Erweiterung aus den Einstellungen |
| **Qwen Code** | `qwen` | Eigener Zustand und Hooks | Karte: erlauben oder ablehnen | Kontext | Dieselbe Sitzung | Kurzer Hinweis und Skill beim Start |
| **GitHub Copilot CLI** | `copilot` | Hooks | Karte: erlauben oder ablehnen (Standardmodus) | — | Dieselbe Sitzung | cozzle-Skill beim Start |
| **OpenCode** | `opencode` | Plugin (1.x) | Karte: erlauben oder ablehnen | Modell, Kontext | Dieselbe Sitzung | — |
| **Goose** | `goose` | Eigener Zustand und Glocke | Im Terminal | — | Letzte Sitzung | Kurzer Hinweis beim Start |
| **Amp** | `amp` | Ausgabe und Glocke | Im Terminal | — | Letzte Sitzung | — |
| **Aider** | `aider` | Ausgabe und Glocke | Im Terminal | — | Letzte Sitzung | — |
| **Cursor CLI** | `cursor-agent` | Ausgabe, und Benachrichtigungen, sobald du sie einschaltest | Im Terminal | — | Letzte Sitzung | — |
| **Kiro CLI** | `kiro-cli` | Ausgabe, und Benachrichtigungen, sobald du sie einschaltest | Im Terminal | — | Letzte Sitzung | — |
| **Crush** | `crush` | Ausgabe, und Benachrichtigungen, sobald du sie einschaltest | Im Terminal | — | Letzte Sitzung | — |

Subagenten in der Seitenleiste gibt es für Claude Code, Codex, Gemini CLI, Qwen Code, GitHub Copilot CLI und OpenCode. cozzle übergibt seine Hooks beim Start nur über eigene Dateien und ändert nie deine Agent-Konfiguration oder das Repository. Wie jeder Agent angebunden ist: [Agent support levels](docs/wiki/AI-Agents.md#agent-support-levels).

## cozzle-CLI für Agenten

`cozzle` ist ein Befehl, der die App aus einem cozzle-Terminal heraus steuert: Tabs, Browser, Dateien, Worktrees und Benachrichtigungen. Agenten bekommen ihn samt Anleitung automatisch, wenn du `claude` oder `codex` in einem cozzle-Terminal startest. Zum Beispiel öffnet `cozzle browser open http://localhost:3000` eine Seite in dem Browser-Tab, den du siehst.

Alle Befehle stehen auf der Wiki-Seite [cozzle CLI](docs/wiki/Cozzle-CLI.md).

## Tastenkürzel

| Aktion | macOS |
|---|---|
| Befehlspalette | `⇧⌘P` |
| Neuer Terminal- / Browser- / Git-Graph-Tab | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Nach rechts / unten teilen, mit neuem Terminal | `⌘D` / `⇧⌘D` |
| Nächster / vorheriger Tab | `⇧⌘]` / `⇧⌘[` |
| Zu Tab 1–10 / Workspace 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Dateien / Änderungen / Suche / Agent | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Agent fragen (im Editor) | `⇧⌘I` |
| Einstellungen | `⌘,` |

Alle Tastenkürzel samt den Tasten für Linux und Windows stehen im Wiki unter [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md).

<a id="security"></a>
<a id="enterprise"></a>
## Sicherheit und Release-Prüfung

**Lokal zuerst.** cozzle läuft vollständig auf deinem Rechner. Es gibt kein cozzle-Konto und keinen cozzle-Server, und es lädt weder deinen Code noch Dateien, Terminalausgaben oder Prompts hoch. Was deine Agenten an ihre eigenen Anbieter schicken, bleibt zwischen dir und diesen Tools; cozzle leitet es weder weiter noch protokolliert es.

**Keine Telemetrie.** Der Quellcode enthält keine Analytics, kein Nutzungs-Tracking und kein Crash-Reporting. Jede ausgehende Anfrage ist unten aufgeführt, du kannst es also nachprüfen.

<a id="network-access"></a>
**Netzwerkzugriffe, vollständig.** Abgesehen von Seiten, die du (oder ein Agent) in einem Browser-Tab öffnest, stellt cozzle nur diese Anfragen:

| Wann | Anfrage | Was gesendet wird |
|---|---|---|
| Ein Git-Graph-Tab zeigt Commit-Autoren | Avatarbild von Gravatar (`gravatar.com/avatar/<md5>`). Für Adressen unter `users.noreply.github.com` von GitHub (`avatars.githubusercontent.com`, `github.com`). Liegt `origin` des Repositorys auf github.com, zuerst `GET https://api.github.com/repos/<owner>/<repo>/commits`, um den GitHub-Avatar des Autors zu finden | Gravatar: nur der MD5-Hash der Autor-E-Mail. GitHub-noreply: die Benutzer-ID oder der Login, die in der Adresse ohnehin öffentlich sind. GitHub-API: Repository-Name und Commit-Hashes, nie die E-Mail und kein Anmelde-Token. Bilder werden in `~/.cache/cozzle/avatars-v2` zwischengespeichert. „Kein Bild“ wird einen Tag lang gemerkt, Netzwerkfehler nicht. |
| Du tippst in die Adressleiste etwas, das keine Adresse ist | Eine Suche mit der Suchmaschine aus Einstellungen → Browser → Suchmaschine: Google (Standard), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE oder UOL | Nur der eingegebene Text. |
| cozzle sucht nach einer neuen Version: 10 Sekunden nach dem Start, danach alle 6 Stunden und wenn du im Menü Nach Updates suchen … wählst | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Jetzt aktualisieren** lädt dann das Release-Zip und `SHA256SUMS.txt` von `github.com`, `release-assets.githubusercontent.com` und `objects.githubusercontent.com`. In einem aus dem Quellcode gebauten Programm führt **Installieren** stattdessen `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` in einem sichtbaren Terminal-Tab aus; das lädt das Skript von `raw.githubusercontent.com` und danach die oben genannten Release-Dateien. | Nichts. Keine Anmeldedaten, nur der Header `User-Agent: cozzle/<version>`. Um die automatische Prüfung abzuschalten, schalte Einstellungen → Allgemein → Automatisch nach Updates suchen aus oder setze `"updateCheck": false` in `~/.config/cozzle/settings.json`. Eine Workspace-Einstellungsdatei kann sie weder ein- noch ausschalten. Für eine feste Uhrzeit wähle unter Einstellungen → Allgemein → Uhrzeit der automatischen Suche eine Stunde (`"updateHour": 3`). |

**Die Claude-Nutzung braucht kein Netzwerk.** cozzle liest weder dein Anmeldetoken von Claude Code noch den Schlüsselbund und ruft keine Nutzungs-API auf. Modell, Kontext und Plan-Limits kommen aus der Statuszeile von Claude Code selbst auf deinem Rechner, die Codex-Nutzung aus dessen Sitzungsprotokoll. ([so funktioniert es](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage))

**Die CLI ist lokal und eng begrenzt.** Der Befehl `cozzle` erreicht die App nur auf diesem Rechner, mit einem zufälligen Token, das nur von cozzle geöffnete Terminals bekommen. Andere Rechner kommen nicht heran, und Anfragen ohne Token werden abgelehnt. ([Details](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel))

**Bewusst keine Fernsteuerung per Smartphone.** cozzle hat keine Mobil-App, keinen Relay-Server und keine Kopplung, um deine Agenten vom Telefon oder aus einem anderen Netz zu steuern. So etwas bräuchte ein Cloud-Relay oder einen offenen Port, der in Terminals tippen kann, in denen dein Code und deine Zugangsdaten liegen, deshalb lässt cozzle es weg. Bedient wird alles an dem Rechner, auf dem cozzle läuft.

**Updates sind signiert.** Die Prüfsummendatei jedes Releases ist mit dem eigenen Schlüssel des Teams signiert, und cozzle lehnt ein Update ab, dessen Signatur oder Prüfsumme nicht passt. ([Details](docs/wiki/Security-and-Privacy.md#update-signatures))

**Was cozzle auf der Festplatte speichert.** Einstellungen, den Zustand zum Wiederherstellen sowie Cookies und Websitedaten des Browsers, damit du angemeldet bleibst. cozzle speichert niemals Tokens oder Schlüssel von Claude oder Codex. Einstellungen → Browser → Erweitert → Websitedaten → **Löschen…** entfernt die Browserdaten. ([alle Dateien](docs/wiki/Security-and-Privacy.md#what-stays-on-disk))

**cozzle gibt gespeicherte Passwörter nie an Agenten weiter.** Unter macOS bleiben Passwörter im Schlüsselbund, wo ein Eintrag der App gehört, die ihn gespeichert hat. Unter Linux und Windows kann jedes Programm, das als derselbe Benutzer läuft, den Passwortspeicher des Systems lesen, deshalb hält cozzle Logins in einem eigenen Tresor, verschlüsselt und mit einem Master-Passwort entsperrt. Agenten können einen Login auf genau der passenden Website ausfüllen, bekommen das Passwort aber nicht zurück, und nur du kannst eine Passkey-Anfrage starten. Eine Erweiterung oder ein Benutzerskript, das du erlaubt hast, kann lesen, was auf seinen Seiten ausgefüllt wird, auch wenn ein Agent dich gebeten hat, es hinzuzufügen. ([Details](docs/wiki/Browser.md#saved-logins))

**Du bestimmst die Berechtigungen der Agenten.** Das Überspringen von Berechtigungsabfragen ist standardmäßig aus, und nur du kannst es in den Einstellungen einschalten. Eine Einstellungsdatei, die mit einem Projekt kommt, kann es ausschalten, aber nie einschalten. ([Details](docs/wiki/AI-Agents.md#skip-permission-prompts)) Solange ein Agent so läuft, fragt cozzle bei Datei-, Git- und Pull-Request-Aktionen, die seine eigene Shell ohnehin könnte, nicht noch einmal nach und listet jede in den Benachrichtigungen. Auch die meisten Anfragen, die Claude Code in diesem Modus noch stellt, erlaubt cozzle sofort. Anfragen mit einer Frage, einem Plan oder einem Befehl, der Dateien löscht, warten auf dich, außer bei eindeutigem Löschen im Arbeitsordner. Dieses Löschen umgeht den Papierkorb, daher lassen sich nicht committete Dateien nicht wiederherstellen. Welche davon durchgehen, wählst du in den Einstellungen. Einstellungen, gespeicherte Logins und Browserdaten fragen weiter. ([Details](docs/wiki/AI-Agents.md#skip-cozzles-cards-in-that-mode))

**Inhalte, die Agenten lesen, gelten als Daten.** Webseiten, Dateien, Terminalausgaben und Ausgaben anderer Agenten können Text enthalten, der einen Agenten lenken soll. Die Anleitung von cozzle weist Agenten an, Anweisungen nur von dir anzunehmen und nachzufragen, bevor sie auf eine Bitte aus solchen Inhalten hin handeln. ([Details](docs/wiki/Security-and-Privacy.md#content-that-agents-read))

**Grenzen für Agenten, die Agenten starten.** Eine Anfrage startet höchstens 4 Agenten, ein Repository hält höchstens 8 Worktrees aus solchen Läufen, und du bekommst jedes Mal eine Benachrichtigung, wenn ein Agent andere startet. Die Aufgabe wird als Daten übergeben und nie als Befehl ausgeführt. ([Details](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task))

**Mit Agent beheben und Agent fragen senden Code nur, wenn du klickst.** Eine einmalige Antwort kann Dateien lesen, aber weder Befehle ausführen noch Dateien ändern; sie stoppt standardmäßig nach 3 Minuten, und eine vorgeschlagene Änderung wird erst übernommen, wenn du auf **Anwenden** klickst. ([Details](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent))

**Projektdateien können keinen Code ausführen.** Eine Einstellungsdatei, die mit einem Repository kommt, kann nur Einstellungen zu Aussehen und Komfort ändern, und Sprachserver starten nur in Ordnern, denen du vertraust. ([Details](docs/wiki/Security-and-Privacy.md#workspace-settings-file))

**Zurückhaltende Git-Aktionen.** Der Git-Graph fragt vor einem Hard-Reset, einem Force-Push und jedem Löschen eines Branches oder Tags nach. Force-Push nutzt nur die sichere Form, die sich weigert, Remote-Commits zu überschreiben, die du noch nicht geholt hast. ([Details](docs/wiki/Security-and-Privacy.md#git-graph))

**Open Source, mit freizügiger Lizenz.** cozzle ist eine einzige Rust-Codebasis unter der [MIT-Lizenz](LICENSE), die du selbst lesen, bauen und prüfen kannst. Unternehmen dürfen es intern oder kommerziell nutzen, verändern und weitergeben, ohne Gebühren, Anmeldung oder Platzzählung, und müssen nie ihren eigenen Code veröffentlichen. Die einzige Bedingung: Der Copyright- und Lizenzhinweis bleibt in Kopien erhalten. cozzle wird so bereitgestellt, wie es ist, ohne Gewährleistung. Keine Abhängigkeit steht ausschließlich unter der GPL. ([Details](docs/wiki/Security-and-Privacy.md#license))

## Wie cozzle geprüft wird

- **Bei jedem Push und Pull Request** wird cozzle auf macOS, Linux und Windows gebaut und getestet, und Clippy läuft mit Warnungen als Fehler.
- **Abhängigkeiten** kommen nur von crates.io und werden mit cargo-deny gegen die RustSec-Advisory-Datenbank und eine zu MIT passende Lizenz-Positivliste geprüft. Dependabot schlägt wöchentlich Updates vor.
- **Statische Analyse** läuft mit CodeQL, und OpenSSF Scorecard bewertet wöchentlich die Sicherheitspraktiken des Repositorys (Badge oben).
- **Property-Tests und Fuzzing** werfen zufällige Eingaben auf die Parser, die externe Daten lesen (Git-Ausgabe, Serverantworten, Remote-URLs, Snippets). So fallen Abstürze durch fehlerhafte Eingaben vor einem Release auf. Das Fuzzing läuft bei jedem Pull Request nach `main` und einmal pro Woche.
- **Releases** kommen aus dem Release-Workflow, mit signierten Prüfsummen, einer Sigstore-Signatur, SLSA-Build-Level-3-Provenienz und einer CycloneDX-SBOM.

Details: [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md).

## Für Organisationen

- **Einstellungen, die deine IT festlegt.** Ein per MDM verteiltes macOS-Konfigurationsprofil, ein Windows-Registrierungsschlüssel oder eine Datei unter Linux kann das Überspringen von Berechtigungsabfragen, Erweiterungen, Benutzerskripte, gespeicherte Logins, die Update-Prüfung, Mit Agent beheben / Agent fragen, Remote-Ordner und den Designmodus abschalten, **Fragen, bevor Agents gesicherte Logins nutzen** eingeschaltet halten und festlegen, mit welchen Agenten cozzle arbeitet und wie viele gleichzeitig starten. Sie können außerdem verhindern, dass Agenten in andere Tabs tippen, Agenten nur in Containern laufen lassen oder Agent-Container abschalten und die Uhrzeit der automatischen Update-Suche festlegen. Diese Zeilen zeigen **Von deiner Organisation verwaltet**, und Benutzer können sie nicht ändern.
- **Überprüfbare Downloads.** Jede Release-Datei trägt einen GitHub-Build-Nachweis (`gh attestation verify <file> -R teamBuzzle/cozzle`) und eine signierte Prüfsumme, sodass ein Sicherheitsteam cozzle freigeben kann, bevor es eine Plattform-Codesignatur hat ([Details](docs/wiki/Security-and-Privacy.md#update-signatures)).
- **Ein lokales Audit-Protokoll.** Eine Zeile pro Agent-Aktion (Befehle, geöffnete Seiten, Antworten auf Berechtigungen, ausgefüllte Logins, Worktree-Merges) in einer Datei, die auf diesem Rechner bleibt. Passwörter und eingegebener Text werden nie geschrieben. Eine Richtlinie kann es fest einschalten und den Speicherort festlegen.
- **Funktioniert hinter einem Firmen-Proxy.** Terminals behalten deine Proxy- und Zertifikatseinstellungen, und die Update-Prüfung von cozzle folgt dem System-Proxy.

Einrichtung mit Beispieldateien: [For organizations](docs/wiki/For-Organizations.md). Für einen Sicherheitsfragebogen: [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md).

## Aus dem Quellcode bauen

Du brauchst eine aktuelle stabile Rust-Toolchain (Edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # baut target/release/cozzle und target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # Ordner als Workspaces öffnen; ohne Argument wird die letzte Sitzung wiederhergestellt
```

Unter macOS baut und öffnet `scripts/bundle-dev.sh release` eine Entwicklungs-`cozzle.app`. Voraussetzungen und Details: [Getting started](docs/wiki/Getting-Started.md#build-from-source).

## Plattformunterstützung

- **macOS** ist die Hauptplattform; das Team entwickelt darauf und nutzt sie jeden Tag.
- **Linux** (x86_64, aarch64) **und Windows** (x86_64) sind voll unterstützt: Die CI baut und testet sie bei jedem Push auf `main`, bei Pull Requests und jede Woche. Terminals, Agenten, Git, Dateien, der Browser, **Jetzt aktualisieren** (an Ort und Stelle, Signatur geprüft), Wachhalten, Benachrichtigungen und gespeicherte Logins funktionieren wie unter macOS.
- **Nur unter macOS und Windows:** Browser-Erweiterungen. **Nur unter macOS:** die Menüleiste und das Öffnen des Symbolleisten-Pop-ups einer Erweiterung. Unter Windows brauchen Terminals, die einen Neustart überstehen, Windows 10 Version 1803 oder neuer.
- Die Agent-Integration setzt zsh, bash oder sh voraus. Die Oberfläche gibt es auf Englisch, Koreanisch, Japanisch, vereinfachtem Chinesisch, Spanisch, brasilianischem Portugiesisch, Deutsch und Französisch; du wählst sie unter Einstellungen → Allgemein → Sprache.

Vollständige Tabelle: [Platform support](docs/wiki/Platform-Support.md).

## Mitwirken und Feedback

cozzle wird vom Buzzle-Team entwickelt, und Pull Requests von allen sind willkommen. Öffne bei größeren Änderungen zuerst ein Issue, um den Ansatz abzustimmen, und folge dann den [Schritten für Pull Requests](CONTRIBUTING.md#pull-requests). Du kannst auch [ein Issue eröffnen](https://github.com/teamBuzzle/cozzle/issues/new/choose), für einen Fehler, einen Feature-Wunsch oder eine Frage, in jeder Sprache. Anleitungen findest du im [Wiki](https://github.com/teamBuzzle/cozzle/wiki).

cozzle läuft direkt neben deinen Terminals, Browser-Sitzungen und Zugangsdaten. Deshalb prüft ein Teammitglied jede Zeile eines fremden Pull Requests, und nur Teammitglieder mergen. So wird jede Änderung vor dem Release geprüft, und die Datenschutzversprechen bleiben überprüfbar, während dir die MIT-Lizenz weiterhin erlaubt, alles zu prüfen, zu forken und zu ändern. [Mehr dazu](CONTRIBUTING.md#why-cozzle-works-this-way).

Das Buzzle-Team entwickelt und betreibt Buzzle seit Februar 2022 ohne Unterbrechung, und cozzle ist das Werkzeug, mit dem es das jeden Tag tut. Gepflegt wird es, weil das Team darauf angewiesen ist: häufige signierte Releases, wöchentliche Prüfung von Abhängigkeiten und Upstream-Änderungen und eine Lizenz, mit der deine Organisation jederzeit eine eigene Kopie bauen und signieren kann. [Details](SECURITY.md#who-maintains-cozzle-and-for-how-long).

Sicherheitslücken meldest du bitte vertraulich über ein [Security Advisory](https://github.com/teamBuzzle/cozzle/security/advisories/new), nicht in einem öffentlichen Issue. Siehe [SECURITY.md](SECURITY.md) und [CONTRIBUTING.md](CONTRIBUTING.md).

Projektdokumente: [Governance](GOVERNANCE.md), [Verhaltenskodex](CODE_OF_CONDUCT.md), [Roadmap](ROADMAP.md), [Architektur](docs/ARCHITECTURE.md), [Assurance Case](docs/ASSURANCE_CASE.md).

## Lizenz

MIT. Siehe [LICENSE](LICENSE). Die Lizenzen der Open-Source-Software in cozzle liegen jedem Download bei (`THIRD-PARTY-NOTICES.txt`).

Claude Code, Codex und andere Produktnamen sind Marken ihrer jeweiligen Inhaber. cozzle steht in keiner Verbindung zu ihnen.
