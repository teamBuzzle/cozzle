[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | **Français** | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="Icône de cozzle"></p>

# cozzle

cozzle est un environnement de développement agentique (ADE, Agentic Development Environment) : une seule fenêtre native dans laquelle vous et vos agents de code (Claude Code et Codex) partagez des terminaux, un navigateur, l'historique Git et les fichiers. Il est développé par l'équipe Buzzle en Rust avec [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo.gif" alt="Un agent signale un bouton qui déborde sur la page, le corrige et vérifie"></p>

<table>
  <tr>
    <td><img src="assets/screenshots/main-window.png" alt="Terminal, arborescence de fichiers et barre d'état"></td>
    <td><img src="assets/screenshots/graph-tab.png" alt="Onglet du graphe Git"></td>
  </tr>
</table>

## Installation

macOS (Apple silicon et Intel). Lancez dans un terminal (recommandé) :

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

Le script télécharge la dernière version, la vérifie avec `SHA256SUMS.txt` et place `cozzle.app` dans `/Applications` (ou `~/Applications`). Quand une nouvelle version sort, cozzle affiche **Mettre à jour** (지금 업데이트) et se met à jour de la même façon.

Avec Homebrew :
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

Vous pouvez aussi télécharger le `.dmg` depuis [Releases](https://github.com/teamBuzzle/cozzle/releases). L’app n’est pas signée avec un Apple Developer ID : macOS bloque donc le premier lancement, et depuis macOS 15 le clic droit → Ouvrir ne suffit plus. La commande d’installation ci-dessus évite cela, car elle retire l’attribut de quarantaine du téléchargement. Avec le `.dmg`, essayez d’ouvrir cozzle une fois, puis allez dans Réglages Système → Confidentialité et sécurité et cliquez sur **Ouvrir quand même**, ou lancez `xattr -dr com.apple.quarantine /Applications/cozzle.app`.

Linux (x86_64 et aarch64 ; glibc 2.39 ou plus récent, comme Ubuntu 24.04, avec WebKitGTK 4.1) : la même commande installe `cozzle` et `cozzle-cli` dans `~/.local/bin` et une entrée de menu dans `~/.local/share/applications`. Relancez-la pour mettre à jour ; sous Linux, la carte de mise à jour propose **Télécharger** pour le nouveau `.tar.gz`.

Windows (x86_64) : téléchargez `cozzle-<version>-windows-x86_64.zip` depuis [Releases](https://github.com/teamBuzzle/cozzle/releases), décompressez-le et lancez `cozzle.exe`. Les binaires ne sont pas signés, SmartScreen peut donc afficher un avertissement au premier lancement (Informations complémentaires → Exécuter quand même).

## Fonctionnalités

**Espaces de travail et onglets**
- Ouvrez plusieurs dossiers de projet comme espaces de travail. Chacun a ses propres onglets : terminal, navigateur, graphe Git et éditeur de fichiers.
- La barre latérale gauche liste les espaces de travail et les onglets. Le panneau de droite regroupe Fichiers, Gestion de versions, Recherche, Agent, Notifications et Réglages.
- Les icônes d'onglet affichent le favicon du site pour les onglets de navigateur et le programme en cours pour les onglets de terminal.
- La palette de commandes (`⇧⌘P`) lance n'importe quelle action par son nom.

**Terminal**
- Les onglets de terminal reposent sur le moteur de terminal Ghostty (via `gpui-cn`).
- Taille de police réglable, et les raccourcis d'édition de ligne de macOS (`⌘←`, `⌘→`, `⌘⌫`, `⌥←`, `⌥→`, `⌥⌫`) sont traduits en touches que le shell comprend.

**Navigateur intégré**
- Les onglets de navigateur utilisent la vue web du système (WKWebView sur macOS).
- Tailles d'écran prédéfinies : ajusté, mobile 390×844, tablette 820×1180, PC 1440×900, TV 1920×1080.
- Inspecteur web, ainsi que console, réseau, stockage, cookies et performances, consultables par les agents.
- Les agents peuvent dessiner des cadres, surlignages, flèches et étiquettes par-dessus la page pour vous montrer de quoi ils parlent. Les dessins ne bloquent pas les clics et suivent le défilement.

**Git**
- Onglet graphe Git : voies de commits, colonnes de branches et de tags, recherche, détail d'un commit, bascule vers une branche, un tag ou un commit, et création de branche. Les opérations destructrices (reset hard, push forcé, suppression d'une branche ou d'un tag) demandent confirmation avant de s'exécuter.
- Panneau Gestion de versions : voir les modifications, tout committer (`⌘↩`) et pousser.
- Avatars des auteurs dans le graphe (voir [Accès réseau](#network-access) pour savoir exactement ce qui est envoyé).

**Fichiers et recherche**
- Arborescence de fichiers avec icônes ; les fichiers cachés sont grisés.
- Onglets d'édition avec coloration syntaxique pour Rust, TypeScript/TSX, JavaScript, Python, Go, HTML, CSS, JSON, TOML, YAML, Markdown et Bash. Enregistrez avec `⌘S` ; fermer un onglet non enregistré demande de le refermer une seconde fois avant d'abandonner les modifications. Les fichiers de plus de 2 Mo et les fichiers binaires ne s'ouvrent pas.
- Le panneau de recherche lance `git grep` sur tout l'espace de travail (fichiers suivis et non suivis).

**Intégration de Claude Code et Codex**
- Quand vous lancez `claude` ou `codex` dans un terminal cozzle (zsh, bash ou sh), cozzle transmet le guide de la CLI cozzle à l'agent (une courte note et un plugin avec la skill `cozzle` via `--plugin-dir` pour Claude Code ; une courte note `developer_instructions` pour Codex, la skill s'installant depuis les réglages), pour qu'il sache qu'il peut piloter le navigateur, les terminaux et l'éditeur. Les sous-commandes comme `claude mcp` ou `codex login` restent intactes.
- La barre d'état affiche le modèle de chaque agent en cours, la fenêtre de contexte restante et les quotas restants de l'abonnement (5 heures et hebdomadaire).
- Le panneau Agent affiche la configuration Claude Code et Codex de l'espace de travail (CLAUDE.md, AGENTS.md, skills, règles, commandes, agents, MCP, plugins) et, dans son onglet Sessions, les sessions récentes à reprendre.
- Restauration de session : quittez puis rouvrez cozzle, vos espaces de travail, onglets et adresses de navigateur reviennent, et les sessions d'agents en cours reprennent avec `--resume`.
- Empêcher la mise en veille : tant qu'un agent tourne, cozzle empêche la machine de se mettre en veille (`caffeinate` sur macOS, `systemd-inhibit` sur Linux). Désactivable.
- Ignorer les demandes d'autorisation : un interrupteur qui lance Claude Code avec `--permission-mode bypassPermissions` et Codex avec `--dangerously-bypass-approvals-and-sandbox`. **Il est désactivé par défaut** ; activez-le dans les Réglages. Il ne s'applique qu'aux commandes tapées dans un terminal (voir [Pourquoi les entreprises peuvent faire confiance à cozzle](#enterprise)).

## CLI cozzle pour les agents

Dans un terminal cozzle, la commande `cozzle` pilote l'application. Les agents reçoivent automatiquement le guide complet ([`src/agent_guide.md`](src/agent_guide.md)) ; vous pouvez l'afficher avec `cozzle guide`.

```sh
cozzle browser open http://localhost:3000   # ouvre dans l'onglet de navigateur partagé et attend le chargement
cozzle browser snapshot                     # éléments cliquables avec leurs refs (e1, e2, ...)
cozzle browser click e3
cozzle browser fill e5 "hello@example.com"
cozzle browser draw box e7 --label "Ce bouton déborde"
cozzle browser console                      # sortie de la console et erreurs JS
cozzle tab new terminal --name dev --run "pnpm dev"
cozzle tab read 4 --lines 40
cozzle open src/main.rs --line 42           # affiche un fichier dans un onglet d'édition
cozzle notify "Terminé" "Les tests passent"
```

La sortie est au format [TOON](https://github.com/toon-format/toon), une notation JSON compacte qui économise des tokens. Les erreurs partent sur stderr avec le code de sortie 1. Par exemple, `cozzle tab list` affiche :

```
[2]{id,workspace,kind,title,cwd,active}:
  3,1,terminal,zsh,/Users/me/app,true
  4,1,browser,"localhost:3000",/Users/me/app,false
```

## Raccourcis clavier

| Action | macOS |
|---|---|
| Palette de commandes | `⇧⌘P` |
| Nouvel onglet terminal / navigateur / graphe Git | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Fermer / dupliquer / renommer l'onglet | `⌘W` / `⇧⌘D` / `F2` |
| Onglet suivant / précédent | `⇧⌘]` / `⇧⌘[` (aussi `⌃⇥` / `⌃⇧⇥`) |
| Aller à l'onglet 1–10 / l'espace de travail 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Nouvel espace de travail / le fermer | `⌘N` / `⇧⌘W` |
| Afficher/masquer la barre latérale gauche / le panneau de droite | `⌘B` / `⌥⌘B` |
| Fichiers / Gestion de versions / Recherche / Agent | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Notifications / tout effacer | `⇧⌘N` / `⌥⌘K` |
| Réglages | `⌘,` |
| Commit / push | `⌘↩` / `⌥⌘P` |
| Navigateur : barre d'adresse / recharger / précédent / suivant | `⌘L` / `⌘R` / `⌘[` / `⌘]` |
| Navigateur : changer la taille d'écran | `⇧⌘M` |
| Enregistrer le fichier | `⌘S` |

Sous Linux et Windows, `⌘` devient `Ctrl`, et les touches de lettre reçoivent un modificateur supplémentaire pour que les raccourcis du shell comme `Ctrl+W` et `Ctrl+L` continuent de fonctionner. Le panneau Réglages affiche les touches exactes pour votre système.

<a id="enterprise"></a>
## Pourquoi les entreprises peuvent faire confiance à cozzle

**Local d'abord.** cozzle s'exécute entièrement sur votre machine. Pas de compte cozzle, pas de serveur cozzle, et rien de votre code, de vos fichiers, de la sortie de vos terminaux ou de vos prompts n'est envoyé où que ce soit. Ce que vos agents envoient à leurs propres fournisseurs se passe entre vous et ces outils ; cozzle ne le relaie pas et ne l'enregistre pas.

**Aucune télémétrie.** Le code de cozzle ne contient ni analytique, ni suivi d'utilisation, ni rapport de plantage. Vous pouvez le vérifier vous-même : toutes les requêtes sortantes sont listées ci-dessous.

<a id="network-access"></a>
**Accès réseau, de façon exhaustive.** En dehors des pages que vous (ou un agent) ouvrez dans un onglet de navigateur, cozzle n'effectue que ces requêtes :

| Quand | Requête | Ce qui est envoyé |
|---|---|---|
| Un onglet graphe Git affiche les auteurs des commits | Image d'avatar depuis Gravatar (`gravatar.com/avatar/<md5>`). Pour les adresses `users.noreply.github.com`, depuis GitHub (`avatars.githubusercontent.com`, `github.com`). Si l'`origin` du dépôt est sur github.com, d'abord `GET https://api.github.com/repos/<owner>/<repo>/commits` pour trouver l'avatar GitHub de l'auteur | Gravatar : uniquement le hash MD5 de l'e-mail de l'auteur. Noreply GitHub : l'identifiant ou le login déjà public dans l'adresse. API GitHub : le nom du dépôt et les hash de commit, jamais l'e-mail ni de jeton de connexion. Les images sont mises en cache dans `~/.cache/cozzle/avatars`. Un « pas d'image » est mémorisé un jour ; les erreurs réseau ne le sont pas. |
| Vous tapez dans la barre d'adresse autre chose qu'une adresse | Recherche avec le moteur choisi dans Réglages → Navigateur → Moteur de recherche : Google (par défaut), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE ou UOL | Seulement le texte saisi |
| cozzle cherche une nouvelle version : 10 secondes après le lancement, puis toutes les 6 heures, et quand vous choisissez « 업데이트 확인… » (Rechercher des mises à jour) dans le menu | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Mettre à jour** télécharge ensuite le zip de la version et `SHA256SUMS.txt` depuis `github.com`, `release-assets.githubusercontent.com` et `objects.githubusercontent.com`. Dans une version compilée depuis les sources, **Installer** exécute à la place `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` dans un onglet de terminal visible, qui récupère le script sur `raw.githubusercontent.com` puis les fichiers de version ci-dessus. | Rien. Aucun identifiant, seulement l'en-tête `User-Agent: cozzle/<version>`. Pour arrêter la vérification automatique, désactivez Réglages → Général → « 업데이트 자동 확인 » (Rechercher automatiquement les mises à jour), ou mettez `"updateCheck": false` dans `~/.config/cozzle/settings.json`. Un fichier de réglages d'espace de travail ne peut ni l'activer ni la désactiver. |

**L'usage de Claude ne passe pas par le réseau.** cozzle ne lit ni votre token de connexion Claude Code ni le Trousseau, et n'appelle aucune API d'usage. Quand vous lancez `claude` dans un terminal cozzle, cozzle ajoute `--settings` pour que la commande de la ligne d'état soit `cozzle-cli statusline`. Cette commande enregistre le JSON de la ligne d'état envoyé par Claude Code (modèle, contexte, quotas de l'abonnement) dans `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json` (mode 0600 ; les fichiers de plus de 7 jours sont supprimés). Elle lance ensuite votre propre commande de ligne d'état, mais seulement celle définie par la politique gérée ou dans votre `~/.claude/settings.json`, jamais celle du `.claude/settings*.json` d'un projet. L'usage de Codex est lu dans le journal de session de Codex.

**La CLI est locale et cloisonnée.** Au lancement, cozzle n'écoute que sur `127.0.0.1`, sur un port libre aléatoire, et génère un token aléatoire de 48 caractères à partir de la source d'aléa du système. L'adresse et le token ne sont transmis qu'aux terminaux ouverts par cozzle, via des variables d'environnement. Les requêtes sans le bon token sont rejetées et leur taille est plafonnée. Le lien `cozzle` se trouve dans un répertoire propre à l'utilisateur, avec les permissions `0700`, et non dans un dossier temporaire partagé.

**Ce que cozzle garde sur le disque.** Les réglages et l'état de restauration sont dans `~/.config/cozzle/` (`settings.json`, `session.json`, extensions et scripts utilisateur installés). cozzle n'écrit jamais vos jetons Claude ou Codex ni clés. Pour les identifiants enregistrés dans le navigateur, seuls le site, le nom d'utilisateur et la note vont dans `~/.config/cozzle/logins.json` ; les mots de passe et les secrets de double authentification vont uniquement dans le Trousseau macOS, comme éléments propres à cozzle avec le nom de service `Cozzle Browser Login`. Comme tout navigateur, l'onglet navigateur conserve les cookies et données des sites pour rester connecté : dans le stockage de la web view du système, et pour les seuls cookies de session dans `~/.config/cozzle/browser-session-cookies.plist` (lisible par vous seul, mode 600). Réglages → Navigateur → Avancé → Données de sites → « Effacer… » supprime les deux. Les avatars sont mis en cache dans `~/.cache/cozzle/avatars`.

**Vous gardez la main sur les autorisations des agents.** Ignorer les demandes d'autorisation est désactivé par défaut. Pour passer les validations, activez l'interrupteur dans les Réglages ou mettez `"bypassPermissions": true` dans `~/.config/cozzle/settings.json`. Cela s'applique dès le prochain lancement de Claude Code ou Codex, et seulement aux commandes tapées dans un terminal (pas à `claude -p` ni `codex exec` lancés par un agent). Les options que vous passez vous-même ont toujours la priorité.

**Des actions Git prudentes.** Le graphe Git demande confirmation avant un reset hard, un push forcé et toute suppression de branche ou de tag. Le push forcé utilise uniquement `--force-with-lease`, et la suppression d'une branche non fusionnée prévient que ses commits seront perdus. Les noms de branche, de tag ou saisis qui commencent par `-` sont refusés, pour que Git ne les lise pas comme des options.

**Open source, auditable.** cozzle est sous licence MIT. L'application tient dans une seule base de code Rust que vous pouvez lire, compiler et auditer vous-même.

**Licence permissive, sans contrainte pour un usage professionnel.** cozzle est publié sous [licence MIT](LICENSE). Les entreprises peuvent l'utiliser en interne ou commercialement, le modifier et le redistribuer sans frais, inscription ni limite de postes. Il n'y a pas de copyleft : utiliser cozzle ou l'adapter pour votre équipe ne vous oblige jamais à publier votre propre code. La seule condition est de conserver la mention de copyright et de licence dans les copies de cozzle. Comme tout logiciel MIT, il est fourni tel quel, sans garantie. Les dépendances Rust sont elles aussi sous licences permissives (MIT, Apache-2.0, BSD, ISC, Zlib, etc.) ; quelques-unes sont sous MPL-2.0, qui ne s'applique qu'aux modifications de ces fichiers, et aucune n'est uniquement sous GPL. Vous pouvez les lister avec `cargo metadata`.

## Compiler depuis les sources

Il faut une toolchain Rust stable récente (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # produit target/release/cozzle et target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # ouvre des dossiers comme espaces de travail ; sans argument, restaure la dernière session
```

Bundle d'application macOS :

```sh
cargo install cargo-bundle
cargo bundle --release                       # target/release/bundle/osx/cozzle.app
cp target/release/cozzle-cli target/release/bundle/osx/cozzle.app/Contents/MacOS/
```

La CLI `cozzle` n'est disponible dans les terminaux cozzle que si `cozzle-cli` se trouve à côté de l'exécutable de l'application, d'où l'étape de copie.

## Plateformes prises en charge

- **macOS** : la plateforme principale. cozzle est développé et utilisé au quotidien sur macOS.
- **Linux et Windows** : les versions publiées incluent une archive Linux (x86_64, aarch64) et un zip Windows (x86_64), mais ces builds ne sont pas encore testés régulièrement et certaines fonctions sont réservées à macOS (par exemple le remplissage des identifiants enregistrés du navigateur ou le remplacement de l'app sur place lors d'une mise à jour). L'intégration des agents nécessite zsh, bash ou sh.
- L'interface est disponible en français, anglais, coréen, japonais, chinois simplifié, espagnol, portugais du Brésil et allemand. Choisissez-la dans Réglages → Général → Langue ; par défaut, elle suit la langue du système.

## Contribuer / Retours

cozzle est développé par l'équipe Buzzle, et les pull requests venant de l'extérieur de l'équipe ne sont pas acceptées (elles sont fermées automatiquement). Pour aider, passez par les issues : [ouvrez-en une](https://github.com/teamBuzzle/cozzle/issues/new/choose) sous forme de rapport de bug, de demande de fonctionnalité ou de question. Les questions peuvent être rédigées dans n'importe quelle langue. Les guides d'utilisation se trouvent dans le [wiki](https://github.com/teamBuzzle/cozzle/wiki).

Signalez les vulnérabilités de sécurité en privé via un [avis de sécurité](https://github.com/teamBuzzle/cozzle/security/advisories/new), et non dans une issue publique. Voir [SECURITY.md](SECURITY.md) et [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

MIT. Voir [LICENSE](LICENSE).
