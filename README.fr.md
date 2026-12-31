[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | **Français** | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<h1 align="center"><img src="assets/icon/cozzle-512.png" width="56" height="56" alt="" align="absmiddle"> cozzle</h1>

<h3 align="center">L'ADE des développeurs web</h3>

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

<p align="center">Quand votre agent corrige une interface web, il vérifie lui-même le résultat dans l'onglet du navigateur que vous avez sous les yeux. Votre terminal, votre navigateur et Git tiennent dans une seule fenêtre. L'agent travaille aussi sur les sites où vous êtes connecté, sans jamais voir vos mots de passe.</p>

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="Un agent signale un bouton qui déborde sur la page, le corrige et vérifie ; plusieurs agents affichent leur état côte à côte ; une demande d'autorisation est acceptée depuis une carte"></p>

<a id="install"></a>
## Installation

**macOS** (Apple silicon et Intel). Lancez ceci dans un terminal :

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

Le script télécharge la dernière version, la vérifie avec `SHA256SUMS.txt` et place `cozzle.app` dans `/Applications` (ou `~/Applications`). Quand une nouvelle version sort, cozzle affiche **Mettre à jour** et se met à jour de la même façon.

Ou avec Homebrew :

```sh
brew install --cask teambuzzle/cozzle/cozzle
```

Vous pouvez aussi télécharger le `.dmg` depuis [Releases](https://github.com/teamBuzzle/cozzle/releases). L'app n'est pas signée avec un Apple Developer ID : macOS bloque donc le premier lancement, et depuis macOS 15, clic droit → Ouvrir ne suffit plus. La commande d'installation et Homebrew évitent le problème, car ils retirent l'attribut de quarantaine du téléchargement. Avec le `.dmg`, essayez d'ouvrir cozzle une fois, puis allez dans Réglages Système → Confidentialité et sécurité et cliquez sur **Ouvrir quand même**, ou lancez `xattr -dr com.apple.quarantine /Applications/cozzle.app`.

**Linux** (x86_64 et aarch64 ; glibc 2.39 ou plus récent, comme Ubuntu 24.04, avec WebKitGTK 4.1). La même commande installe `cozzle` et `cozzle-cli` dans `~/.local/bin` et une entrée de menu dans `~/.local/share/applications`. Relancez-la pour mettre à jour, ou cliquez sur **Mettre à jour** dans la carte de mise à jour, qui remplace les deux fichiers sur place. Pour l'installer pour tous les utilisateurs et le mettre à jour avec votre gestionnaire de paquets, ajoutez une seule fois le dépôt signé de cozzle ([étapes](docs/wiki/Getting-Started.md#install-with-apt-or-dnf-linux)), puis lancez `sudo apt install cozzle` (Ubuntu 24.04 ou plus récent, Debian 13) ou `sudo dnf install cozzle` (Fedora 44 ou plus récent). Sa clé de signature est `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B`, valable jusqu'au 2031-12-26.

**Windows** (x86_64). Téléchargez `cozzle-v<version>-windows-x86_64.zip` depuis [Releases](https://github.com/teamBuzzle/cozzle/releases), décompressez-le et lancez `cozzle.exe`. Les binaires ne sont pas signés, SmartScreen peut donc afficher un avertissement au premier lancement (Informations complémentaires → Exécuter quand même).

**Avec un prompt** (macOS, Linux et Windows). Si vous utilisez déjà un agent de code comme Claude Code, Codex ou Gemini CLI, collez-y ce texte. Il lui demande d'installer cozzle et de vous répondre dans votre langue :

```text
Install cozzle (https://github.com/teamBuzzle/cozzle) on this computer.
Download https://raw.githubusercontent.com/teamBuzzle/cozzle/main/docs/AGENT_INSTALL.md with curl, read all of it, then follow it.
Ask me before anything that needs my password or replaces an installed cozzle.
Answer in my language.
```

L'agent suit les [étapes d'installation pour agents](docs/AGENT_INSTALL.md). Il vérifie le téléchargement avec `SHA256SUMS.txt` et vous demande avant de remplacer un cozzle déjà installé. À la fin, il indique la version, l'emplacement de cozzle et comment le supprimer. Les fichiers sont les mêmes que ci-dessus : ce qui est dit sur l'absence de signature vaut donc aussi ici.

Détails et dépannage : [Getting started](docs/wiki/Getting-Started.md#1-install).

Il fonctionne avec Claude Code, Codex et d'autres agents de terminal. ADE signifie environnement de développement agentique (Agentic Development Environment). L'équipe Buzzle le développe en Rust avec [gpui](https://www.gpui.rs/) et s'en sert chaque jour pour développer Buzzle.

Tout tourne sur votre ordinateur. L'app cozzle fonctionne en local, et les agents que vous connectez communiquent avec les API de leurs propres fournisseurs.

## Points forts

- **Agent Browser Point: Votre agent montre du doigt, sur la page.** Au lieu de décrire un problème avec des mots, il dessine un cadre, une flèche et une étiquette à l'endroit exact, dans l'onglet de navigateur que vous regardez. Vous n'avez pas besoin de le demander.
- **Voyez la page pendant que votre agent la construit.** Votre agent écrit le code, puis teste la page dans l'onglet de navigateur que vous avez sous les yeux. Vous voyez chaque clic, et l'agent peut entourer d'un cadre ce dont il parle. Si quelque chose cloche, il corrige et vérifie à nouveau.
- **Vérifiez ce qui a changé avant de le garder.** cozzle sauvegarde les fichiers avant chaque tour de Claude Code, liste les fichiers qu'un agent est en train de modifier et vous laisse commenter des lignes de son diff à l'intention de l'agent.
- **Sachez quel agent a besoin de vous.** Un onglet qui vous attend passe au jaune dans la barre latérale, et les demandes d'autorisation arrivent sous forme de carte : vous y répondez sans chercher le terminal.
- **Confiez une tâche à plusieurs agents et gardez le meilleur résultat.** Chaque agent a son propre git worktree : les tentatives ne se marchent jamais dessus. Comparez-les côte à côte, fusionnez celle qui vous plaît et fermez les autres.
- **Reprenez là où vous en étiez.** Les terminaux continuent de tourner quand cozzle redémarre ou se met à jour. Espaces de travail, onglets et pages du navigateur reviennent, et les agents poursuivent leur session.
- **Votre code reste chez vous.** Pas de compte, pas de serveur cozzle, pas de télémétrie. La licence est MIT.

## Fonctionnalités

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>Agent Browser Point</h3>
      <p>Votre agent vous montre ce dont il parle, directement sur la page. Il dessine des cadres, des flèches et des étiquettes dans l'onglet de navigateur que vous regardez : plus besoin de deviner de quel bouton il s'agit.</p>
      <ul>
        <li>Pour expliquer un bug, commenter un design ou faire une revue : la marque est posée sur l'élément lui-même, avec une explication d'une ligne.</li>
        <li>Répondez directement sur le repère. Votre agent peut y demander « ce bouton ou l'autre ? », et vous pouvez supprimer les repères inutiles.</li>
        <li>Les marques suivent le défilement de la page et ne bloquent jamais vos clics.</li>
        <li>Elles restent après un rechargement ou un redémarrage, jusqu'à ce que l'onglet change d'adresse ou que l'agent les efface.</li>
      </ul>
      <p><a href="docs/wiki/Browser.md#agent-browser-point">En savoir plus →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/browser.gif" width="480" alt="Un agent signale par un cadre rouge et une étiquette un bouton qui déborde de sa carte, le corrige puis le marque en vert"></td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>Des agents côte à côte</h3>
      <p>Lancez n'importe quel agent de code pris en charge et installé, ou un simple terminal, dans son propre git worktree et sa propre branche, directement depuis le menu contextuel d'un dépôt. <b>Essayer avec plusieurs agents…</b> confie la même tâche à quatre agents au plus en même temps. Une fois qu'ils ont fini, <b>Comparer côte à côte</b> affiche une colonne par tentative, avec ses modifications et un aperçu de sa page, et <b>Fusionner celui-ci et fermer les autres</b> garde le gagnant.</p>
      <ul>
        <li><b>Prendre ce fichier</b> copie un seul fichier depuis une autre tentative.</li>
        <li><b>Fusionner et fermer le worktree</b> ramène une branche dans le dépôt et fait le ménage ; <b>Fermer le worktree</b> conserve la branche. Un dossier qui contient des fichiers ignorés par Git, comme <code>.env</code>, va à la corbeille.</li>
        <li>En cas de conflit, tout s'arrête et le graphe Git s'ouvre. Le travail non validé n'est jamais jeté sans vous demander.</li>
        <li>Les agents peuvent eux-mêmes créer et fusionner des worktrees avec la CLI cozzle.</li>
      </ul>
      <p><a href="docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent">En savoir plus →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/agents.gif" width="480" alt="Trois agents travaillent sur la même tâche dans des worktrees séparés, et leurs résultats sont comparés en colonnes"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Navigateur intégré</h3>
      <p>Les onglets de navigateur utilisent la vue web du système, et les agents pilotent l'onglet même que vous regardez. Ils ouvrent des pages, cliquent, tapent du texte, lisent la console et le réseau, et dessinent des cadres, des flèches et des étiquettes pour montrer de quoi ils parlent. Connectez-vous une fois : tous les onglets restent connectés, même après un redémarrage. Sur un Mac avec puce Apple, les onglets peuvent aussi utiliser Chromium, un téléchargement facultatif avec ses propres connexions.</p>
      <ul>
        <li><b>Mode design</b> : cliquez sur un élément et décrivez la modification ; votre agent reçoit son sélecteur, ses styles et une capture.</li>
        <li>Tailles d'appareil pour mobile, tablette, PC et TV, et outils de page (WebMCP) quand un site en propose aux agents, avec un badge WebMCP dans la barre d'adresse qui en affiche la liste.</li>
        <li>Les formulaires qu'un site marque pour les agents deviennent aussi des outils de page : l'agent remplit le formulaire, et vous le vérifiez puis l'envoyez vous-même, sauf si le site autorise l'envoi. Si les outils de page d'un site sont mal configurés, cozzle signale les problèmes à l'agent et dans la console de la page.</li>
        <li>Les identifiants enregistrés restent dans le Trousseau de macOS, ou dans un coffre chiffré sous Linux et Windows. Les agents peuvent les saisir sur le site exact sans jamais les voir, et après une connexion ou une inscription à la main, une barre propose d'enregistrer le mot de passe.</li>
        <li>Vous seul pouvez lancer une demande de clé d'accès, jamais un agent. Sur macOS, il faut pour cela une version dotée de l'autorisation de clés d'accès d'Apple, ce qui n'est pas le cas des versions actuelles.</li>
        <li>Quand un agent a besoin que vous vous connectiez, saisissiez un code ou résolviez un captcha, l'onglet du navigateur l'indique dans une barre au-dessus de la page, avec les boutons Plus tard et C'est fait, l'icône de l'onglet qui devient une main et une notification sonore.</li>
        <li>Un agent qui teste avec un autre compte ouvre le site dans une session séparée (<code>browser open --session qa</code>), avec ses propres cookies et son propre stockage : vos connexions restent intactes. L'onglet affiche une icône de cookie, et la barre latérale ajoute <b>Connexion à part</b> et le nom de la session.</li>
        <li>Une fenêtre pop-up de connexion s'ouvre par-dessus la page qui l'a demandée et lui renvoie le résultat, comme dans un navigateur courant. L'adresse réelle s'affiche toujours en haut, et les agents la pilotent comme n'importe quel onglet.</li>
        <li>La barre d'adresse ouvre les adresses et les fichiers locaux, et lance une recherche avec le moteur de votre choix. Les téléchargements vont dans votre dossier Téléchargements.</li>
        <li>Extensions (macOS 15.4 ou ultérieur, Windows) et scripts utilisateur que vous seul installez, inspecteur web, zoom, page de démarrage, impression sur macOS, et boîtes de dialogue des pages affichées dans une carte de leur onglet, pour que les autres onglets restent utilisables.</li>
      </ul>
      <p><a href="docs/wiki/Browser.md">En savoir plus →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/browser.png" width="480" alt="Un agent travaille dans le terminal et recharge une page locale dans l'onglet de navigateur voisin"><br><br><img src="assets/screenshots/features/webmcp-badge.png" width="480" alt="Le badge WebMCP de la barre d'adresse, ouvert sur la liste de deux outils proposés par la page : search_flights et book_flight"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Graphe Git</h3>
      <p>L'onglet graphe Git affiche les couloirs de commits, les étiquettes de branches et de tags, les avatars des auteurs et les fichiers modifiés par chaque commit. Il fait un fetch en arrière-plan et reste donc à jour pendant que les agents poussent. Les opérations courantes sont à un clic droit, et tout ce qui peut faire perdre du travail demande d'abord confirmation.</p>
      <ul>
        <li>Checkout, branche, tag, cherry-pick, revert, merge, rebase, reset, squash, suppression d'un commit, modification d'un message, comparaison de commits et ouverture sur l'hébergeur de code.</li>
        <li>Barre d'outils pour fetch, pull, push, publier, créer une branche et stash ; les stashes apparaissent sur le graphe.</li>
        <li>Une barre de conflits avec <b>Accepter l'actuel</b>, <b>Accepter l'entrant</b> et <b>Accepter les deux</b>. Les conflits dont la réponse est certaine se résolvent d'eux-mêmes, et une résolution déjà faite est réutilisée.</li>
        <li>Avant que Git ne remplace un fichier qu'il ignore, comme un <code>.env</code> local, cozzle s'arrête et vous indique lequel.</li>
        <li>Recherche, et colonnes redimensionnables par glisser ; dans un onglet étroit, la vue défile horizontalement.</li>
      </ul>
      <p><a href="docs/wiki/Git-Graph.md">En savoir plus →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/git-graph.gif" width="480" alt="L'onglet graphe Git avec les couloirs de branches, les détails d'un commit et le menu contextuel"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Éditeur de fichiers</h3>
      <p>Ouvrez un fichier depuis l'arborescence et modifiez-le à côté de vos agents, avec la coloration syntaxique pour 35 langages et des serveurs de langage pour la complétion, l'accès à la définition, les références, le renommage et le formatage. Les problèmes s'affichent dans la ligne, et <b>Corriger avec l'agent</b> en confie un à votre agent. Sélectionnez quelques lignes et posez une question avec <b>Demander à l'agent</b> ; une modification proposée s'affiche sous forme de diff, à <b>Appliquer</b> ou <b>Ignorer</b>.</p>
      <ul>
        <li>Une arborescence aux couleurs de l'état Git, qui crée, renomme, déplace, copie et supprime (vers la Corbeille).</li>
        <li>Curseurs multiples, sélection en colonne, extension de la sélection selon la syntaxe, aller au fichier ou au symbole, retour et avance, et barres de modifications par rapport au dernier commit avec <b>Annuler la modification</b>.</li>
        <li>Les serveurs de langage fournissent aussi des cartes de survol et de signature, les implémentations, le renommage avec aperçu, le formatage à l'enregistrement et les symboles de l'espace de travail. Les indications proposent <b>Faire confiance</b>, <b>Installer</b> ou <b>Réessayer</b> en un clic.</li>
        <li>Un compteur de problèmes dans le coin, <code>F8</code> et <code>⇧F8</code> pour passer d'un problème à l'autre, et des corrections rapides depuis la carte de survol ou au clavier.</li>
        <li>ESLint, Biome et Ruff tournent à côté du serveur de langage quand le projet a leur configuration ; leurs problèmes et corrections rapides s'affichent au même endroit.</li>
        <li>Quand le projet a une configuration de formateur, l'enregistrement formate le fichier avec (Prettier, Biome, Ruff, rustfmt ; gofmt pour Go), dans les dossiers de confiance.</li>
        <li>Un panneau <b>Problèmes</b> liste les problèmes des fichiers ouverts par fichier ; un clic y mène, <b>Corriger avec l'agent</b> le confie à votre agent.</li>
        <li>Touches Vim en option, et un débogueur pour Python ainsi que pour C, C++, Rust et Swift.</li>
        <li>Qui a modifié la ligne du curseur, quand et dans quel commit.</li>
        <li>Les fichiers jusqu'à 20 Mo s'ouvrent en modification, jusqu'à 50 Mo en lecture seule ; le retour à la ligne des lignes longues et les serveurs de langage se désactivent là où ils ralentiraient la saisie.</li>
        <li>Les erreurs sont expliquées en langage clair, avec une solution : <b>Recharger depuis le disque</b> ou <b>Garder mes modifications</b> quand un fichier a changé sur le disque, <b>Réessayer</b> quand un enregistrement échoue. Les onglets non enregistrés sont marqués et demandent confirmation avant de se fermer.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md">En savoir plus →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/editor.gif" width="480" alt="L'éditeur de fichiers affiche un problème dans la ligne, et Corriger avec l'agent l'envoie à l'agent"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Images et vidéos</h3>
      <p>Regardez une image ou une vidéo sans quitter cozzle. Les images s'ouvrent dans une visionneuse avec zoom, animation et détails : dimensions, couleur, appareil, date et lieu.</p>
      <ul>
        <li>Laissez le pointeur sur le chemin d'une image dans le terminal pour la voir à côté, et faites ⌘-clic pour l'ouvrir dans la visionneuse.</li>
        <li>Un SVG bascule entre image et texte.</li>
        <li>Les images jointes à Claude Code, celles qu'il lit et celles que dessinent ses mods s'affichent aussi dans le terminal.</li>
        <li>Les vidéos (MP4, MOV, WebM) se lisent dans la même visionneuse, avec durée, codec, fréquence d'images et débit. <code>cozzle media</code> modifie le titre, l'auteur, les mots-clés et la date, ou supprime le lieu.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md#view-an-image">En savoir plus →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/images.png" width="480" alt="Dans le terminal, un script liste les captures qu'il a enregistrées et l'aperçu d'une page de boutique s'affiche sous le dernier chemin ; à côté, la visionneuse montre une image de montagnes au coucher du soleil avec sa taille, sa date de prise de vue et l'appareil photo"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Terminaux, onglets et sous-fenêtres</h3>
      <p>Les onglets de terminal tournent sur le moteur Ghostty et peuvent reprendre votre police et vos couleurs Ghostty. Ils continuent de tourner quand cozzle redémarre ou se met à jour, et chaque onglet prend le nom de ce qui y tourne, comme Claude Code ou <code>npm run dev</code>. Scindez la vue en sous-fenêtres, faites glisser les onglets de l'une à l'autre, et gardez plusieurs projets ouverts comme espaces de travail.</p>
      <ul>
        <li>Recherche dans l'historique de défilement, ouverture d'un lien dans le navigateur cozzle ou dans votre navigateur par défaut, et collage d'une image que l'agent lira. Les fichiers collés ou déposés sur un terminal s'insèrent sous forme de chemins, et un collage de plusieurs lignes demande d'abord confirmation.</li>
        <li>Un menu contextuel pour copier, coller, effacer, scinder ou ouvrir un terminal dans le même dossier ; les touches d'édition de ligne de macOS comme <code>⌘←</code> et <code>⌥⌫</code> ; des réglages de police, de thème, de curseur, de sonnerie, de défilement et d'historique.</li>
        <li>Fermer un onglet où un programme tourne demande d'abord confirmation. Si vous quittez pendant que quelque chose tourne, choisissez <b>Tout arrêter et quitter</b> ou <b>Continuer en arrière-plan</b>.</li>
        <li>Quatre types d'onglet : terminal, navigateur, graphe Git et éditeur de fichiers. Renommez-les, réordonnez-les, dupliquez-les et fermez-les ; l'icône d'un onglet montre ce qui y tourne. Les deux barres latérales se redimensionnent ou se masquent.</li>
        <li>Les <b>sous-espaces de travail</b> regroupent les onglets d’une même tâche sous un nom dans la barre latérale. Cliquez sur le nom pour ne voir que ses onglets, repliez-le ou filtrez les notifications. L’onglet qu’un agent ouvre rejoint le groupe de son terminal.</li>
        <li><b>Copier l’ID de l’onglet</b> copie une ligne à coller à un agent, avec l’onglet et la commande pour le piloter.</li>
        <li>Un clic droit sur un onglet montre l’agent qui y travaille et permet d’aller à cet agent.</li>
        <li>Une palette de commandes pour toutes les actions, et l'affichage des raccourcis quand vous maintenez <code>⌘</code>.</li>
      </ul>
      <p><a href="docs/wiki/Terminal.md">En savoir plus →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/terminal.gif" width="480" alt="Des onglets de terminal répartis en sous-fenêtres, dont un onglet glissé vers une nouvelle sous-fenêtre"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Relire ce que les agents ont changé</h3>
      <p><b>Modifié par l’IA</b>, sous l'arborescence, liste les fichiers qu'un agent est en train de modifier, avec le nom de l'agent. Avant chaque tour de Claude Code, Gemini CLI, Qwen Code et GitHub Copilot CLI, cozzle enregistre un point de contrôle des fichiers de l'espace de travail, à part de votre historique Git : vous voyez ce qu'un tour a changé et pouvez restaurer les fichiers à n'importe quel tour précédent. Dans le panneau Modifications, commentez des lignes d'une modification et envoyez les commentaires à l'agent qui a modifié le fichier en dernier.</p>
      <ul>
        <li>Stage, unstage, annulation, commit, amend, <b>Commit et push</b> et <b>Commit et synchro</b> par dépôt.</li>
        <li>La carte de pull request affiche les checks, la décision de revue et les commentaires ouverts, et envoie en un clic un log en échec ou les commentaires à l'agent.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#checkpoints">En savoir plus →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/review.gif" width="480" alt="Les points de contrôle listent les fichiers modifiés par un tour d'agent et les restaurent à ce point"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Ce que charge chaque agent</h3>
      <p>Le panneau Agent a un onglet par agent trouvé sur votre ordinateur ou dans le projet : vous voyez avec quoi il travaille avant de lui confier une tâche.</p>
      <ul>
        <li>Ses instructions, règles, skills, sous-agents, commandes, serveurs MCP et hooks, avec le fichier dont chacun provient.</li>
        <li><b>Sessions</b> liste les sessions antérieures, et un clic en reprend une.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#agent">En savoir plus →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/agent-panel.png" width="480" alt="Le panneau Agent avec un onglet pour chacun des cinq agents, affichant les skills que Claude Code charge dans le projet"></td>
  </tr>
</table>

### Et aussi

**Agents et alertes** ([détails](docs/wiki/AI-Agents.md))
- Lancez `claude` ou `codex` dans un terminal cozzle, comme d'habitude. cozzle explique à l'agent comment utiliser le navigateur, les terminaux et l'éditeur ; il n'y a rien à configurer.
- L'onglet de chaque agent affiche sa branche et un badge **En cours**, **En attente de saisie** ou **Terminé**. Les onglets comptent les notifications non lues, et **À traiter** rassemble toutes les demandes ouvertes en haut des Notifications.
- Les demandes d'autorisation, les questions et les approbations de plan s'affichent dans une carte avec **Autoriser**, **Autoriser pour la session**, **Refuser** ou les options proposées, et **Aller au terminal** vous amène à l'onglet qui a demandé. Pour un plan, vous choisissez si Claude Code continue seul ou demande à chaque édition, et le bouton indique le mode dans lequel il continue. La carte montre la demande entière, et sur macOS, Linux et Windows la notification système propose **Refuser** ([détails](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)).
- Tant que la demande de l'agent n'est pas affichée dans son terminal, les boutons de la carte sont désactivés et elle indique **Répondez dans le terminal**. Ils se réactivent dès que la demande s'affiche.
- Des notifications système pour les tours terminés, les demandes et les échecs ; chaque type et son son se désactivent séparément ([détails](docs/wiki/Settings.md#general)). Quand plusieurs onglets reprennent la même session Claude Code, seul le plus récent se signale. Sur macOS, elles sont regroupées par espace de travail, par onglet ou toutes ensemble.
- Les sous-agents apparaissent sous l'onglet qui les a lancés, avec leur état ; un clic vous mène à un sous-agent Claude Code en cours dans le terminal de son agent, où vous pouvez lui écrire ; les autres affichent leur journal à côté de l'agent principal ([détails](docs/wiki/AI-Agents.md#subagents)). Les commandes et moniteurs que Claude Code laisse tourner après un tour y figurent aussi. Les coéquipiers d'une équipe d'agents s'ouvrent en onglets à côté de leur responsable et sont listés sous son onglet, où un clic ferme ceux qui ont terminé.
- Les sessions Claude Code envoyées en arrière-plan apparaissent dans la barre latérale avec leur état. Un clic les ouvre dans un onglet, et une notification vous prévient quand elles ont besoin de vous ([détails](docs/wiki/AI-Agents.md#see-background-sessions)). Sous macOS et Linux.
- Les agents pilotent n'importe quel onglet par son ID : ils tapent du texte, envoient des touches comme Ctrl+C, attendent une sortie, lisent le texte non enregistré d'un éditeur, et enregistrent, rechargent ou déplacent des onglets. Avant qu'un agent écrive dans un terminal qu'il n'a pas ouvert, vous choisissez **Autoriser**, **Autoriser pour cet onglet** ou **Refuser** ([détails](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)). **Autoriser pour cet onglet** reste valable après un redémarrage de cozzle.
- Les agents créent des commits, poussent et ouvrent des pull requests avec `cozzle git` et `cozzle pr` ; chaque modification attend d'abord votre accord ([détails](docs/wiki/Cozzle-CLI.md)).
- Les agents reprennent un onglet qu'ils ont laissé inactif avant d'en ouvrir un autre. Les onglets que vous avez ouverts, regardez ou avez touchés restent les vôtres ([détails](docs/wiki/Cozzle-CLI.md#reused-tabs)).
- Les agents modifient les réglages avec `cozzle settings set`. Une modification qui affaiblit une protection, comme l'avertissement au collage, attend que vous choisissiez **Autoriser** ([détails](docs/wiki/Cozzle-CLI.md#change-settings)).
- Les agents peuvent utiliser les mêmes fonctions que vous : actions Git, fichiers, pull requests, points d'arrêt, serveurs de langage et identifiants enregistrés. Ce qui supprime, publie ou installe quelque chose attend votre autorisation ([détails](docs/wiki/Cozzle-CLI.md#other-commands)).
- La barre d'état affiche, pour chaque agent en cours, le modèle, le contexte restant et les quotas : 5 heures, hebdomadaire, hebdomadaire par modèle et usage supplémentaire.
- L'ordinateur ne se met pas en veille pendant qu'un agent travaille. Ignorer les demandes d'autorisation est un interrupteur facultatif, désactivé par défaut.
- Écris des règles une fois dans les Réglages, pour tous les espaces de travail ou un seul, et chaque agent que tu lances dans cozzle les reçoit.

**Pull requests et tickets** ([détails](docs/wiki/GitHub.md))
- Le panneau Modifications affiche la pull request de la branche via votre `gh` connecté, avec **Créer une PR** et **Fusionner** (confirmé sur place).
- **Tickets** liste les tickets ouverts ; **Démarrer** crée un worktree, ouvre un onglet `#123` et lance votre agent sur le ticket. Au-delà de la limite d'agents, les tickets attendent dans une file.
- GitLab (gitlab.com et auto-hébergé) fonctionne de la même façon via `glab`, ainsi que Gitea et Forgejo via `tea`, sans commentaires de revue ni logs. Bitbucket n'a droit qu'aux liens. Un serveur auto-hébergé se déclare dans le réglage `gitHosts` ; tout autre dépôt distant est traité comme du git simple.

**Dossiers distants et conteneurs**
- Faites glisser les espaces de travail dans la barre latérale pour les réordonner ; les worktrees suivent leur dépôt.
- Fermer un worktree ne supprime jamais de commits en silence : s'ils ne sont sur aucune branche, cozzle demande et peut les garder sur une nouvelle.
- **Ouvrir un dossier distant…** ouvre `utilisateur@hôte:/chemin` avec le `ssh` de votre système. Les terminaux et les agents tournent sur cet hôte et se reconnectent après un redémarrage ; les panneaux Fichiers, Recherche et Modifications, l'éditeur de fichiers et le graphe Git travaillent sur le serveur par la même connexion ([détails](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Identifiants SSH** (Réglages → Terminal) vous connectent à vos serveurs sans rien saisir, dans les terminaux et pour les fichiers. **Tester** vous dit si le serveur autorise un shell, SFTP ou les deux. L'onglet Fichiers envoie et télécharge par SFTP : déposez des fichiers, suivez la progression et choisissez quoi faire si le nom existe déjà. Les mots de passe et phrases secrètes restent dans le trousseau macOS ou le coffre chiffré, et les agents ont besoin de votre accord ([détails](docs/wiki/Security-and-Privacy.md#saved-ssh-logins)).
- **Nouvel agent en conteneur** lance Claude Code ou Codex dans `docker` ou `podman` avec seulement le dossier de l'espace de travail monté : ni dossier personnel, ni clés SSH, ni autres dépôts, toutes les capabilities retirées, et la connexion gardée dans un volume ([détails](docs/wiki/Agent-Containers.md)).
- **Utilisation de l'ordinateur** (macOS, expérimentale sous Linux avec X11 et sous Windows, désactivée par défaut) permet à un agent de voir et d'utiliser une autre app, comme les notes ou le courrier. Vous confirmez chaque app, une barre montre ce que fait l'agent et `⌃⌥Esc` l'arrête. Sur macOS, les agents peuvent aussi placer des repères dans l'app et vous y poser une question ([détails](docs/wiki/Computer-Use.md)).

**Recherche** ([détails](docs/wiki/Side-Panels.md#search))
- Cherchez dans tout l'espace de travail au fil de la saisie, avec respect de la casse, mot entier, expressions régulières et filtres d'inclusion ou d'exclusion. Remplacez une occurrence, un fichier ou tout.

**Réglages, mises à jour et rapports** ([détails](docs/wiki/Settings.md))
- Enregistrez chaque réglage pour tous les projets, ou dans un fichier de projet que votre équipe peut partager. Les réglages se recherchent, tous les raccourcis sont listés, et macOS a droit à une barre des menus complète.
- L'interface existe en 8 langues et suit la langue du système. Les animations se coupent quand le réglage système de réduction des animations est activé.
- **Autorisations** montre ce que cozzle peut utiliser sur macOS ; **Caméra** et **Micro** demandent d'abord l'accès à macOS, pour les sites web qui en ont besoin.
- **Mettre à jour** télécharge la nouvelle version, vérifie sa signature et sa somme de contrôle, puis redémarre là où vous étiez, terminaux toujours actifs ([détails](docs/wiki/Security-and-Privacy.md#update-signatures)).
- cozzle recherche une nouvelle version après le lancement, puis toutes les 6 heures. Dans Réglages → Général, **Heure de la recherche automatique** la place à une heure précise de la journée, et **Rechercher automatiquement les mises à jour** la désactive.
- Si cozzle plante ou se fige, il enregistre un rapport sur votre ordinateur, n'envoie rien, et vous propose le fichier au lancement suivant pour que vous puissiez le joindre à un ticket ([détails](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)).

Chaque requête réseau émise par cozzle est listée dans [Sécurité et vérification des versions](#security).

## Agents pris en charge

cozzle reconnaît ces agents quand vous les lancez dans un terminal cozzle ; c'est à vous de les installer et de vous y connecter. Chacun a son nom sur l'onglet, un badge **En cours**, l'ordinateur maintenu éveillé pendant qu'il travaille, et **En attente de saisie** quand il vous sollicite par ses hooks, une notification ou la sonnerie du terminal. Le tableau montre ce que cozzle fait en plus pour chacun, d'après ce que l'agent documente.

| Agent | Commande | En cours / En attente de saisie d'après | Demandes d'autorisation | Barre d'état | Après un redémarrage | Connaît les commandes cozzle |
|---|---|---|---|---|---|---|
| **Claude Code** | `claude` | Son propre état et ses hooks | Carte : autoriser, refuser ou choisir une option | Modèle, contexte, quotas | Même session | Oui |
| **Codex** | `codex` | Son propre état et ses notifications | Dans le terminal | Modèle, contexte, quotas | Même session | Oui |
| **Gemini CLI** | `gemini` | Hooks | Dans le terminal | Modèle, contexte | Même session | Avec l'extension depuis les Réglages |
| **Qwen Code** | `qwen` | Son propre état et ses hooks | Carte : autoriser ou refuser | Contexte | Même session | Courte note et skill au lancement |
| **GitHub Copilot CLI** | `copilot` | Hooks | Carte : autoriser ou refuser (mode par défaut) | — | Même session | Skill cozzle au lancement |
| **OpenCode** | `opencode` | Plugin (1.x) | Carte : autoriser ou refuser | Modèle, contexte | Même session | — |
| **Goose** | `goose` | Son propre état et la sonnerie | Dans le terminal | — | Dernière session | Courte note au lancement |
| **Amp** | `amp` | La sortie et la sonnerie | Dans le terminal | — | Dernière session | — |
| **Aider** | `aider` | La sortie et la sonnerie | Dans le terminal | — | Dernière session | — |
| **Cursor CLI** | `cursor-agent` | La sortie, et les notifications une fois activées | Dans le terminal | — | Dernière session | — |
| **Kiro CLI** | `kiro-cli` | La sortie, et les notifications une fois activées | Dans le terminal | — | Dernière session | — |
| **Crush** | `crush` | La sortie, et les notifications une fois activées | Dans le terminal | — | Dernière session | — |

Les sous-agents de la barre latérale s'affichent pour Claude Code, Codex, Gemini CLI, Qwen Code, GitHub Copilot CLI et OpenCode. cozzle ne transmet ses hooks qu'au lancement, par des fichiers qui lui appartiennent, et ne modifie jamais la configuration de votre agent ni le dépôt. Le branchement de chaque agent est détaillé dans [Agent support levels](docs/wiki/AI-Agents.md#agent-support-levels).

## CLI cozzle pour les agents

`cozzle` est une commande qui pilote l'application depuis un terminal cozzle : onglets, navigateur, fichiers, worktrees et notifications. Les agents la reçoivent automatiquement, avec son guide, quand vous lancez `claude` ou `codex` dans un terminal cozzle. Par exemple, `cozzle browser open http://localhost:3000` ouvre une page dans l'onglet de navigateur que vous voyez.

Toutes les commandes sont dans la page [cozzle CLI](docs/wiki/Cozzle-CLI.md) du wiki.

## Raccourcis clavier

| Action | macOS |
|---|---|
| Palette de commandes | `⇧⌘P` |
| Nouvel onglet terminal / navigateur / graphe Git | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Scinder à droite / en bas avec un nouveau terminal | `⌘D` / `⇧⌘D` |
| Onglet suivant / précédent | `⇧⌘]` / `⇧⌘[` |
| Aller à l'onglet 1–10 / à l'espace de travail 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Fichiers / Modifications / Recherche / Agent | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Demander à l'agent (dans l'éditeur) | `⇧⌘I` |
| Réglages | `⌘,` |

Tous les raccourcis, avec les touches pour Linux et Windows, sont dans [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md) sur le wiki.

<a id="security"></a>
<a id="enterprise"></a>
## Sécurité et vérification des versions

**Local d'abord.** cozzle tourne entièrement sur votre machine. Il n'y a ni compte cozzle ni serveur cozzle, et rien de votre code, de vos fichiers, de la sortie de vos terminaux ou de vos prompts n'est envoyé. Ce que vos agents envoient à leurs propres fournisseurs reste entre vous et ces outils ; cozzle ne le relaie pas et ne l'enregistre pas.

**Aucune télémétrie.** Le code source ne contient ni analytique, ni suivi d'utilisation, ni rapport de plantage. Toutes les requêtes sortantes sont listées ci-dessous : vous pouvez vérifier.

<a id="network-access"></a>
**L'accès réseau, sans exception.** En dehors des pages que vous (ou un agent) ouvrez dans un onglet de navigateur, cozzle n'effectue que ces requêtes :

| Quand | Requête | Ce qui est envoyé |
|---|---|---|
| Un onglet graphe Git affiche les auteurs des commits | Image d'avatar depuis Gravatar (`gravatar.com/avatar/<md5>`). Pour les adresses `users.noreply.github.com`, depuis GitHub (`avatars.githubusercontent.com`, `github.com`). Si l'`origin` du dépôt est sur github.com, d'abord `GET https://api.github.com/repos/<owner>/<repo>/commits` pour trouver l'avatar GitHub de l'auteur | Gravatar : uniquement le hash MD5 de l'e-mail de l'auteur. Noreply GitHub : l'identifiant ou le login déjà public dans l'adresse. API GitHub : le nom du dépôt et les hash de commit, jamais l'e-mail ni de jeton de connexion. Les images sont mises en cache dans `~/.cache/cozzle/avatars-v2`. Une réponse « pas d'image » est mémorisée un jour ; les erreurs réseau ne le sont pas. |
| Vous tapez dans la barre d'adresse autre chose qu'une adresse | Une recherche avec le moteur choisi dans Réglages → Navigateur → Moteur de recherche : Google (par défaut), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE ou UOL | Seulement le texte saisi. |
| cozzle cherche une nouvelle version : 10 secondes après le lancement, puis toutes les 6 heures, et quand vous choisissez Rechercher des mises à jour… dans le menu | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Mettre à jour** télécharge ensuite le zip de la version et `SHA256SUMS.txt` depuis `github.com`, `release-assets.githubusercontent.com` et `objects.githubusercontent.com`. Dans une version compilée depuis les sources, **Installer** exécute à la place `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` dans un onglet de terminal visible, qui récupère le script sur `raw.githubusercontent.com` puis les fichiers de version ci-dessus. | Rien. Aucun identifiant, seulement l'en-tête `User-Agent: cozzle/<version>`. Pour arrêter la vérification automatique, désactivez Réglages → Général → Rechercher automatiquement les mises à jour, ou mettez `"updateCheck": false` dans `~/.config/cozzle/settings.json`. Un fichier de réglages d'espace de travail ne peut ni l'activer ni la désactiver. Pour vérifier à une heure fixe, choisissez une heure dans Réglages → Général → Heure de la recherche automatique (`"updateHour": 3`). |

**L'usage de Claude ne passe pas par le réseau.** cozzle ne lit ni votre jeton de connexion Claude Code ni le Trousseau, et n'appelle aucune API d'usage. Le modèle, le contexte et les quotas viennent de la ligne d'état de Claude Code elle-même, sur votre machine, et l'usage de Codex de son journal de session. ([fonctionnement](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage))

**La CLI est locale et cloisonnée.** La commande `cozzle` n'atteint l'application que sur cet ordinateur, avec un jeton aléatoire que seuls les terminaux ouverts par cozzle reçoivent. Les autres ordinateurs ne peuvent pas l'atteindre, et les requêtes sans jeton sont rejetées. ([détails](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel))

**Pas de contrôle à distance depuis un téléphone, et c'est voulu.** cozzle n'a ni application mobile, ni serveur relais, ni appairage pour piloter vos agents depuis un téléphone ou un autre réseau. Une telle fonction supposerait un relais cloud ou un port ouvert capable d'écrire dans des terminaux qui contiennent votre code et vos identifiants ; cozzle s'en passe donc. Tout se pilote depuis l'ordinateur sur lequel il tourne.

**Les mises à jour sont signées.** Le fichier de sommes de contrôle de chaque version est signé avec la clé de l'équipe, et cozzle refuse une mise à jour dont la signature ou la somme ne correspond pas. ([détails](docs/wiki/Security-and-Privacy.md#update-signatures))

**Ce que cozzle garde sur le disque.** Les réglages, l'état à restaurer, ainsi que les cookies et les données de sites du navigateur pour que vous restiez connecté. cozzle n'enregistre jamais de jetons ni de clés Claude ou Codex. Réglages → Navigateur → Avancé → Données de sites → **Effacer…** supprime les données du navigateur. ([tous les fichiers](docs/wiki/Security-and-Privacy.md#what-stays-on-disk))

**cozzle ne donne jamais les mots de passe enregistrés aux agents.** Sur macOS, les mots de passe restent dans le Trousseau, où un élément appartient à l'application qui l'a enregistré. Sous Linux et Windows, n'importe quel programme lancé par le même utilisateur peut lire le stockage de mots de passe du système ; cozzle garde donc les identifiants dans son propre coffre, chiffré et déverrouillé par un mot de passe principal. Les agents peuvent saisir un identifiant sur le site exact, mais ne reçoivent pas le mot de passe, et vous seul pouvez lancer une demande de clé d'accès. Une extension ou un script utilisateur que vous avez autorisé peut lire ce qui est rempli sur ses pages, même si c'est un agent qui vous a demandé de l'ajouter. ([détails](docs/wiki/Browser.md#saved-logins))

**Vous gardez la main sur les autorisations des agents.** Ignorer les demandes d'autorisation est désactivé par défaut, et vous seul pouvez l'activer, dans les Réglages. Un fichier de réglages fourni avec un projet peut le désactiver, jamais l'activer. ([détails](docs/wiki/AI-Agents.md#skip-permission-prompts)) Tant qu'un agent tourne ainsi, cozzle ne redemande pas pour les fichiers, Git et les pull requests que son propre shell pourrait déjà gérer, et note chaque action dans les Notifications. Il autorise aussi la plupart des demandes que Claude Code fait encore dans ce mode. Les demandes avec une question, un plan ou une commande qui supprime des fichiers attendent votre réponse, sauf les suppressions sans ambiguïté dans le dossier de travail. Ces suppressions ne passent pas par la corbeille : les fichiers non commités sont irrécupérables. Vous choisissez dans les Réglages lesquelles passent. Les réglages, les identifiants enregistrés et les données du navigateur demandent toujours. ([détails](docs/wiki/AI-Agents.md#skip-cozzles-cards-in-that-mode))

**Le contenu lu par les agents est traité comme des données.** Les pages web, les fichiers, la sortie des terminaux et celle d'autres agents peuvent contenir du texte écrit pour orienter un agent. Le guide de cozzle demande aux agents de ne prendre d'instructions que de vous, et de demander avant d'agir sur une requête venue d'un contenu. ([détails](docs/wiki/Security-and-Privacy.md#content-that-agents-read))

**Des limites pour les agents qui lancent des agents.** Une requête lance au plus 4 agents, un dépôt contient au plus 8 worktrees issus de tels lancements, et vous recevez une notification chaque fois qu'un agent en lance d'autres. La tâche est transmise comme une donnée et n'est jamais exécutée comme une commande. ([détails](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task))

**Corriger avec l'agent et Demander à l'agent n'envoient du code que lorsque vous cliquez.** Une réponse ponctuelle peut lire des fichiers, mais ne peut ni exécuter de commandes ni modifier les fichiers ; elle s'arrête après 3 minutes par défaut, et une modification proposée n'est appliquée que si vous cliquez sur **Appliquer**. ([détails](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent))

**Les fichiers d'un projet ne peuvent pas exécuter de code.** Un fichier de réglages fourni avec un dépôt ne peut modifier que des réglages d'apparence et de confort, et les serveurs de langage ne démarrent que dans les dossiers auxquels vous faites confiance. ([détails](docs/wiki/Security-and-Privacy.md#workspace-settings-file))

**Des actions Git prudentes.** Le graphe Git demande confirmation avant un hard reset, un push forcé et chaque suppression de branche ou de tag. Le push forcé n'utilise que la forme sûre, qui refuse d'écraser des commits distants que vous n'avez pas récupérés. ([détails](docs/wiki/Security-and-Privacy.md#git-graph))

**Open source, sous licence permissive.** cozzle tient dans une seule base de code Rust, sous [licence MIT](LICENSE), que vous pouvez lire, compiler et auditer vous-même. Les entreprises peuvent l'utiliser en interne ou commercialement, le modifier et le redistribuer sans frais, sans inscription ni décompte de postes, et n'ont jamais à publier leur propre code. La seule condition est de conserver la mention de copyright et de licence dans les copies ; il est fourni tel quel, sans garantie. Aucune dépendance n'est exclusivement sous GPL. ([détails](docs/wiki/Security-and-Privacy.md#license))

## Comment cozzle est vérifié

- **À chaque push et pull request**, cozzle est compilé et testé sur macOS, Linux et Windows, et Clippy tourne avec les avertissements traités comme des erreurs.
- **Les dépendances** viennent uniquement de crates.io et sont vérifiées par cargo-deny contre la base d'avis RustSec et une liste de licences compatibles avec MIT. Dependabot propose des mises à jour chaque semaine.
- **L'analyse statique** passe par CodeQL, et OpenSSF Scorecard note chaque semaine les pratiques de sécurité du dépôt (badge ci-dessus).
- **Les tests de propriétés et le fuzzing** bombardent d'entrées aléatoires les analyseurs qui lisent des données externes (sortie de Git, réponses de serveurs, URL distantes, extraits). Ils repèrent les plantages sur entrée malformée avant la sortie d'une version. Le fuzzing tourne à chaque pull request vers `main` et une fois par semaine.
- **Les versions** sortent du workflow de publication, avec des sommes de contrôle signées, une signature Sigstore, une provenance SLSA Build Level 3 et un SBOM CycloneDX.

Détails : [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md).

## Pour les organisations

- **Des réglages fixés par votre service informatique.** Un profil de configuration macOS déployé par votre MDM, une clé de registre Windows ou un fichier sous Linux peuvent désactiver l'option qui ignore les demandes d'autorisation, les extensions, les scripts utilisateur, les identifiants enregistrés, la recherche de mises à jour, Corriger avec l'agent / Demander à l'agent, les dossiers distants et le mode design, garder **Demander avant que les agents utilisent des identifiants enregistrés** activé, et limiter les agents avec lesquels cozzle fonctionne ainsi que le nombre qui démarrent à la fois. Ils peuvent aussi empêcher les agents de taper dans d'autres onglets, imposer l'exécution des agents en conteneur ou désactiver les conteneurs d'agents, et fixer l'heure de la recherche automatique de mises à jour. Ces lignes affichent **Géré par votre organisation**, et les utilisateurs ne peuvent pas les modifier.
- **Des téléchargements vérifiables.** Chaque fichier de version porte une preuve de compilation GitHub (`gh attestation verify <file> -R teamBuzzle/cozzle`) et une somme de contrôle signée : une équipe de sécurité peut approuver cozzle avant même qu'il ait une signature de code de la plateforme ([détails](docs/wiki/Security-and-Privacy.md#update-signatures)).
- **Un journal d'audit local.** Une ligne par action d'agent (commandes, pages ouvertes, réponses aux autorisations, identifiants remplis, fusions de worktree), dans un fichier qui reste sur cet ordinateur. Les mots de passe et le texte saisi n'y sont jamais écrits. Une stratégie peut l'activer d'office et fixer l'endroit où il est écrit.
- **Fonctionne derrière un proxy d'entreprise.** Les terminaux gardent vos réglages de proxy et de certificats, et la recherche de mises à jour de cozzle suit le proxy du système.

Mise en place, avec des fichiers d'exemple : [For organizations](docs/wiki/For-Organizations.md). Pour un questionnaire de sécurité : [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md).

## Compiler depuis les sources

Il vous faut une toolchain Rust stable récente (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # produit target/release/cozzle et target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # ouvre des dossiers comme espaces de travail ; sans argument, restaure la dernière session
```

Sur macOS, `scripts/bundle-dev.sh release` compile et ouvre une `cozzle.app` de développement. Prérequis et détails : [Getting started](docs/wiki/Getting-Started.md#build-from-source).

## Plateformes prises en charge

- **macOS** est la plateforme principale ; l'équipe développe dessus et s'en sert tous les jours.
- **Linux** (x86_64, aarch64) **et Windows** (x86_64) sont pris en charge à part entière : la CI les compile et les teste à chaque push sur `main`, sur les pull requests et chaque semaine. Les terminaux, les agents, Git, les fichiers, le navigateur, **Mettre à jour** (sur place, signature vérifiée), le maintien en éveil, les notifications et les identifiants enregistrés fonctionnent comme sur macOS.
- **Uniquement sur macOS et Windows :** les extensions du navigateur. **Uniquement sur macOS :** la barre des menus et l'ouverture de la fenêtre de la barre d'outils d'une extension. Sous Windows, les terminaux qui survivent à un redémarrage demandent Windows 10 version 1803 ou ultérieure.
- L'intégration des agents nécessite zsh, bash ou sh. L'interface existe en anglais, coréen, japonais, chinois simplifié, espagnol, portugais du Brésil, allemand et français ; choisissez-la dans Réglages → Général → Langue.

Tableau complet : [Platform support](docs/wiki/Platform-Support.md).

## Contribuer et donner son avis

cozzle est développé par l'équipe Buzzle, et les pull requests de tout le monde sont les bienvenues. Pour un changement important, ouvrez d'abord un ticket afin de vous accorder sur l'approche, puis suivez les [étapes des pull requests](CONTRIBUTING.md#pull-requests). Vous pouvez aussi [ouvrir un ticket](https://github.com/teamBuzzle/cozzle/issues/new/choose) pour un bug, une demande de fonctionnalité ou une question, dans la langue de votre choix. Les guides d'utilisation se trouvent dans le [wiki](https://github.com/teamBuzzle/cozzle/wiki).

cozzle tourne à côté de vos terminaux, de vos sessions de navigateur et de vos identifiants : un membre de l'équipe relit donc chaque ligne d'une pull request externe, et seule l'équipe fusionne. Chaque changement est ainsi vérifié avant de sortir, et les promesses de confidentialité restent vérifiables, tandis que la licence MIT vous laisse toujours auditer, forker et tout modifier. [En savoir plus](CONTRIBUTING.md#why-cozzle-works-this-way).

L'équipe Buzzle développe et exploite Buzzle sans interruption depuis février 2022, et cozzle est l'outil dont elle se sert chaque jour pour cela. Il est maintenu parce que l'équipe en dépend : des versions signées fréquentes, une vérification hebdomadaire des dépendances et des changements en amont, et une licence qui permet à votre organisation de compiler et signer sa propre copie à tout moment. [Détails](SECURITY.md#who-maintains-cozzle-and-for-how-long).

Signalez les vulnérabilités de sécurité en privé via un [avis de sécurité](https://github.com/teamBuzzle/cozzle/security/advisories/new), et non dans un ticket public. Voir [SECURITY.md](SECURITY.md) et [CONTRIBUTING.md](CONTRIBUTING.md).

Documents du projet : [Gouvernance](GOVERNANCE.md), [Code de conduite](CODE_OF_CONDUCT.md), [Feuille de route](ROADMAP.md), [Architecture](docs/ARCHITECTURE.md), [Dossier d'assurance](docs/ASSURANCE_CASE.md).

## Licence

MIT. Voir [LICENSE](LICENSE). Chaque téléchargement contient aussi les licences des logiciels open source présents dans cozzle (`THIRD-PARTY-NOTICES.txt`).

Claude Code, Codex et les autres noms de produits sont des marques de leurs propriétaires. cozzle n'est pas affilié à ces derniers.
