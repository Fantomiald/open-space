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

![Les sessions rangées par ce qu'elles attendent à gauche, une session au travail au milieu, les fichiers qu'elle a modifiés à droite](docs/images/sessions.png)

Un environnement de développement agentique: tu fais tourner une douzaine d'agents côte à côte, tu vois d'un coup d'œil lequel t'attend, tu les enchaînes en pipelines, tu les programmes, et tu suis tout depuis ton téléphone. L'app lance le `claude` déjà installé sur ta machine: tes skills, plugins, `CLAUDE.md` et réglages s'appliquent comme dans le terminal. Rien à migrer.

## Sessions

- **Ce qui t'attend passe en premier.** La liste range les sessions par état: elles t'attendent, travaillent, sont prêtes. Ou par projet, ou dans tes propres sections, avec des tags.
- **Réponds sans terminal.** Autorisations et questions de Claude arrivent en cartes dans le fil: Autoriser, Refuser, Toujours dans cette session, ou une option à choisir.
- **Écris pendant qu'elle travaille.** Ton message rejoint le tour en cours. Colle une capture, glisse un fichier, dicte, tape `/` pour une commande ou un skill.
- **Vois ce qui a changé**: `+X −Y` dans l'en-tête, chaque fichier avec son diff, la jauge de contexte, les sous-agents et leurs comptes rendus.
- **Une branche par session.** Si une autre session travaille déjà dans le dossier, la nouvelle part dans son propre worktree git. Une fois fini: Fusionner, ou Ouvrir une PR.
- **Un navigateur par session**, piloté par Playwright et affiché en direct. Clique dedans si l'agent bloque sur une connexion.
- **Donne une clé sans la montrer.** Une boîte s'ouvre dans le fil, tu colles la valeur, l'agent n'en voit que le nom.
- Plusieurs comptes Claude ou clés d'API, avec bascule quand l'un atteint sa limite. Codex et Gemini peuvent prendre une tâche ou une relecture. Cmd+K cherche partout.

![Une demande d'autorisation dans le fil: la commande, pourquoi l'agent la lance, et Autoriser, Refuser, Toujours dans cette session](docs/images/thread.png)

