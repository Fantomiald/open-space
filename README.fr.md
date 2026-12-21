<p align="center"><img src="public/icon-192.png" width="88" alt=""></p>

<h1 align="center">Atrium</h1>

<p align="center"><a href="README.md">English</a> · <b>Français</b></p>

<p align="center"><b>L'agentique, à pleine puissance.</b><br>L'ADE pour faire tourner toute une équipe d'agents de code: sessions, pipelines, automates et dashboards dans une seule app.</p>

<p align="center">
<a href="https://github.com/Fantomiald/open-space/releases/latest"><img src="https://img.shields.io/github/v/release/Fantomiald/open-space" alt="Dernière version"></a>
<img src="https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Intel-lightgrey" alt="macOS">
<img src="https://img.shields.io/badge/Windows-x64-blue" alt="Windows">
<a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-blue" alt="Licence MIT"></a>
</p>

<p align="center"><a href="#installer"><b>Télécharger</b></a> · <a href="#lancer-depuis-le-code">Lancer depuis le code</a> · <a href="docs/guide/README.fr.md">Guide</a> · <a href="CHANGELOG.md">Nouveautés</a></p>

![Les sessions rangées dans des sections à gauche, une session au travail au milieu, les fichiers modifiés à droite](docs/images/sessions.png)

Atrium est un environnement de développement agentique. Des agents tournent côte à côte et la liste montre d'un coup d'œil lequel attend une réponse. Les tâches s'enchaînent en pipelines, partent à heure fixe, et se suivent aussi sur téléphone. Atrium lance le `claude` déjà installé sur la machine: skills, plugins, `CLAUDE.md` et réglages s'appliquent comme dans le terminal, sans migration.

## Sessions

- **Les sessions en attente d'abord.** La liste montre d'abord celles qui t'attendent, dans tes propres sections, avec des épingles et des tags.
- **Aucun terminal à ouvrir.** Autorisations et questions de Claude arrivent en cartes dans le fil: Autoriser, Refuser, Toujours dans cette session, ou une option à choisir.
- **Un message en plein travail** rejoint le tour en cours. Une capture se colle, un fichier se glisse, la dictée marche, et `/` ouvre les commandes et les skills.
- **Chaque changement visible**: `+X −Y` dans l'en-tête, le diff de chaque fichier, la jauge de contexte, les sous-agents et leurs comptes rendus.
- **Une branche par session.** Quand une autre session occupe déjà le dossier, la nouvelle démarre dans son propre worktree git. À la fin, Fusionner ou Ouvrir une PR.
- **Un navigateur par session**, piloté par Playwright et affiché en direct. Un clic dedans débloque l'agent coincé sur une connexion.
- Plusieurs comptes Claude ou clés d'API, avec bascule quand l'un atteint sa limite. Codex et Gemini peuvent prendre une tâche ou une relecture. Cmd+K cherche partout.

![Une demande d'autorisation dans le fil: la commande, la raison donnée par l'agent, et Autoriser, Refuser, Toujours dans cette session](docs/images/thread.png)

