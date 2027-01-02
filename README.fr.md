<p align="center"><img src="public/icon-192.png" width="88" alt=""></p>

<h1 align="center">Snowkite</h1>

<p align="center"><a href="README.md">English</a> · <b>Français</b></p>

<p align="center"><b>Le nouveau standard du code agentique.</b><br>L'ADE pour faire tourner toute une équipe d'agents de code: sessions, pipelines, automates et dashboards dans une seule app.</p>

<p align="center">
<a href="https://github.com/Fantomiald/snowkite/releases/latest"><img src="https://img.shields.io/github/v/release/Fantomiald/snowkite" alt="Dernière version"></a>
<img src="https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Intel-lightgrey" alt="macOS">
<img src="https://img.shields.io/badge/Windows-x64-blue" alt="Windows">
<img src="https://img.shields.io/badge/Linux-x64-lightgrey" alt="Linux">
<a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-blue" alt="Licence MIT"></a>
</p>

<p align="center"><a href="https://snowkite.dev/fr"><b>snowkite.dev</b></a> · <a href="#installer"><b>Télécharger</b></a> · <a href="#lancer-depuis-le-code">Lancer depuis le code</a> · <a href="docs/guide/README.fr.md">Guide</a> · <a href="CHANGELOG.md">Nouveautés</a></p>

![Les sessions rangées dans des sections à gauche, une session au travail au milieu, les fichiers modifiés à droite](docs/images/sessions.png)

Snowkite est un environnement de développement agentique. Des agents tournent côte à côte et la liste montre d'un coup d'œil lequel attend une réponse. Les tâches s'enchaînent en pipelines, partent à heure fixe, et se suivent aussi sur téléphone. Chaque session tourne sur l'agent de ton choix: Claude Code, Codex, Gemini, Kimi, OpenCode, une quarantaine d'autres qui parlent ACP, ou un modèle local. Snowkite utilise les agents déjà installés sur la machine, avec leur connexion et leurs réglages, sans migration.

Sur un ordinateur, Snowkite est une app native, écrite en Rust. Un téléphone ou un simple navigateur a le même Snowkite sous forme de page web.

## Sessions

- **Les sessions en attente d'abord.** La liste montre d'abord celles qui t'attendent, dans tes propres sections, avec des épingles et des tags.
- **Aucun terminal à ouvrir.** Autorisations et questions arrivent en cartes dans le fil: Autoriser, Refuser, Toujours dans cette session, ou une option à choisir.
- **Un message en plein travail** est lu par Claude Code à sa prochaine étape, ou tout de suite avec « Couper et envoyer », qui interrompt le tour. Un autre agent le reçoit à la fin du tour. Une capture se colle, un fichier se glisse, la dictée marche, et `/` ouvre les commandes et les skills.
- **Chaque changement visible**: `+X −Y` dans l'en-tête, le diff de chaque fichier, la jauge de contexte, les sous-agents et leurs comptes rendus. Des lignes du diff se commentent, et toutes les remarques partent à la session en un seul message.
- **Une branche par session.** Quand une autre session occupe déjà le dossier, la nouvelle démarre dans son propre worktree git. À la fin, Fusionner ou Ouvrir une PR.
- **Un navigateur par session**, piloté par Playwright et affiché en direct. Un clic dedans débloque l'agent coincé sur une connexion.
- **Rangées toutes seules.** Des règles posent les tags et les sections selon le dépôt, le titre, la branche ou l'état de la pull request.
- **Pendant ton absence.** Après deux heures sans toi, Snowkite s'ouvre sur ce qui t'attend, ce qui a raté et ce qui est fini.
- **Dans l'encoche de ton Mac.** Elle montre qui travaille, qui a fini et qui t'attend. Autorise, réponds ou lance une session depuis là. Sans encoche, sous Windows et Linux aussi, c'est une petite pastille.
- **Swarm.** Une page montre tes pipelines, tes sessions et leurs sous-agents en direct. Un clic ouvre la conversation sans quitter la vue, et les noms se masquent pour la partager.
- Cmd+K cherche partout.

![Une demande d'autorisation dans le fil: la commande, la raison donnée par l'agent, et Autoriser, Refuser, Toujours dans cette session](docs/images/thread.png)

## Pipelines

Un chef et son équipe d'agents sur une même tâche, par exemple un dev, un relecteur et un testeur QA. Le canvas dessine qui attend qui.