## Pipelines
- **Confier une tâche à Codex, Gemini, Kimi ou OpenCode**: « fais relire par Codex », et la session passe le travail ou une relecture à l'autre agent, sur son propre abonnement (Réglages > Agents externes). Une session peut aussi tourner dessus dès le départ.
- **Amener ton propre agent**: tout agent qui parle ACP tient dans l'emplacement Agent perso (Réglages > Agents externes): écris sa commande, par exemple `goose acp`, `copilot --acp --stdio` ou `qwen --acp`. Sa propre clé API (`OPENAI_API_KEY`...) n'est pas transmise par défaut: mets son nom dans `OFFICE_ENV_PASSTHROUGH`.
- **Modèles locaux**: ajoute un compte Ollama ou LM Studio (Réglages > Comptes, sans clé ni coût) pour faire tourner Claude Code sur un modèle de ton ordinateur, ou prends un agent qui les pilote lui-même (OpenCode avec sa propre config, ou l'agent perso).

Un chef et jusqu'à 12 agents sur une même tâche: un dev, un relecteur, un testeur QA… Sur un canvas, tu dessines qui attend qui.

- Chaque agent démarre quand ceux d'avant disent OK, après ton go, ou quand une pull request est ouverte, verte ou mergée.
- Un KO renvoie le travail au bon agent avec une note, ou arrête tout et te prévient.
- Les agents parlent dans une conversation de groupe et se taguent. Leurs questions et comptes rendus t'arrivent au même endroit.

![Un pipeline sur son canvas: un chef, puis dev, relecture et QA, et une pause pour ton go avant la PR](docs/images/pipelines.png)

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

Un déclencheur lance une session ou un pipeline tout seul: à heure fixe (cron) ou quand un programme appelle son webhook.

- Un run est une session normale: tu y réponds et la reprends comme les autres.
- Tu fixes ce qu'il peut faire sans demander, un plafond en dollars et en minutes, et les clés qu'il peut utiliser.
- « Lancer maintenant » pour le tester. Depuis Telegram, autorise, réponds ou lance un run.

![La page Automates: six déclencheurs avec leurs derniers runs, l'un ouvert avec son prochain départ et son historique](docs/images/automations.png)

## Mods et dashboards

Demande à une session « un mod qui montre mes avis App Store avec une réponse prête pour chacun »: elle code une petite fenêtre avec les chiffres qui t'intéressent. Garde-la ouverte, sors-la dans sa fenêtre, ou épingle-la sur un dashboard. Les mods sont de simples pages HTML qu'un script ou une session tient à jour.

![Un dashboard: ventes, avis, disponibilité et déploiements sur une grille](docs/images/dashboards.png)

## Sur ton téléphone

Lie ton téléphone par Tailscale avec un QR code: la même app sur une colonne, avec les notifications. Autorise une commande depuis le canapé.

<p align="center"><img src="docs/images/mobile.png" width="720" alt="La liste des sessions et un fil avec une question, sur un téléphone"></p>

## Installer

Il faut **Claude Code installé et connecté** ([la doc](https://code.claude.com/docs)).

**Mac**: télécharge le `.dmg` de la [dernière version](https://github.com/Fantomiald/open-space/releases/latest) (`arm64` pour Apple Silicon, `x64` pour Intel) et glisse l'app dans Applications. Signée, notarisée, elle se met à jour seule.

**Windows**: télécharge l'installeur `Setup-<version>-x64.exe` de la [dernière version](https://github.com/Fantomiald/open-space/releases/latest) et lance-le. Il n'est pas encore signé: si SmartScreen prévient, **Informations complémentaires** puis **Exécuter quand même**.

Fermer la fenêtre laisse tourner tes sessions. Quitter les arrête, elles reprennent au lancement suivant.

### Lancer depuis le code

Node.js 22.18 ou plus récent, et Git.

```bash
git clone https://github.com/Fantomiald/open-space.git
cd open-space
npm ci --ignore-scripts
npm start
```

Ça ouvre **http://127.0.0.1:4848** avec un lien « Autoriser un navigateur » à ouvrir une fois. L'interface est en français ou en anglais.

## Sécurité

- Le serveur n'écoute que sur `127.0.0.1` et refuse tout navigateur sans son cookie. Un téléphone n'entre qu'une fois lié.
- Les sessions ne travaillent que dans les dossiers choisis. Un dossier dont les réglages lancent du code (hooks, serveurs MCP) ne démarre qu'avec ton accord.
- Les secrets de ton shell ne passent pas aux sessions, et le serveur n'appelle pas internet (sauf Telegram, les notifications push et `gh`, une fois activés).

## Bon à savoir

- Le [guide](docs/guide/README.fr.md) détaille les sessions, les automates, Telegram, les clés, le serveur MCP et les mods.
- L'app repose sur `claude -p` en stream-json, en partie non documenté: un Claude Code plus récent peut casser quelque chose. [Ouvre une issue](https://github.com/Fantomiald/open-space/issues) si ça arrive.

<details>
<summary><b>Variables d'environnement</b></summary>

| Variable | Rôle | Par défaut |
|---|---|---|
| `OFFICE_ROOTS` | Dossiers autorisés, séparés par `:` (`;` sous Windows). Remplace ceux choisis dans l'app | ceux de l'accueil |
| `OFFICE_DIR` | Où vivent tes données | `~/.open-space` |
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

- Parti de [bureau-des-agents](https://github.com/devlikemasta/bureau-des-agents) (MIT). Serveur, protocole et interface ont été réécrits depuis. Le copyright d'origine reste dans [LICENSE](LICENSE).
- Polices [Geist](https://vercel.com/font), [Inter](https://rsms.me/inter/), [Plus Jakarta Sans](https://fonts.google.com/specimen/Plus+Jakarta+Sans) et [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (OFL), icônes [Lucide](https://lucide.dev) (ISC).
- Ce n'est pas un produit d'Anthropic. Claude et Claude Code sont des marques d'Anthropic.

Licence MIT, par [Fantomiald](https://github.com/Fantomiald).