## Pipelines
- **Confier une tâche à Codex, Gemini, Kimi ou OpenCode**: « fais relire par Codex », et la session passe le travail ou une relecture à l'autre agent, sur son propre abonnement (Réglages > Agents externes). Une session peut aussi tourner dessus dès le départ.
- **Amener ton propre agent**: tout agent qui parle ACP tient dans l'emplacement Agent perso (Réglages > Agents externes): écris sa commande, par exemple `goose acp`, `copilot --acp --stdio` ou `qwen --acp`. Sa propre clé API (`OPENAI_API_KEY`...) n'est pas transmise par défaut: mets son nom dans `OFFICE_ENV_PASSTHROUGH`.
- **Modèles locaux**: ajoute un compte Ollama ou LM Studio (Réglages > Comptes, sans clé ni coût) pour faire tourner Claude Code sur un modèle de ton ordinateur, ou prends un agent qui les pilote lui-même (OpenCode avec sa propre config, ou l'agent perso).

Un chef et son équipe d'agents sur une même tâche, par exemple un dev, un relecteur et un testeur QA. Le canvas dessine qui attend qui.

- Chaque agent démarre quand les précédents donnent leur OK, après un go manuel, ou quand une pull request est ouverte, verte ou mergée.
- Un KO renvoie le travail au bon agent avec une note, ou arrête le pipeline et prévient.
- Les agents échangent dans une conversation de groupe et se taguent. Questions et comptes rendus arrivent au même endroit.

![Un pipeline sur son canvas: un chef, puis dev, relecture et QA, et une pause avant la PR en attente d'un go](docs/images/pipelines.png)

## Agents et modèles

Claude Code passe en premier: c'est lui qui fait tourner toute session, sauf si tu en choisis un autre. Atrium pilote aussi d'autres agents de code par l'[Agent Client Protocol](https://agentclientprotocol.com) (ACP): dans le champ Agent du lanceur, dans le menu de réglage d'une session, ou comme agent d'un déclencheur ou d'une étape de pipeline. Leurs réflexions, plans, diffs, commandes, modèles et coût apparaissent dans le fil comme ceux de Claude. Ce que seul Claude Code fait (effort, Remote Control, comptes, /btw, rôles…) est caché pour les autres.

| Agent | Ce qu'Atrium lance | Se connecter |
|---|---|---|
| Codex | l'adaptateur `codex-acp` au-dessus de ton `codex` | `codex login` |
| Gemini | `agy acp` | `agy acp --login` |
| Kimi | `kimi acp` | `kimi`, puis `/login` |
| OpenCode | `opencode acp` | `opencode auth login` (ses modèles gratuits n'en demandent pas) |
| Perso | la commande écrite dans Réglages > Agents externes | ce que cette commande demande |

**Un autre agent** : écris sa commande ACP dans l'emplacement Perso et donne-lui un nom (c'est ce nom qui s'affiche partout). Quelques agents qui parlent ACP :

- `goose acp`
- `copilot --acp --stdio`
- `qwen --acp`
- `cline --acp`
- `gemini --acp`

Des mots `NOM=valeur` au début sont des variables d'environnement pour cette commande. Rien n'est développé et aucun shell ne tourne: un tube ou un `;` est refusé. Un agent a besoin de sa propre clé (`OPENAI_API_KEY`, `GEMINI_API_KEY`…), et Atrium ne passe pas par défaut les variables de ton shell: liste leurs noms dans `OFFICE_ENV_PASSTHROUGH` (voir [Bon à savoir](#bon-à-savoir)). Réglages > Agents externes règle aussi l'agent par défaut, et Atrium démarre sans Claude Code dès qu'un agent est prêt.

**Fenêtres d'usage** : à côté de celles de Claude, le compteur d'usage de l'en-tête montre les fenêtres propres d'un agent (Codex: 5 heures et la semaine) quand il les donne, avec les mêmes anneaux et le même détail, et la jauge de contexte d'une session sur cet agent les liste. Celles de Codex viennent de ses fichiers de session et du `quota/status` d'ACP ; Gemini, Kimi et OpenCode n'en donnent aucune, donc rien n'est affiché pour eux.

**Usage des autres agents** : Réglages > Usage et coûts montre les chiffres de Claude Code, lus dans son propre historique sur cet ordinateur (y compris ce qui a tourné hors d'Atrium). Un second bloc, « Les autres agents », ne couvre que les sessions lancées dans Atrium sur Codex, OpenCode et les autres, d'après ce que chacun annonce (jetons et coût quand il les donne, un tiret sinon: aucune grille de prix pour eux). Atrium le garde dans son propre petit fichier pendant 90 jours ; un Codex ou un OpenCode lancé dans un terminal n'y est pas.

**Modèles locaux** : ajoute un compte Ollama ou LM Studio (Réglages > Comptes) pour faire tourner Claude Code sur un modèle de ton ordinateur: sans clé, sans budget, et la session ne coûte rien. Le modèle doit avoir un grand contexte: Claude Code envoie à lui seul des dizaines de milliers de jetons, et un contexte plus petit donne une réponse vide sans erreur (avec Ollama, règle `OLLAMA_CONTEXT_LENGTH` à 64000 ou plus et prends un modèle qui l'a). Ou prends un agent qui les pilote lui-même: OpenCode avec sa propre config, ou l'emplacement Perso.

## Automates

Un déclencheur lance une session ou un pipeline sans intervention, à heure fixe (cron) ou à l'appel de son webhook.

- Un run est une session comme les autres, qu'on reprend et à laquelle on répond.
- Chaque déclencheur a son cadre: les actions permises sans demander, un plafond en dollars et en minutes, les clés autorisées.
- « Lancer maintenant » sert de test. Depuis Telegram, un run s'autorise, se reprend ou se lance.

![La page Automates: six déclencheurs avec leurs derniers runs, l'un ouvert avec son prochain départ et son historique](docs/images/automations.png)

## Mods et dashboards

Une demande comme « un mod qui montre mes avis App Store avec une réponse prête pour chacun » suffit: la session code une petite fenêtre avec les chiffres voulus. Elle reste ouverte, sort dans sa propre fenêtre ou s'épingle sur un dashboard. Un mod est une simple page HTML qu'un script ou une session tient à jour.

![Un dashboard: ventes, avis, disponibilité et déploiements sur une grille](docs/images/dashboards.png)

## Serveur MCP

Chaque session reçoit le serveur MCP `open-space`, qui lui donne la main sur Atrium lui-même.

- **Des agents qui organisent leur propre travail.** Une session lance d'autres sessions, crée et déclenche des automates, code des mods, compose des dashboards et range le tout dans une section.
- **Un accès externe**, sur option: une adresse à ajouter avec `claude mcp add` pour suivre les sessions depuis un autre outil, leur écrire ou répondre à leurs questions.
- **Des limites fixes.** Aucun outil n'atteint les clés, les dossiers autorisés ni les réglages de sécurité, et chaque appel passe par les permissions de Claude Code.

## Clés et `os-secret`

L'agent ne voit jamais la valeur d'une clé, seulement son nom. Il s'en sert par `os-secret`, une commande placée dans le `PATH` de chaque session.

- **Demandée au bon moment.** `os-secret ask STRIPE_KEY` ouvre une boîte dans le fil. La valeur collée vaut pour la session, le projet ou partout, et un bloc `.env` ou un fichier `.p8` se collent d'un coup.
- **Utilisée sans être lue.** `os-secret run` lance une commande avec la clé en variable d'environnement et masque sa valeur dans la sortie. `os-secret env` l'écrit dans un `.env` ignoré par git, `os-secret type` la tape dans le champ mot de passe du navigateur.
- **Gardée chiffrée** par le Trousseau macOS ou le compte Windows. Une clé enregistrée ne va qu'aux projets autorisés, sinon une carte demande l'accord.

## Sur téléphone

Un QR code lie le téléphone par Tailscale. La même app tient sur une colonne, avec les notifications, et une commande s'autorise depuis le canapé.

<p align="center"><img src="docs/images/mobile.png" width="720" alt="La liste des sessions et un fil avec une question, sur un téléphone"></p>

## Installer

Prérequis: **Claude Code installé et connecté** ([documentation](https://code.claude.com/docs)).

**Mac**: le `.dmg` de la [dernière version](https://github.com/Fantomiald/open-space/releases/latest) (`arm64` pour Apple Silicon, `x64` pour Intel), à glisser dans Applications. Signée et notarisée, l'app se met à jour seule.

**Windows**: l'installeur `Setup-<version>-x64.exe` de la [dernière version](https://github.com/Fantomiald/open-space/releases/latest). Il n'est pas encore signé: si SmartScreen affiche un avertissement, **Informations complémentaires** puis **Exécuter quand même**.

Fermer la fenêtre laisse tourner les sessions. Quitter l'app les arrête, et elles reprennent au lancement suivant.

### Lancer depuis le code

Prérequis: Node.js 22.18 ou plus récent, et Git.

```bash
git clone https://github.com/Fantomiald/open-space.git
cd open-space
npm ci --ignore-scripts
npm start
```

Le serveur ouvre **http://127.0.0.1:4848** avec un lien « Autoriser un navigateur », à ouvrir une seule fois. L'interface existe en français et en anglais.

## Sécurité

- Le serveur n'écoute que sur `127.0.0.1` et refuse tout navigateur sans son cookie. Un téléphone n'y accède qu'une fois lié.
- Les sessions ne travaillent que dans les dossiers autorisés. Un dossier dont les réglages lancent du code (hooks, serveurs MCP) attend un accord avant de démarrer.
- Les secrets du shell ne passent pas aux sessions, et le serveur n'appelle aucun service en ligne, sauf Telegram, les notifications push et `gh` une fois activés.

## Bon à savoir

- Le [guide](docs/guide/README.fr.md) détaille les sessions, les automates, Telegram, les clés, le serveur MCP et les mods.
- Atrium repose sur `claude -p` en stream-json, en partie non documenté. Une version plus récente de Claude Code peut casser une fonction: les [issues](https://github.com/Fantomiald/open-space/issues) sont là pour le signaler.

<details>
<summary><b>Variables d'environnement</b></summary>

| Variable | Rôle | Par défaut |
|---|---|---|
| `OFFICE_ROOTS` | Dossiers autorisés, séparés par `:` (`;` sous Windows). Remplace ceux choisis dans l'app | ceux de l'accueil |
| `OFFICE_DIR` | Dossier des données | `~/.open-space` |
| `PORT` | Port du serveur | `4848` |
| `OFFICE_MAX_LIVE` | Sessions qui tournent en même temps | `12` |
| `OFFICE_SEAT_WAIT_MINUTES` | Combien de temps un run attend une place libre avant d'échouer | `120` |
| `OFFICE_IDLE_MINUTES` | Au-delà, une session inactive libère son processus | `30` |
| `OFFICE_ENV_PASSTHROUGH` | Variables de ton shell à passer en plus aux sessions et aux agents externes (la clé API d'un agent, par exemple) | aucune |

</details>

<details>
<summary><b>Développer</b></summary>

| Commande | |
|---|---|
| `npm run dev` | serveur + Vite avec rechargement à chaud (http://localhost:5174) |
| `npm run check` | types |
| `npm run lint` | [Biome](https://biomejs.dev) |
| `npm test` | tests (`node:test`) |
| `npm run app:dev` | l'app de bureau depuis le repo |
| `npm run app` | un `.dmg` signé ad hoc |
| `npm run app:win` | un installeur Windows dans `release/` (`app:win:arm64` pour ARM64) |
| `npm run app:publish` | signé, notarisé, envoyé sur une release GitHub en brouillon |

Le fonctionnement interne: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Les règles pour toucher au code: [CLAUDE.md](CLAUDE.md).

</details>

## Crédits

- Polices [Geist](https://vercel.com/font), [Inter](https://rsms.me/inter/), [Plus Jakarta Sans](https://fonts.google.com/specimen/Plus+Jakarta+Sans) et [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (OFL), icônes [Lucide](https://lucide.dev) (ISC).
- Atrium n'est pas un produit d'Anthropic. Claude et Claude Code sont des marques d'Anthropic.

Licence MIT, par [Fantomiald](https://github.com/Fantomiald).