- Chaque agent démarre quand les précédents donnent leur OK, après un go manuel, ou quand une pull request est ouverte, verte ou mergée.
- Un KO renvoie le travail au bon agent avec une note, ou arrête le pipeline et prévient.
- Une étape peut être un script, comme tes tests ou un push: Snowkite le lance lui-même, sans agent ni tokens. S'il échoue, sa sortie part à l'agent relié.
- Un agent peut en recruter d'autres en cours de route, si tu l'y autorises: il découpe le travail et choisit combien il en prend, et la suite les attend tous.
- Chaque agent d'un pipeline peut tourner sur un modèle ou un agent de code différent.
- Les agents échangent dans une conversation de groupe et se taguent. Questions et comptes rendus arrivent au même endroit.

![Un pipeline sur son canvas: un chef, puis dev, relecture et QA, et une pause avant la PR en attente d'un go](docs/images/pipelines.png)

## Agents et modèles

Aucun agent n'est obligatoire: un seul prêt suffit, et Réglages > Comptes règle celui par défaut. Claude Code passe par son propre CLI, avec tes skills, tes plugins et ton `CLAUDE.md`. Les autres passent par l'[Agent Client Protocol](https://agentclientprotocol.com) (ACP). L'agent se choisit dans le lanceur, dans le menu de réglage d'une session, sur un déclencheur ou sur une étape de pipeline, et se change en cours de session: le suivant reçoit ce qui s'est dit avant lui.

Réflexions, plans, diffs, commandes et autorisations s'affichent de la même façon pour tous. Tous peuvent revenir à un message précédent ou être copiés, et Codex, Gemini, Kimi, Grok et Copilot peuvent avoir plusieurs comptes. Ce que seul Claude Code a (effort, Remote Control, `/btw`…) est caché pour les autres.

**Qui prend le relais à la limite**: tu mets tes comptes Claude, tes agents et tes clés API dans un seul ordre, par exemple Claude, puis Codex, puis ton deuxième Claude. Quand l'un atteint sa limite, Snowkite demande avant de déplacer ses sessions, ou le fait tout seul si tu le choisis, et elles peuvent revenir à la remise à zéro. Une clé API, payée à l'usage, ne prend le relais que si tu l'allumes.

**Mémoire partagée**: Claude, Codex et Gemini suivent les mêmes règles et gardent les mêmes notes sur un projet. Elle s'allume dans Réglages > Mémoire, où chaque note se lit, se corrige et s'efface.

**Confier une tâche à un autre agent**: « fais relire par Codex », et la session passe le travail ou une relecture à l'autre agent, sur l'abonnement de cet agent, puis lit son compte rendu.

**Images**: demande une illustration ou un logo, et la session le fait dessiner par Codex, Gemini ou OpenCode, puis l'affiche dans le fil. Éteint par défaut, dans Réglages > Comptes.

| Agent | Ce que Snowkite lance | Se connecter |
|---|---|---|
| Claude Code | ton `claude` | depuis Snowkite, ou `claude` dans un terminal |
| Codex | l'adaptateur `codex-acp` au-dessus de ton `codex` | `codex login` |
| Gemini | `agy acp` | `agy acp --login` |
| Kimi | `kimi acp` | `kimi`, puis `/login` |
| OpenCode | `opencode acp` | `opencode auth login` (ses modèles gratuits n'en demandent pas) |
| Ceux que tu ajoutes | leur commande ACP | depuis leur propre programme |

**Un autre agent**: Réglages > Comptes > Ajouter liste une quarantaine d'agents du [catalogue ACP](https://agentclientprotocol.com) (Cursor, GitHub Copilot, Goose, Grok Build, Qwen Code, Cline, Droid, Kiro, Mistral Vibe…). Un agent déjà sur ton ordinateur s'ajoute en un clic ; pour les autres, Snowkite montre la commande qui l'installe et ne télécharge jamais rien lui-même. Un agent absent de la liste s'ajoute par sa commande ACP, sous le nom que tu lui donnes. Tu peux en ajouter autant que tu veux.

Des mots `NOM=valeur` au début sont des variables d'environnement pour cette commande. Rien n'est développé et aucun shell ne tourne: un tube ou un `;` est refusé. Un agent a besoin de sa propre clé (`OPENAI_API_KEY`, `GEMINI_API_KEY`…), et Snowkite ne passe pas par défaut les variables de ton shell: liste leurs noms dans `OFFICE_ENV_PASSTHROUGH` (voir [Bon à savoir](#bon-à-savoir)).

**Fenêtres d'usage**: à côté de celles de Claude, le compteur d'usage montre les fenêtres propres d'un agent (Codex: 5 heures et la semaine) quand il les donne, avec les mêmes anneaux et le même détail, et la jauge de contexte d'une session sur cet agent les liste. Celles de Codex viennent de ses fichiers de session et du `quota/status` d'ACP ; Celles de Gemini et de Grok s'affichent aussi. Kimi et OpenCode n'en donnent aucune, donc rien n'est affiché pour eux.

**Usage des autres agents**: Réglages > Usage et coûts montre les chiffres de Claude Code, lus dans son propre historique sur cet ordinateur (y compris ce qui a tourné hors de Snowkite). Un second bloc, « Les autres agents », ne couvre que les sessions lancées dans Snowkite sur Codex, OpenCode et les autres, d'après les jetons que chacun annonce. Le coût est celui qu'il donne, ou une estimation au prix public (plus de 300 modèles ont leur prix), et le plafond en dollars d'un déclencheur s'y applique aussi. Un tiret veut dire que l'agent ne dit rien ou que le prix est inconnu. Snowkite le garde dans son propre petit fichier pendant 90 jours ; un Codex ou un OpenCode lancé dans un terminal n'y est pas.

**Modèles locaux**: ajoute un compte Ollama ou LM Studio (Réglages > Comptes) pour faire tourner Claude Code sur un modèle de ton ordinateur: sans clé, sans budget, et la session ne coûte rien. Le modèle doit avoir un grand contexte: Claude Code envoie à lui seul des dizaines de milliers de jetons, et un contexte plus petit donne une réponse vide sans erreur (avec Ollama, règle `OLLAMA_CONTEXT_LENGTH` à 64000 ou plus et prends un modèle qui l'a). Ou prends un agent qui les pilote lui-même: OpenCode avec sa propre config, ou un agent ajouté par sa commande ACP.

## Automates

Un déclencheur lance une session ou un pipeline sans intervention, à heure fixe (cron) ou à l'appel de son webhook.

- Un run est une session comme les autres, qu'on reprend et à laquelle on répond.
- Chaque déclencheur a son cadre: les actions permises sans demander, un plafond en dollars et en minutes, les clés autorisées.
- Un script peut passer d'abord et ne lancer l'agent que s'il y a quelque chose à faire, ou être tout le run. Toi seul écris ces commandes, jamais une session ni un bot.
- « Lancer maintenant » sert de test. Depuis Telegram, Discord ou Slack, un run s'autorise, se reprend ou se lance.

![La page Automates: six déclencheurs avec leurs derniers runs, l'un ouvert avec son prochain départ et son historique](docs/images/automations.png)

## Mods et dashboards

Une demande comme « un mod qui montre mes avis App Store avec une réponse prête pour chacun » suffit: la session code une petite fenêtre avec les chiffres voulus. Elle reste ouverte, sort dans sa propre fenêtre ou s'épingle sur un dashboard. Un mod est une simple page HTML qu'un script ou une session tient à jour.

![Un dashboard: ventes, avis, disponibilité et déploiements sur une grille](docs/images/dashboards.png)

## Serveur MCP

Chaque session reçoit le serveur MCP `open-space`, qui lui donne la main sur Snowkite lui-même.

- **Des agents qui organisent leur propre travail.** Une session lance d'autres sessions, crée et déclenche des automates, code des mods, compose des dashboards et range le tout dans une section.
- **Une apparence à la demande.** Décris un thème et la session l'applique. Elle peut aussi changer ton fond d'écran et la bannière.
- **Un accès externe**, sur option: une adresse à ajouter avec `claude mcp add` pour suivre les sessions depuis un autre outil, leur écrire ou répondre à leurs questions.
- **Des limites fixes.** Aucun de ces outils n'atteint les clés, les dossiers autorisés ni les réglages de sécurité, et chaque appel passe par les permissions de la session. Une commande de terminal que tu autorises tourne avec les droits de ton compte.

## Clés et `os-secret`

L'agent reçoit le nom d'une clé, jamais sa valeur. Il s'en sert par `os-secret`, une commande placée dans le `PATH` de chaque session. Une commande qu'il lance avec une clé peut lire cette clé: préfère des clés à droits limités.

- **Demandée au bon moment.** `os-secret ask STRIPE_KEY` ouvre une boîte dans le fil. La valeur collée vaut pour la session, le projet ou partout, et un bloc `.env` ou un fichier `.p8` se collent d'un coup.
- **Utilisée sans être donnée.** Avec `os-secret run`, Snowkite lance la commande avec la clé en variable d'environnement et masque sa valeur dans la sortie. `os-secret env` l'écrit dans un `.env` ignoré par git, `os-secret type` la tape dans le champ mot de passe du navigateur.
- **Gardée chiffrée** par le Trousseau macOS ou le compte Windows. Une clé enregistrée ne va qu'aux projets autorisés, sinon une carte demande l'accord.

## Sur téléphone

Un QR code lie le téléphone par Tailscale. Le téléphone ouvre Snowkite comme une page web qui tient sur une colonne, avec les notifications, et une commande s'autorise depuis le canapé.

<p align="center"><img src="docs/images/mobile.png" width="720" alt="La liste des sessions et un fil avec une question, sur un téléphone"></p>

## Sur un autre ordinateur

Des sessions peuvent tourner sur un deuxième ordinateur, un VPS, un Mac mini ou le PC du bureau, et se suivre depuis le tien. Elles continuent quand ton ordinateur est fermé. Chaque ordinateur fait tourner Snowkite, Tailscale les relie, et les clés et les comptes restent sur chacun. [Installer une machine, pas à pas](docs/guide/machines.fr.md).

## Installer

Prérequis: **au moins un agent de code installé et connecté**: [Claude Code](https://code.claude.com/docs), Codex, Gemini, Kimi, OpenCode ou [un autre](#agents-et-modèles). Au premier lancement, Snowkite montre ceux qu'il trouve et donne la commande pour installer ou connecter les autres.

**Mac**: le `.dmg` de la [dernière version](https://github.com/Fantomiald/snowkite/releases/latest) (`arm64` pour Apple Silicon, `x64` pour Intel), à glisser dans Applications. Signée et notarisée, l'app se met à jour seule.

**Windows**: l'installeur `Setup-<version>-x64.exe` de la [dernière version](https://github.com/Fantomiald/snowkite/releases/latest). Il n'est pas encore signé: si SmartScreen affiche un avertissement, **Informations complémentaires** puis **Exécuter quand même**.

**Windows, avec tes projets dans WSL**: au premier lancement, l'app demande où sont tes projets : choisis ta distribution, c'est tout. Si tu utilises déjà Snowkite sous Windows, change-le dans **Réglages > Dossiers et notes**. L'app installe [le serveur seul](docs/guide/server.fr.md) de sa propre version dans la distribution, dans `~/.local/share/snowkite`, et le lance à la place de celui de Windows : sessions, agents, git et dossiers sont ceux de Linux, avec le `PATH` de ton shell. Un Snowkite qui y tourne déjà, en service par exemple, est rejoint et laissé en marche ; garde celui-là à jour toi-même. Les clés enregistrées sont scellées par ton compte Windows.

**Linux** (x64, Debian 12, Ubuntu 22.04 ou plus récent): à partir de la 3.2.0, l'AppImage ou le `.deb` de la [dernière version](https://github.com/Fantomiald/snowkite/releases/latest). L'AppImage (`chmod +x`, puis ouvre-la) se met à jour seule si `curl` est installé et que son dossier est modifiable ; pas le `.deb`, installe le suivant par-dessus. Pour une autre puce ou une version plus ancienne, [compile-le](#compiler-lapp).

**Le serveur seul** (Linux, ou un Mac sans l'app; pas de Node à installer): l'archive `snowkite-server-<version>-<linux|macos>-<x64|arm64>.tar.gz` de la [dernière version](https://github.com/Fantomiald/snowkite/releases/latest). Décompresse-la, lance `./snowkite-server` et ouvre le lien qu'il affiche. [Le serveur seul](docs/guide/server.fr.md) détaille le service, les mises à jour, le retour en arrière et le passage d'une installation avec npm. Codex, le navigateur d'une session et tes propres scripts qui appellent `node` [tournent sur ton Node](docs/guide/server.fr.md#ce-qui-demande-encore-nodejs). L'archive Mac n'est pas signée: téléchargée avec un navigateur, autorise-la une fois dans Réglages Système > Confidentialité et sécurité.

Fermer la fenêtre laisse tourner les sessions (sous Windows et Linux, Snowkite reste dans la zone de notification). Quitter l'app les arrête, et elles reprennent au lancement suivant.

L'app porte son propre serveur, et pas de Node.js : ce qui en demande, Codex, le navigateur d'une session et le simulateur iOS, [utilise celui de ton ordinateur](docs/guide/server.fr.md#ce-qui-demande-encore-nodejs). Si un Snowkite tourne déjà sur le port (`npm start`), la fenêtre s'y branche et le laisse tourner quand tu la quittes.

### Ce qui change d'un système à l'autre

| | macOS | Windows | Linux |
|---|---|---|---|
| Se met à jour seule | oui | oui | l'AppImage, pas le `.deb` |
| Pages claude.ai (artifacts publiés, connexion) | dans l'app | dans l'app, les fenêtres de connexion dans ton navigateur | dans ton navigateur |
| [Mods](docs/guide/mods.fr.md) | oui | compilés, pas encore essayés sur un vrai PC | avec WebKitGTK 4.1, sur X11 ou XWayland |
| [Clés enregistrées](docs/guide/secrets.fr.md) | Trousseau | ton compte Windows | ton trousseau ; sans lui, en mémoire seulement |
| [Apps du Mac](docs/guide/sessions.fr.md) | macOS 15 ou plus récent | non | non |

**Linux, Wayland et les mods**: un mod est une page web, et elle ne peut pas être dessinée dans une fenêtre Wayland. Sur un bureau Wayland qui a XWayland, Snowkite dessine toute sa fenêtre par X11, et les mods marchent. Sans X11, le panneau des mods le dit et le reste marche. Linux a été essayé dans des conteneurs, pas encore sur un vrai bureau.

**La fenêtre et la page web** montrent les mêmes écrans, avec les mêmes mots. Ce qui diffère, et pourquoi, est listé dans [docs/native/parity.md](docs/native/parity.md) (en anglais).

### Lancer depuis le code

Prérequis: Node.js 22.18 ou plus récent, Git, et Rust 1.91 ou plus récent ([rustup](https://rustup.rs)) pour construire le serveur, 1.99 ou plus récent pour la fenêtre native (`npm run app`, `app:dev`). Node ne sert qu'à construire la page et à lancer ces commandes: le serveur ne l'utilise pas. La première compilation, `npm run check` et `npm test` compris, télécharge aussi les bibliothèques de la dictée, une dizaine de Mo, depuis les versions publiées de [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) sur GitHub.

```bash
git clone https://github.com/Fantomiald/snowkite.git
cd snowkite
npm ci --ignore-scripts
npm start
```

Le serveur ouvre **http://127.0.0.1:4848** avec un lien « Autoriser un navigateur », à ouvrir une seule fois. L'interface existe en français et en anglais.

### Compiler l'app

Chaque système compile sa propre app.

- **macOS**: les outils en ligne de commande de Xcode (`xcode-select --install`).
- **Windows**: les outils de compilation C++ de Visual Studio.
- **Linux** (Debian, Ubuntu): `sudo apt-get install -y build-essential curl libgtk-3-dev libwebkit2gtk-4.1-dev`

Dans le dossier cloné:

```bash
npm ci
npm run app
```

Les paquets sont dans `release/native/`: un `.dmg` et un `.zip` sur macOS (signés ad hoc, donc la première ouverture se fait par un clic droit puis **Ouvrir**), un installeur sous Windows, un `.deb` et une AppImage sous Linux. Pour lancer l'app sans l'empaqueter, `npm run app:dev` (quitte d'abord le Snowkite installé).

## Sécurité

- Le serveur n'écoute que sur `127.0.0.1` et refuse tout navigateur sans son cookie. Un téléphone n'y accède qu'une fois lié.
- Les sessions ne travaillent que dans les dossiers autorisés. Un dossier dont les réglages lancent du code (hooks, serveurs MCP) attend un accord avant de démarrer.
- Les secrets du shell ne passent pas aux sessions, et le serveur n'appelle aucun service en ligne, sauf Telegram, Discord ou Slack, les notifications push et `gh`, `glab` ou `gt` une fois activés. Il se connecte aussi à une machine que tu as liée, par Tailscale.

## Bon à savoir

- Le [guide](docs/guide/README.fr.md) détaille les sessions, le serveur seul, un autre ordinateur, les automates, Telegram, Discord et Slack, les clés, le serveur MCP et les mods.
- Pour contribuer: le serveur est dans `server/`, la page web (téléphones et navigateurs) dans `src/`, la fenêtre dans `native/` ([comment un écran s'écrit](native/README.md#how-a-screen-is-written), en anglais). Un changement visible des deux côtés s'écrit deux fois, dans `src/` et `native/`, et ses mots viennent de `src/i18n` (puis `node native/tools/convert-words.ts`).
- Quelques aides demandent Claude Code: les tags et titres automatiques, et l'agent derrière un bot de messagerie. Sans lui elles restent éteintes, et le reste marche.
- Snowkite pilote Claude Code par `claude -p` en stream-json, en partie non documenté, et les autres par ACP. Une version plus récente d'un agent peut casser une fonction: les [issues](https://github.com/Fantomiald/snowkite/issues) sont là pour le signaler.

<details>
<summary><b>Variables d'environnement</b></summary>

| Variable | Rôle | Par défaut |
|---|---|---|
| `OFFICE_ROOTS` | Dossiers autorisés, séparés par `:` (`;` sous Windows). Remplace ceux choisis dans l'app | ceux de l'accueil |
| `OFFICE_DIR` | Dossier des données | `~/.open-space` |
| `PORT` | Port du serveur | `4848` |
| `OFFICE_MAX_LIVE` | Sessions en vie en même temps. Fixée, elle passe avant Réglages > Sessions (de 3 à 40), où 2 places sont gardées pour les sessions que tu ouvres | `12` |
| `OFFICE_SEAT_WAIT_MINUTES` | Combien de temps un run attend une place libre avant d'échouer | `120` |
| `OFFICE_IDLE_MINUTES` | Au-delà, une session inactive libère son processus | `30` |
| `OFFICE_ENV_PASSTHROUGH` | Variables de ton shell à passer en plus aux sessions et aux agents externes (la clé API d'un agent, par exemple) | aucune |

</details>

<details>
<summary><b>Développer</b></summary>

| Commande | |
|---|---|
| `npm run dev` | serveur + Vite avec rechargement à chaud (http://localhost:5174) |
| `npm run check` | types, et Clippy sur le serveur Rust ([`server/`](server/README.md), en anglais) et sur `native/` |
| `npm run lint` | [Biome](https://biomejs.dev), rustfmt et Clippy |
| `npm test` | tests (`node:test`, `cargo test`, `contract/`). Sans [Rust](https://rustup.rs), ces trois commandes le disent et vérifient le reste |
| `npm run speed` | la vitesse de la copie face à sa base, comme à chaque pull request ([comment la lire](docs/DESIGN.md#9-vérifier)) |
| `npm run app:dev` | l'app native depuis le repo, en build de debug |
| `npm run app` | l'app de cet ordinateur, empaquetée dans `release/native/`. Les commandes `app` compilent le serveur et la fenêtre, donc demandent [Rust](https://rustup.rs) |
| `npm run app:win` | un installeur Windows (`app:win:arm64` pour ARM64), hors de Windows avec [cargo-xwin](https://github.com/rust-cross/cargo-xwin) |
| `npm run app:publish` | signé, notarisé, envoyé sur une release GitHub en brouillon. Depuis un Mac, il compile pour les deux processeurs Mac et pour Windows (`rustup target add x86_64-apple-darwin x86_64-pc-windows-msvc`, `cargo install cargo-xwin` ; cargo-xwin demande aussi `brew install llvm` et `rustup component add llvm-tools`) |

Sans Rust, `check`, `lint` et `test` le disent et sautent les parties en Rust. Le fonctionnement interne: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Les règles pour toucher au code: [CLAUDE.md](CLAUDE.md).

</details>

## Crédits

- Polices [Geist](https://vercel.com/font), [Inter](https://rsms.me/inter/), [Plus Jakarta Sans](https://fonts.google.com/specimen/Plus+Jakarta+Sans) et [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (OFL), icônes [Lucide](https://lucide.dev) (ISC).
- Snowkite n'est pas un produit d'Anthropic. Claude et Claude Code sont des marques d'Anthropic, et les noms des autres agents appartiennent à leurs propriétaires.

Licence MIT, par [Fantomiald](https://github.com/Fantomiald).
