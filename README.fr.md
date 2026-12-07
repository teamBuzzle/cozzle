[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | **Français** | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="Icône de cozzle"></p>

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

cozzle est un environnement de développement agentique (ADE, Agentic Development Environment) : une seule fenêtre native dans laquelle vous et vos agents de code (Claude Code et Codex) partagez des terminaux, un navigateur, l'historique Git et les fichiers. Il est développé par l'équipe Buzzle en Rust avec [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="Un agent signale un bouton qui déborde sur la page, le corrige et vérifie ; plusieurs agents affichent leur état côte à côte ; une demande d'autorisation est acceptée depuis une carte"></p>

## Points forts

- **Les agents utilisent le navigateur que vous voyez.** Claude Code et Codex ouvrent des pages, cliquent, remplissent des formulaires, lisent la console et le réseau, et dessinent des cadres et des étiquettes sur la page, dans l'onglet de navigateur que vous avez sous les yeux.
- **Confiez une tâche à plusieurs agents, puis comparez.** Chaque agent travaille dans son propre git worktree. **Essayer avec plusieurs agents…** les lance sur la même tâche, **Comparer côte à côte** affiche les résultats en colonnes et **Fusionner celui-ci et fermer les autres** garde le meilleur.
- **Conçu pour faire tourner plusieurs agents.** Scindez la vue en sous-fenêtres. L'onglet d'un agent qui vous attend reçoit un point jaune, les onglets affichent leur nombre de notifications non lues et **À traiter** apparaît en haut des Notifications.
- **Répondez aux demandes d'autorisation sans chercher le terminal.** Les demandes d'autorisation et les questions de Claude Code, ainsi que les demandes d'autorisation de Qwen Code, GitHub Copilot CLI et OpenCode, s'affichent dans une carte ; cliquez sur **Autoriser**, **Refuser** ou une option, allez à l'onglet avec **Aller au terminal**, ou utilisez les boutons de la notification système.
- **Passez du code à un agent depuis l'éditeur.** **Corriger avec l'agent** sur un problème et **Demander à l'agent** sur une sélection n'envoient du code que lorsque vous cliquez, et une modification proposée n'est appliquée que si vous l'approuvez.
- **Les sessions reviennent.** Rouvrez cozzle : espaces de travail, onglets, sous-fenêtres et adresses de navigateur reviennent, et les agents reprennent où ils en étaient. Quittez avec **Continuer en arrière-plan** et les terminaux continuent de tourner.
- **Quotas et contexte dans la barre d'état.** Les quotas sur 5 heures et hebdomadaires et le contexte restant de chaque agent en cours, lus localement depuis la ligne d'état de Claude Code.
- **Natif, local d'abord, MIT.** Rust + gpui, le moteur de terminal Ghostty et la vue web du système. Pas de compte, pas de serveur cozzle, pas de télémétrie.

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

Linux (x86_64 et aarch64 ; glibc 2.39 ou plus récent, comme Ubuntu 24.04, avec WebKitGTK 4.1) : la même commande installe `cozzle` et `cozzle-cli` dans `~/.local/bin` et une entrée de menu dans `~/.local/share/applications`. Relancez-la pour mettre à jour ; **Mettre à jour** sur la carte de mise à jour remplace aussi les deux fichiers sur place.

Windows (x86_64) : téléchargez `cozzle-<version>-windows-x86_64.zip` depuis [Releases](https://github.com/teamBuzzle/cozzle/releases), décompressez-le et lancez `cozzle.exe`. Les binaires ne sont pas signés, SmartScreen peut donc afficher un avertissement au premier lancement (Informations complémentaires → Exécuter quand même).

## Fonctionnalités

Chaque fonctionnalité tient ici en une ligne. Les commandes, les options et les noms des réglages se trouvent dans le [wiki](docs/wiki/Home.md).

**Espaces de travail, onglets et sous-fenêtres** ([détails](docs/wiki/Workspaces-and-Tabs.md))
- Ouvrez plusieurs dossiers de projet comme espaces de travail, chacun avec ses propres onglets.
- **Ouvrir un dossier distant…** ouvre `utilisateur@hôte:/chemin` avec le `ssh` du système : les terminaux et les agents tournent sur cet hôte et se reconnectent après un redémarrage ; les panneaux Fichiers, Recherche et Contrôle de code source et l'éditeur travaillent sur le serveur par la même connexion ([détails](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Ouvrir un dossier distant…** ouvre `utilisateur@hôte:/chemin` avec le `ssh` du système : les terminaux et les agents tournent sur cet hôte et se reconnectent après un redémarrage (les panneaux Fichiers et Git restent réservés aux dossiers locaux) ([détails](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Nouvel agent en conteneur** lance Claude Code ou Codex dans `docker` ou `podman` en ne voyant que le dossier de l’espace de travail : ni dossier personnel, ni clés SSH, ni autres dépôts, aucune capability, et la connexion reste dans un volume ([détails](docs/wiki/Agent-Containers.md)).
- Quatre types d'onglet : terminal, navigateur, graphe Git et éditeur de fichiers.
- Scindez la vue en sous-fenêtres, chacune avec sa barre d'onglets ; faites glisser un onglet vers le bord d'une sous-fenêtre pour scinder à cet endroit, et faites glisser une bordure pour redimensionner.
- Renommez, réordonnez, dupliquez et fermez les onglets ; l'icône d'un onglet indique le programme ou la page qu'il contient.
- **Copier l’ID de l’onglet** dans le menu contextuel d’un onglet ou la palette de commandes copie le numéro qu’utilisent les agents, pour dire « contrôle l’onglet 7 » ; l’info-bulle de l’onglet l’affiche aussi.
- La palette de commandes exécute n'importe quelle action par son nom.
- Maintenez `⌘` quelques secondes pour afficher les raccourcis sur les boutons et les onglets.
- Redimensionnez ou masquez la barre latérale gauche et le panneau de droite.
- Restauration de session : rouvrez cozzle et vos espaces de travail, onglets, sous-fenêtres, adresses de navigateur et fichiers ouverts reviennent.
- Les animations sont désactivées lorsque le réglage système « Réduire les animations » est activé.

**Agents en parallèle** ([détails](docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent))
- Un git worktree par agent : lancez Claude Code, Codex ou un terminal dans son propre worktree et sa propre branche depuis le menu contextuel d'un dépôt.
- Le worktree s'ouvre comme espace de travail sous son dépôt et affiche sa branche et ses modifications non validées.
- **Fusionner et fermer le worktree** ramène la branche dans le dépôt et fait le ménage ; **Fermer le worktree** conserve la branche.
- **Essayer avec plusieurs agents…** confie la même tâche à quatre agents au plus, chacun dans son propre worktree.
- **Comparer côte à côte** affiche une colonne par tentative, avec ses modifications et un aperçu de sa page.
- **Prendre ce fichier** copie un fichier depuis une autre tentative.
- **Fusionner celui-ci et fermer les autres** garde la tentative que vous choisissez.
- Rien n'est forcé : un conflit arrête l'opération et ouvre le graphe Git, et le travail non validé n'est jamais jeté sans vous demander.
- Les agents peuvent créer et fusionner des worktrees eux-mêmes avec la CLI cozzle.

**GitHub, GitLab, Gitea, Forgejo, Bitbucket** ([détails](docs/wiki/GitHub.md))
- Le panneau Git affiche la pull request de la branche avec ses checks, la décision de revue et les commentaires non résolus, via votre `gh` déjà connecté. **Créer une PR**, **Fusionner** (confirmé sur place), et envoyer en un clic à l'agent les logs des checks en échec ou les commentaires de revue.
- **Tickets** liste les tickets ouverts du dépôt ; **Démarrer** crée un worktree, ouvre un onglet `#123` et lance votre agent sur le ticket. Au-delà de la limite d'agents, les tickets attendent dans une file.
- La même chose fonctionne sur GitLab (gitlab.com et auto-hébergé) via votre `glab` connecté, et sur Gitea et Forgejo via `tea` (sans commentaires de revue ni logs). Bitbucket n'a que des liens. Les serveurs auto-hébergés sont reconnus par leur nom ou par le réglage `gitHosts` ; tout autre serveur est du git simple.

**Agents et alertes** ([détails](docs/wiki/AI-Agents.md))
- Lancez `claude` ou `codex` dans un terminal cozzle comme d'habitude ; cozzle explique à l'agent comment utiliser le navigateur, les terminaux et l'éditeur, sans rien à configurer.
- La ligne d'onglet de chaque agent affiche sa branche et son état : **En cours** (qui pulse), **En attente de saisie** ou **Terminé**.
- Notifications pour les tours terminés, les demandes d'autorisation et les messages des agents, dans l'application et en notifications système ; cliquez sur l'une d'elles pour aller à son onglet.
- Les notifications système se désactivent par type (**Réponse requise**, **Tour terminé**, **Échecs**), tout comme leur **Son** ([détails](docs/wiki/Settings.md#general)).
- Quand plusieurs onglets reprennent la même session Claude Code, seul le plus récent reçoit son état et ses notifications ([détails](docs/wiki/AI-Agents.md#subagents)).
- Chaque onglet affiche son nombre de non lues, et **À traiter** rassemble toutes les demandes ouvertes en haut des Notifications.
- Carte d'autorisation : répondez à une autorisation, une question ou l'approbation d'un plan avec **Autoriser**, **Autoriser pour la session**, **Refuser** ou une ligne d'option (pour un choix multiple, cochez-en plusieurs puis **Envoyer**) ; **Aller au terminal** ouvre l'onglet qui a demandé, **×** ferme la carte, et elle disparaît dès que la demande reçoit une réponse, où que ce soit. Sur macOS et Linux, la notification système porte aussi les boutons ([détails](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)).
- Les sous-agents sont listés sous l'onglet qui les a lancés, avec leur état : **En cours**, **En attente de saisie**, **Terminé**, **Échec**, **Annulé** ou **Inconnu** ; cliquez sur l'un d'eux pour suivre son journal en direct, en lecture seule, à côté du principal ([détails](docs/wiki/AI-Agents.md#subagents)).
- Les coéquipiers d'une équipe d'agents s'ouvrent comme onglets de terminal à côté de leur responsable.
- Les agents pilotent n’importe quel onglet par son ID : écrire dans un terminal, envoyer des touches comme Ctrl+C, attendre une sortie, lire le texte non enregistré d’un éditeur, enregistrer, recharger et déplacer des onglets. Avant d’écrire dans un onglet de terminal qu’il n’a pas créé, une carte vous demande : **Autoriser**, **Autoriser pour cet onglet** ou **Refuser** ([détails](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)).
- La barre d'état affiche le modèle, le contexte restant et les quotas de chaque agent en cours (5 heures, hebdomadaire, hebdomadaire par modèle et usage supplémentaire).
- Le panneau Agent montre ce que Claude Code et Codex chargent dans l'espace de travail : règles, skills, sous-agents, commandes, serveurs MCP et hooks.
- La liste des sessions montre les sessions récentes ; **Reprendre cette session** en continue une.
- Après un redémarrage, les agents qui tournaient reprennent leur session dans le même onglet.
- Maintien en éveil : l'ordinateur ne se met pas en veille pendant qu'un agent travaille.
- Ignorer les demandes d'autorisation : un interrupteur facultatif, désactivé par défaut.
- Autres agents de terminal : Gemini CLI, Qwen Code, GitHub Copilot CLI et OpenCode signalent En cours, En attente et Terminé par des hooks que cozzle leur passe au lancement, et Gemini CLI, Qwen Code et OpenCode affichent aussi leur modèle et leur contexte dans la barre d'état. Goose, Amp, Aider, Cursor CLI, Kiro CLI et Crush ont le nom d'onglet, En cours d'après la sortie et En attente d'après leurs propres notifications ou leur cloche. Tous ont la reprise de session quand ils la documentent ; les demandes d'autorisation de Qwen Code, GitHub Copilot CLI (dans son mode par défaut) et OpenCode s'affichent dans la carte avec **Autoriser** et **Refuser**, avec réponse par leurs propres hooks, tandis que Gemini CLI, Codex et les autres se répondent dans le terminal (**Aller au terminal**) ([détails](docs/wiki/AI-Agents.md#agent-support-levels)).

**Terminal** ([détails](docs/wiki/Terminal.md))
- Les onglets de terminal tournent sur le moteur de terminal Ghostty et peuvent reprendre votre police et vos couleurs Ghostty.
- Les terminaux continuent de tourner quand cozzle redémarre ou se met à jour.
- Si vous quittez pendant qu'un programme tourne, choisissez **Tout arrêter et quitter** ou **Continuer en arrière-plan**.
- Un onglet prend le nom du programme qui y tourne, comme Claude Code ou `npm run dev`.
- Recherchez du texte dans le terminal, y compris dans l'historique de défilement.
- Cliquez sur un lien pour l'ouvrir dans le navigateur cozzle ou dans votre navigateur par défaut, ou pour le copier.
- Collez une image pour que Claude Code ou Codex la lise ; les fichiers sont collés sous forme de chemins, et un collage de plusieurs lignes demande confirmation.
- Menu contextuel : copier, coller, effacer, scinder et ouvrir un nouveau terminal dans le même dossier.
- Réglages de police, de taille, de thème de couleurs, de curseur, de sonnerie, de vitesse de défilement et d'historique ([détails](docs/wiki/Settings.md#terminal)).
- Les touches d'édition de ligne de macOS, comme `⌘←` et `⌥⌫`, fonctionnent comme dans les autres applications.
- Fermer un onglet où un programme tourne demande d'abord confirmation.

**Navigateur** ([détails](docs/wiki/Browser.md))
- Les onglets de navigateur utilisent la vue web du système ; connectez-vous une fois et tous les onglets restent connectés, y compris après un redémarrage.
- La barre d'adresse ouvre les adresses web et les fichiers locaux, et cherche avec le moteur de recherche de votre choix.
- Tailles d'appareil prédéfinies : ajusté, mobile, tablette, PC et TV ; dans un panneau étroit, la rangée défile horizontalement.
- Les agents cliquent, saisissent du texte et lisent la page, la console et le réseau dans l'onglet que vous voyez.
- Les agents dessinent des cadres, des surlignages, des flèches et des étiquettes sur la page pour vous montrer de quoi ils parlent.
- Outils de page (WebMCP) : quand un site propose des outils pour les agents IA, les agents s'en servent au lieu de cliquer dans la page.
- Mode design (macOS) : cliquez sur un élément de la page et écrivez ce qui doit changer ; votre agent reçoit son sélecteur, ses styles et une capture ([détails](docs/wiki/Browser.md#design-mode)).
- Les boîtes de dialogue de la page (alert, confirm, prompt) s'affichent dans une carte de leur onglet, et les autres onglets restent utilisables (macOS).
- Les téléchargements vont dans votre dossier Téléchargements.
- Identifiants enregistrés (macOS) : les mots de passe restent dans le Trousseau, et les agents les saisissent sur le site exact sans jamais les voir ; par défaut, cozzle vous demande d'abord ; après une connexion à la main, une barre propose d'enregistrer ou de mettre à jour le mot de passe ([détails](docs/wiki/Browser.md#saved-logins)).
- Les clés d'accès restent entre vos mains : vous seul pouvez lancer une demande de clé d'accès, jamais un agent (sur macOS, il faut une version avec l'autorisation de clés d'accès d'Apple, que les versions actuelles n'ont pas).
- Extensions (macOS 15.4 ou ultérieur) et scripts utilisateur, installés uniquement par vous.
- Inspecteur web, zoom, page de démarrage des nouveaux onglets et impression sur macOS.

**Git** ([détails](docs/wiki/Git-Graph.md))
- Onglet graphe Git : couloirs de commits, étiquettes de branches et de tags, avatars des auteurs, recherche, détails du commit avec les fichiers modifiés et colonnes redimensionnables par glisser (dans un onglet étroit, le tableau et la barre d'outils défilent horizontalement).
- Le graphe reste à jour grâce à un fetch en arrière-plan.
- Barre d'outils : fetch, pull, push, publier une branche, créer une branche et stash.
- Actions du graphe depuis le menu contextuel : checkout, création de branches et de tags, cherry-pick, revert, merge, rebase, reset, squash, suppression d'un commit, modification d'un message, comparaison de commits et ouverture sur l'hébergeur de code (GitHub, GitLab, Bitbucket, Gitea, Forgejo).
- Les stashes apparaissent sur le graphe : appliquez-les, dépilez-les, affichez-les, créez-en une branche ou supprimez-les.
- Barre de conflits : affiche l'opération et les fichiers en conflit, avec **Accepter l'actuel**, **Accepter l'entrant** et **Accepter les deux** par fichier ou par conflit.
- Les conflits dont la réponse est certaine sont résolus pour vous, et une résolution déjà faite est réutilisée.
- Les actions qui font perdre du travail (hard reset, push forcé, suppression d'une branche ou d'un tag) demandent d'abord confirmation.
- Panneau Contrôle de source : voyez les modifications par dépôt ; stage, unstage, annulation, commit, **Commit et push**, **Commit et synchro**, amend, changement de branche et stash.
- Commentez des lignes d'une modification dans ce panneau et envoyez les commentaires avec **Envoyer** à l'agent qui a modifié le fichier en dernier ([détails](docs/wiki/Side-Panels.md#source-control)).

**Fichiers et éditeur** ([détails](docs/wiki/File-Editor.md))
- Arborescence de fichiers aux couleurs de l'état Git, avec un menu contextuel pour créer, renommer, déplacer, copier et supprimer (vers la Corbeille).
- **Modifié par l’IA**, sous l'arborescence, liste les fichiers qu'un agent est en train de modifier ou vient de modifier, avec le nom de l'agent.
- Onglets d'éditeur avec coloration syntaxique pour 35 langages, dont TypeScript, Python, Go, Rust, Java, Swift, C/C++, Dart, Vue et Dockerfile.
- Touches Vim en option : modes normal, insertion et visuel, opérateurs avec déplacements et objets texte, compteurs, répétition avec `.`, registres et `:w`/`:q` ([détails](docs/wiki/File-Editor.md#vim-keys)).
- **Points de contrôle** sous l’arborescence : les fichiers de chaque tour d’agent sont gardés à part de l’historique Git ; voyez ce qui a changé depuis un tour ou restaurez les fichiers à ce point.
- Édition : curseurs multiples et sélection en colonne, extension de la sélection selon la syntaxe, aller au fichier, aller au symbole, retour et avance, et barres de modifications par rapport au dernier commit avec **Annuler la modification**.
- Serveurs de langage : complétion, cartes de types et de signature, accès à la définition, recherche des références et implémentations, renommage sur plusieurs fichiers avec aperçu, formatage (aussi à l'enregistrement) et symboles de l'espace de travail, le tout dans le menu contextuel et la palette de commandes.
- Pour le travail le plus lourd, confie-le à l'agent à côté de l'éditeur : **Demander à l'agent**, **Corriger avec l'agent**, ou Claude Code et Codex dans un terminal.
- Débogueur pour Python (debugpy) et C, C++, Rust et Swift (lldb-dap) : points d'arrêt conditionnels, pas à pas, pile d'appels, variables, expressions espionnes et console de débogage ([détails](docs/wiki/File-Editor.md#debugger)).
- Gros fichiers : modifiables jusqu'à 20 Mo et ouverts en lecture seule jusqu'à 50 Mo ; sur les gros fichiers, le retour à la ligne et les serveurs de langage sont désactivés pour ne pas ralentir la saisie ([détails](docs/wiki/File-Editor.md)).
- Les problèmes s'affichent dans la ligne, colorés selon leur gravité, avec le message en fin de ligne.
- Un compteur de problèmes dans le coin ; `F8` et `⇧F8` passent au problème suivant et au précédent.
- Corrections rapides pour un problème, depuis sa carte ou au clavier.
- **Corriger avec l'agent** envoie un problème à Claude Code ou Codex.
- **Demander à l'agent** pose une question sur les lignes sélectionnées ; une modification proposée s'affiche sous forme de diff, à **Appliquer** ou **Ignorer**.
- Une réponse ponctuelle s'arrête après 3 minutes par défaut ; la limite est un réglage ([détails](docs/wiki/File-Editor.md#fix-with-agent-and-ask-agent)).
- Infos de commit sur la ligne du curseur : qui l'a modifiée, quand et dans quel commit ; survolez pour les détails.
- Erreurs de fichier en langage clair, avec des actions : **Recharger depuis le disque** ou **Garder mes modifications** quand un fichier a changé sur le disque, et **Réessayer** quand un enregistrement échoue.
- Indications du serveur de langage réglées en un clic : **Faire confiance** au dossier, **Installer** un serveur manquant ou **Réessayer** un serveur arrêté.
- Un onglet avec des modifications non enregistrées est marqué, et sa fermeture demande d'abord confirmation.

**Recherche** ([détails](docs/wiki/Side-Panels.md#search))
- Cherchez dans tout l'espace de travail au fil de la saisie, avec respect de la casse, mot entier et expression régulière.
- Limitez la recherche aux fichiers que vous incluez ou excluez.
- Remplacez une occurrence, un fichier ou tout.

**Réglages et mises à jour** ([détails](docs/wiki/Settings.md))
- Enregistrez les réglages **pour tous** les projets ou **dans le projet**, dans un fichier que votre équipe peut partager ; le choix est en haut des Réglages.
- Cherchez un réglage par son nom.
- L'interface existe en 8 langues et suit la langue du système par défaut.
- **Autorisations** montre ce que cozzle peut utiliser sur macOS ; **Caméra** et **Micro** demandent d'abord l'accès à macOS, pour les sites web qui en ont besoin ([détails](docs/wiki/Settings.md)).
- **Mettre à jour** télécharge la nouvelle version, vérifie sa signature et sa somme de contrôle, puis redémarre là où vous étiez, terminaux toujours actifs ([détails](docs/wiki/Security-and-Privacy.md#update-signatures)).
- La liste de tous les raccourcis et, sur macOS, une barre des menus complète.
- Si cozzle plante ou que sa fenêtre ne répond plus, il enregistre un rapport sur votre ordinateur (rien n'est envoyé) et vous le signale au lancement suivant ; cliquez pour afficher le fichier et joignez-le à un ticket ([détails](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)).

**Confidentialité** : tout tourne sur votre machine, sans télémétrie. Chaque requête réseau émise par cozzle est listée dans [Pourquoi les entreprises peuvent faire confiance à cozzle](#enterprise).

## CLI cozzle pour les agents

`cozzle` est une commande qui pilote l'application depuis un terminal cozzle : onglets, navigateur, fichiers, worktrees et notifications. Les agents la reçoivent, avec son guide, automatiquement lorsque vous lancez `claude` ou `codex` dans un terminal cozzle : il n'y a rien à configurer. Par exemple, `cozzle browser open http://localhost:3000` ouvre une page dans l'onglet de navigateur que vous voyez.

Toutes les commandes sont dans la page [cozzle CLI](docs/wiki/Cozzle-CLI.md) du wiki.

## Raccourcis clavier

| Action | macOS |
|---|---|
| Palette de commandes | `⇧⌘P` |
| Nouvel onglet terminal / navigateur / graphe Git | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Scinder à droite / en bas avec un nouveau terminal | `⌘D` / `⇧⌘D` |
| Onglet suivant / précédent | `⇧⌘]` / `⇧⌘[` |
| Aller à l'onglet 1–10 / à l'espace de travail 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Fichiers / Contrôle de source / Recherche / Agent | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Demander à l'agent (dans l'éditeur) | `⇧⌘I` |
| Réglages | `⌘,` |

Tous les raccourcis, ainsi que les touches pour Linux et Windows, sont dans [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md) sur le wiki.

<a id="enterprise"></a>
## Pourquoi les entreprises peuvent faire confiance à cozzle

**Local d'abord.** cozzle s'exécute entièrement sur votre machine. Pas de compte cozzle, pas de serveur cozzle, et rien de votre code, de vos fichiers, de la sortie de vos terminaux ou de vos prompts n'est envoyé où que ce soit. Ce que vos agents envoient à leurs propres fournisseurs se passe entre vous et ces outils ; cozzle ne le relaie pas et ne l'enregistre pas.

**Aucune télémétrie.** Le code de cozzle ne contient ni analytique, ni suivi d'utilisation, ni rapport de plantage. Vous pouvez le vérifier vous-même : toutes les requêtes sortantes sont listées ci-dessous.

<a id="network-access"></a>
**Accès réseau, de façon exhaustive.** En dehors des pages que vous (ou un agent) ouvrez dans un onglet de navigateur, cozzle n'effectue que ces requêtes :

| Quand | Requête | Ce qui est envoyé |
|---|---|---|
| Un onglet graphe Git affiche les auteurs des commits | Image d'avatar depuis Gravatar (`gravatar.com/avatar/<md5>`). Pour les adresses `users.noreply.github.com`, depuis GitHub (`avatars.githubusercontent.com`, `github.com`). Si l'`origin` du dépôt est sur github.com, d'abord `GET https://api.github.com/repos/<owner>/<repo>/commits` pour trouver l'avatar GitHub de l'auteur | Gravatar : uniquement le hash MD5 de l'e-mail de l'auteur. Noreply GitHub : l'identifiant ou le login déjà public dans l'adresse. API GitHub : le nom du dépôt et les hash de commit, jamais l'e-mail ni de jeton de connexion. Les images sont mises en cache dans `~/.cache/cozzle/avatars-v2`. Un « pas d'image » est mémorisé un jour ; les erreurs réseau ne le sont pas. |
| Vous tapez dans la barre d'adresse autre chose qu'une adresse | Recherche avec le moteur choisi dans Réglages → Navigateur → Moteur de recherche : Google (par défaut), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE ou UOL | Seulement le texte saisi |
| cozzle cherche une nouvelle version : 10 secondes après le lancement, puis toutes les 6 heures, et quand vous choisissez « 업데이트 확인… » (Rechercher des mises à jour) dans le menu | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Mettre à jour** télécharge ensuite le zip de la version et `SHA256SUMS.txt` depuis `github.com`, `release-assets.githubusercontent.com` et `objects.githubusercontent.com`. Dans une version compilée depuis les sources, **Installer** exécute à la place `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` dans un onglet de terminal visible, qui récupère le script sur `raw.githubusercontent.com` puis les fichiers de version ci-dessus. | Rien. Aucun identifiant, seulement l'en-tête `User-Agent: cozzle/<version>`. Pour arrêter la vérification automatique, désactivez Réglages → Général → « 업데이트 자동 확인 » (Rechercher automatiquement les mises à jour), ou mettez `"updateCheck": false` dans `~/.config/cozzle/settings.json`. Un fichier de réglages d'espace de travail ne peut ni l'activer ni la désactiver. |

**L'usage de Claude ne passe pas par le réseau.** cozzle ne lit ni votre jeton de connexion Claude Code ni le Trousseau, et n'appelle aucune API d'usage. Le modèle, le contexte et les quotas viennent de la ligne d'état de Claude Code elle-même, sur votre machine, et l'usage de Codex de son journal de session. ([fonctionnement](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage))

**La CLI est locale et cloisonnée.** La commande `cozzle` n'atteint l'application que sur cet ordinateur, avec un jeton aléatoire que seuls les terminaux ouverts par cozzle reçoivent. Les autres ordinateurs ne peuvent pas l'atteindre, et les requêtes sans jeton sont rejetées. ([détails](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel))

**Pas de contrôle à distance depuis un téléphone, volontairement.** cozzle n'a ni application mobile, ni serveur relais, ni appairage pour piloter vos agents depuis un téléphone ou un autre réseau. Une telle fonction supposerait un relais cloud ou un port ouvert capable d'écrire dans des terminaux qui contiennent votre code et vos identifiants ; cozzle l'écarte donc pour un usage en entreprise. Tout se pilote depuis l'ordinateur où il tourne.

**Les mises à jour sont signées.** Le fichier de sommes de contrôle de chaque version est signé avec la clé de l'équipe, et cozzle refuse d'installer une mise à jour dont la signature ou la somme ne correspond pas. ([détails](docs/wiki/Security-and-Privacy.md#update-signatures))

**Ce que cozzle garde sur le disque.** Les réglages, l'état de restauration, ainsi que les cookies et les données de sites du navigateur pour que vous restiez connecté. cozzle n'enregistre jamais de jetons ni de clés Claude ou Codex. Réglages → Navigateur → Avancé → Données de sites → **Effacer…** supprime les données du navigateur. ([tous les fichiers](docs/wiki/Security-and-Privacy.md#what-stays-on-disk))

**Les agents ne voient jamais les mots de passe enregistrés, et les identifiants enregistrés n'existent que sur macOS.** Les mots de passe restent dans le Trousseau de macOS, où un élément appartient à l'application qui l'a enregistré. Sous Linux et Windows, toute application exécutée par le même utilisateur peut lire les coffres de mots de passe ; cozzle n'y enregistre donc pas d'identifiants. Les agents peuvent saisir un identifiant sur le site exact, mais pas le lire, et vous seul pouvez lancer une demande de clé d'accès. ([détails](docs/wiki/Browser.md#saved-logins))

**Vous gardez la main sur les autorisations des agents.** Ignorer les demandes d'autorisation est désactivé par défaut, et vous seul pouvez l'activer, dans les Réglages. Un fichier de réglages fourni avec un projet peut le désactiver, jamais l'activer. ([détails](docs/wiki/AI-Agents.md#skip-permission-prompts))

**Le contenu lu par les agents est traité comme des données.** Les pages web, les fichiers, la sortie des terminaux et celle d'autres agents peuvent contenir du texte écrit pour orienter un agent. Le guide de cozzle demande aux agents de ne recevoir d'instructions que de vous et de demander avant d'agir sur une requête venue d'un contenu. ([détails](docs/wiki/Security-and-Privacy.md#content-that-agents-read))

**Des limites pour les agents qui lancent des agents.** Une requête lance au plus 4 agents, un dépôt contient au plus 8 worktrees issus de tels lancements, et vous recevez une notification chaque fois qu'un agent en lance d'autres. La tâche est transmise comme une donnée et n'est jamais exécutée comme une commande. ([détails](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task))

**Corriger avec l'agent et Demander à l'agent n'envoient du code que lorsque vous cliquez.** Une réponse ponctuelle peut lire des fichiers, mais ne peut ni exécuter de commandes ni modifier de fichiers, et une modification proposée n'est appliquée que lorsque vous cliquez sur **Appliquer**. ([détails](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent))

**Les fichiers d'un projet ne peuvent pas exécuter de code.** Un fichier de réglages fourni avec un dépôt ne peut modifier que des réglages d'apparence et de confort, et les serveurs de langage ne démarrent que dans les dossiers auxquels vous faites confiance. ([détails](docs/wiki/Security-and-Privacy.md#workspace-settings-file))

**Des actions Git prudentes.** Le graphe Git demande confirmation avant un hard reset, un push forcé et chaque suppression de branche ou de tag. Le push forcé n'utilise que la forme sûre, qui refuse d'écraser des commits distants que vous n'avez pas encore récupérés. ([détails](docs/wiki/Security-and-Privacy.md#git-graph))

**Open source, auditable.** cozzle est sous licence MIT. L'application tient dans une seule base de code Rust que vous pouvez lire, compiler et auditer vous-même.

**Licence permissive, sans contrainte pour un usage professionnel.** cozzle est publié sous [licence MIT](LICENSE). Les entreprises peuvent l'utiliser en interne ou commercialement, le modifier et le redistribuer sans frais, sans inscription et sans décompte de postes, et n'ont jamais à publier leur propre code. La seule condition est de conserver la mention de copyright et de licence dans les copies de cozzle ; il est fourni tel quel, sans garantie. Aucune dépendance n'est exclusivement sous GPL. ([détails](docs/wiki/Security-and-Privacy.md#license))

## Comment cozzle est vérifié

- **À chaque push et pull request**, cozzle est compilé et testé sur macOS, Linux et Windows, et Clippy s'exécute avec les avertissements traités comme des erreurs.
- **Les dépendances** sont vérifiées avec cargo-deny contre la base d'avis RustSec et une liste de licences compatibles avec MIT, et proviennent uniquement de crates.io. Dependabot propose des mises à jour chaque semaine.
- **Analyse statique** avec CodeQL, et chaque semaine OpenSSF Scorecard note les pratiques de sécurité du dépôt (badge ci-dessus).
- **Tests de propriétés et fuzzing** envoient des entrées aléatoires aux analyseurs qui lisent des données externes (sortie de Git, réponses de serveurs, URL distantes, extraits), pour qu'une entrée malformée ne puisse pas faire planter l'app. Le fuzzing s'exécute à chaque pull request et chaque semaine.
- **Les versions** sont compilées par le workflow de publication, avec des sommes de contrôle signées, une signature Sigstore, une provenance SLSA Build Level 3 et un SBOM CycloneDX.

Détails : [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md).

## Pour les organisations

- **Des réglages fixés par votre service informatique.** Un profil de configuration macOS déployé par votre MDM, une clé de registre Windows ou un fichier sous Linux peuvent désactiver l'exécution sans demande d'autorisation, les extensions, les scripts utilisateur, les identifiants enregistrés, la recherche de mises à jour, Corriger avec un agent / Demander à un agent, les dossiers distants et le mode design, garder **Demander avant que les agents utilisent des identifiants enregistrés** activé, et limiter les agents pris en charge et combien démarrent à la fois. Ces lignes affichent **Géré par votre organisation** et ne peuvent pas être modifiées.
- **Téléchargements vérifiables.** Chaque fichier de version porte une preuve de compilation GitHub (`gh attestation verify <fichier> -R teamBuzzle/cozzle`) et une somme de contrôle signée, pour qu'une équipe de sécurité puisse approuver cozzle avant même la signature de code de la plateforme ([détails](docs/wiki/Security-and-Privacy.md#update-signatures)).
- **Un journal d'audit local.** Une ligne par action d'agent (commandes, pages ouvertes, réponses aux autorisations, identifiants remplis, fusions de worktree) dans un fichier sur cet ordinateur uniquement. Les mots de passe et le texte saisi ne sont jamais écrits.
- **Fonctionne derrière un proxy d'entreprise.** Les terminaux gardent vos réglages de proxy et de certificats, et la recherche de mises à jour de cozzle suit le proxy du système.

Mise en place, avec des fichiers d'exemple : [For organizations](docs/wiki/For-Organizations.md).

Questionnaire de sécurité : [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md).

## Compiler depuis les sources

Il faut une toolchain Rust stable récente (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # produit target/release/cozzle et target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # ouvre des dossiers comme espaces de travail ; sans argument, restaure la dernière session
```

Sur macOS, `scripts/bundle-dev.sh release` compile et ouvre une `cozzle.app` de développement. Les prérequis et les détails sont dans [Getting started](docs/wiki/Getting-Started.md#build-from-source) sur le wiki.

## Plateformes prises en charge

- **macOS** : la plateforme principale. cozzle est développé et utilisé au quotidien sur macOS.
- **Linux** (x86_64, aarch64) **et Windows** (x86_64) sont pris en charge à part entière : compilés et testés en CI à chaque push sur `main`, à chaque pull request et chaque semaine. Les terminaux, les agents, Git, les fichiers, le navigateur, **Mettre à jour** (sur place, signature vérifiée), le maintien en éveil, les notifications et les identifiants enregistrés fonctionnent comme sous macOS. Les identifiants sont gardés dans un coffre chiffré que vous ouvrez avec un mot de passe principal, car sur ces systèmes tout programme que vous lancez peut lire le stockage de mots de passe du système. Uniquement sous macOS : le mode design, les extensions du navigateur, les cartes de dialogue des pages, `browser screenshot`, la barre d'enregistrement des mots de passe, la carte de confirmation avant que les agents utilisent les identifiants et la barre de menus. Sous Windows, les terminaux s'arrêtent quand l'app se ferme (pas d'hôte de terminaux). Tableau complet : [Plateformes prises en charge](docs/wiki/Platform-Support.md). L'intégration des agents nécessite zsh, bash ou sh.
- L'interface est disponible en français, anglais, coréen, japonais, chinois simplifié, espagnol, portugais du Brésil et allemand. Choisissez-la dans Réglages → Général → Langue ; par défaut, elle suit la langue du système.

## Contribuer / Retours

cozzle est développé par l'équipe Buzzle, et les pull requests de tout le monde sont les bienvenues. Pour un changement important, ouvrez d'abord une issue afin de s'accorder sur l'approche, puis suivez les [étapes des pull requests](CONTRIBUTING.md#pull-requests). Vous pouvez aussi [ouvrir une issue](https://github.com/teamBuzzle/cozzle/issues/new/choose) sous forme de rapport de bug, de demande de fonctionnalité ou de question. Les questions peuvent être rédigées dans n'importe quelle langue. Les guides d'utilisation se trouvent dans le [wiki](https://github.com/teamBuzzle/cozzle/wiki).

Pourquoi : cozzle tourne à côté de tes terminaux, de tes sessions de navigateur et de tes identifiants, donc un membre de l'équipe relit chaque ligne d'une pull request externe, et seule l'équipe peut la fusionner. Cela garde fermée une voie d'attaque de la chaîne d'approvisionnement et les promesses de confidentialité vérifiables. La licence MIT te permet toujours d'auditer, de forker et de tout modifier. [En savoir plus](CONTRIBUTING.md#why-cozzle-works-this-way).

Qui le maintient : l'équipe Buzzle, qui développe et exploite Buzzle sans interruption depuis février 2022. cozzle est l'outil que l'équipe utilise chaque jour pour construire Buzzle ; il est donc maintenu parce que l'équipe en dépend : versions signées fréquentes, vérification hebdomadaire des dépendances et des changements en amont, et une licence MIT qui permet à votre organisation de compiler et signer sa propre copie à tout moment. [Détails](SECURITY.md#who-maintains-cozzle-and-for-how-long).

Signalez les vulnérabilités de sécurité en privé via un [avis de sécurité](https://github.com/teamBuzzle/cozzle/security/advisories/new), et non dans une issue publique. Voir [SECURITY.md](SECURITY.md) et [CONTRIBUTING.md](CONTRIBUTING.md).

Documents du projet : [Gouvernance](GOVERNANCE.md), [Code de conduite](CODE_OF_CONDUCT.md), [Feuille de route](ROADMAP.md), [Architecture](docs/ARCHITECTURE.md), [Dossier d'assurance](docs/ASSURANCE_CASE.md) (en anglais).

## Licence

MIT. Voir [LICENSE](LICENSE).
