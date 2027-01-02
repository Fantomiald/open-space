# Le serveur MCP `open-space`

[English](mcp.md) · [Sommaire du guide](README.fr.md)

Snowkite sert un serveur MCP nommé `open-space` (Streamable HTTP). Par lui, un agent gère les déclencheurs, lance des sessions, ajoute quelqu'un à l'équipe, crée des mods et des dashboards, et change quelques réglages d'affichage. Il n'atteint jamais les clés, les secrets, les dossiers autorisés, les réglages de sécurité ni la confiance des dossiers, et n'écrit jamais de [script](#les-scripts).

## Qui s'en sert

| Appelant | Adresse | Comment il l'obtient |
|---|---|---|
| Chaque session | `/mcp/<session>/<clé>` | Donnée d'office à chaque session. Une session dans un dossier que tu n'as pas approuvé ne l'a pas. Ses appels passent par les permissions de Claude Code comme n'importe quel outil. |
| Un programme externe | `/mcp/external/<clé>` | Activé par toi, voir plus bas. |
| L'agent d'un bot Telegram | `/mcp/messenger/<bot>/<clé>` | Donnée d'office à l'agent du bot. Voir [Bots Telegram](telegram.fr.md). |

Le serveur n'écoute que sur `127.0.0.1`. Un programme sur un autre ordinateur ne peut pas l'atteindre.

## L'accès externe

1. Ouvre **Automates > Accès externe**.
2. Choisis **Activer l'accès externe**. Le panneau affiche l'adresse MCP (garde-la secrète : elle contient la clé), une configuration JSON, et la commande pour Claude Code :

   ```
   claude mcp add --transport http open-space <adresse>
   ```

3. **Régénérer la clé** la remplace : l'ancienne adresse cesse de marcher aussitôt. **Désactiver** la supprime.

La clé est gardée dans `mcp-key` sous `OFFICE_DIR`.

## Les outils

« Tous » veut dire les sessions, le programme externe et l'agent d'un bot.

| Outil | Appelants | Ce qu'il fait |
|---|---|---|
| `list_triggers` | Tous | Liste les déclencheurs, sans leurs tokens : une ligne courte chacun, ou entiers avec leur message, leurs réglages et leurs derniers runs. Facultatifs : `ids`, `name`, `cwd`, `enabled`. Voir [Réponses courtes](#réponses-courtes). |
| `create_trigger` | Tous | Crée un déclencheur cron ou webhook. `name`, `prompt` et `kind` sont obligatoires. `atOnce` (déclencheurs webhook seulement) dit combien de ses runs travaillent à la fois, de 1 à 20, 3 par défaut. `runIn` dit où travaille chaque run : `new` (par défaut), `worktree` (sa propre branche) ou `same` (la session du dernier run). Le dossier est par défaut celui de l'appelant. Répond l'id, le nom et ce qui diffère du défaut. |
| `update_trigger` | Tous | Modifie un déclencheur. Seuls les champs donnés changent, `atOnce` compris (de 1 à 20). Répond l'id, le nom et ce qui a changé. |
| `run_trigger` | Tous | Lance un déclencheur tout de suite. Un déclencheur webhook qui a déjà `atOnce` runs au travail le met en file. Un déclencheur cron dont le run précédent travaille encore l'ignore (un run qui attend seulement la réponse à sa question ne compte pas) ; seuls **Lancer maintenant** et `/run` sur Telegram partent à côté. Depuis un run, seulement un déclencheur que le sien liste dans `mayStart` (jamais en mode plan). |
| `list_pipelines` | Tous | Liste les pipelines : une ligne courte chacun, ou entiers avec leur chef, leurs agents et leur dernier lancement. Facultatifs : `ids`, `name`, `cwd`. Voir [Réponses courtes](#réponses-courtes). |
| `create_pipeline` | Session, externe | Crée un pipeline. `name`, `lead` et `members` sont obligatoires. Répond l'id, le nom, le dossier, le mode de permission et les prénoms des agents. Refusé aux agents d'un pipeline et aux runs d'un déclencheur. |
| `update_pipeline` | Session, externe | Modifie un pipeline. Seuls les champs donnés changent ; les `members` donnés les remplacent tous. Répond l'id, le nom et ce qui a changé. Refusé comme `create_pipeline`. |
| `create_session` | Tous | Lance une session avec un premier message. `prompt` est obligatoire. Facultatifs : `cwd`, `name`, `model`, `permissionMode`, `role`, `remote` (par défaut `false`), `section` (une section existante de la liste), `tags`, `effort`, `isolate` (une branche à elle), `resumeId` (reprendre une conversation), `account` et `provider`. `provider` choisit l'agent : `claude` (par défaut), `codex`, `gemini`, `kimi`, `opencode` ou un agent que tu as ajouté, par id ou par nom. Un agent ou un compte qui n'est pas prêt est refusé et rien n'est lancé ; un modèle que l'agent n'offre pas retombe sur son modèle par défaut, et `notes` dans la réponse le dit. La nouvelle session n'a jamais plus de droits que celle qui la lance, son mode peut donc être plus bas que demandé. `provider` est refusé depuis une discussion, un run d'automate, un agent de pipeline et les sessions qu'ils lancent. Lancée par un run d'automate ou un agent de pipeline, la session suit le réglage « Sessions lancées » de son déclencheur ou de son pipeline : par défaut, elle passe au repos dès qu'un de ses tours finit sans rien laisser pour toi (`restsWhenDone` dans la réponse) ; masquée (`hidden`), elle n'apparaît ni dans la liste ni dans la salle tant qu'elle ne demande rien. |
| `list_accounts` | Tous | Liste les comptes Claude (connecté, par défaut, usage), puis les autres agents sur lesquels `create_session` peut lancer une session (`kind: "agent"`) : prêt ou pourquoi pas, et leurs modèles une fois qu'une session a tourné dessus. |
| `list_roles` | Tous | Liste les rôles Claude Code (`.claude/agents`) qu'un dossier peut utiliser. |
| `create_agent` | Tous | Ajoute quelqu'un à l'équipe, avec des métiers facultatifs parmi `cyber`, `devops`, `tech`, `product`, `design`, `data`, `marketing`, `hr`. |
| `list_mods` | Tous | Liste les mods avec leur id, leur nom et leur dossier. |
| `read_mod` | Session, externe | Lit à travers un mod, avec le compte que tu lui as donné: tickets Jira ou Linear, erreurs Sentry, et ce que la page d'un mod a enregistré. Sans `action`, liste ce que le mod sait faire. |
| `act_on_mod` | Session, externe | Agit à travers un mod, en ton nom: remplir n'importe quel champ d'un ticket par son nom, le déplacer, le commenter, résoudre une erreur. Un déplacement refusé répond avec les champs à remplir. La fenêtre du mod se met à jour aussitôt. Refusé en mode plan. |
| `create_mod` | Tous | Crée un mod à partir d'une demande. Depuis une session, par défaut la session reçoit le dossier et écrit le mod elle-même. `build: "session"` le confie plutôt à une nouvelle session, ce qui se passe aussi depuis l'extérieur. |
| `update_mod` | Tous | Demande une modification d'un mod. Sa session, ou une nouvelle dans son dossier, la fait. |
| `delete_mod` | Tous | Supprime un mod. Son dossier part à la Corbeille. |
| `list_dashboards` | Tous | Liste les dashboards : des grilles de mods. |
| `save_dashboard` | Tous | Crée un dashboard, ou remplace ses tuiles. La grille a 12 colonnes. |
| `delete_dashboard` | Tous | Supprime un dashboard. Ses mods restent. |
| `get_settings` | Tous | Lit les réglages listés plus bas, et les [places](#les-places) des sessions en vie. |
| `update_settings` | Tous | Change certains de ces réglages. Toute autre clé fait refuser toute la demande. |
| `save_style` | Tous | Crée un thème à toi, ou en change un: six couleurs, le reste en découle. Mis tout de suite, sauf `show: false`. |
| `delete_style` | Tous | Supprime un de tes thèmes, ou rend ses couleurs à un thème fourni. |
| `add_wallpaper` | Tous | Copie une image de cet ordinateur parmi tes fonds d'écran et l'affiche. |
| `delete_wallpaper` | Tous | Supprime une de tes images de fond. |
| `list_sessions` | Tous | Liste les sessions : leur état et le genre de réponse qu'elles attendent, et en entier ce qu'elles attendent exactement et ce qu'elles ont dit en dernier. Une session ne voit pas les masquées qui ne demandent rien. Facultatifs : `ids`, `name`, `cwd`, `state`. Voir [Réponses courtes](#réponses-courtes). |
| `send_message` | Tous | Envoie un message à une session. Il attend la fin d'un tour en cours. De l'extérieur ou d'un bot, comme tapé dans Snowkite. Depuis une session, il dit qui écrit et que ce n'est pas toi; refusé vers une session au mode de permission plus libre, sauf si elle l'a lancée. Un run ou un agent de pipeline n'écrit qu'aux sessions qu'il a lancées. |
| `stop_session` | Externe, bot | Interrompt ce que fait une session, comme Interrompre dans Snowkite. La session reste ouverte et garde sa place. |
| `rest_session` | Tous | Met une session au repos, comme Repos dans Snowkite : son processus et son navigateur s'arrêtent, ce qui libère sa place. Un tour en cours est coupé, sans demander. Son prochain message la réveille. Une session ne peut y mettre que celles qu'elle a lancées elle-même avec `create_session` ; toute autre est refusée. |
| `set_remote` | Externe, bot | Active ou coupe Remote Control pour une session. |
| `tag_session` | Session, externe | Met un tag sur la session appelante, ou l'enlève avec `remove: true`. `sessionId` en tague une autre: depuis une session, seulement une qu'elle a lancée avec `create_session`; depuis l'extérieur, n'importe laquelle. `dismissSuggested: true` écarte le tag suggéré. |
| `list_tag_rules` | Session, externe | Liste les règles de Réglages > Tags et sections (le groupe Statut de PR puis les autres, dans l'ordre), les dépôts déjà vus avec leurs sessions et leurs copies de travail, tes tags et tes sections. |
| `save_tag_rule` | Session, externe | Crée une règle ou en remplace une (`id`, une ligne du Statut de PR aussi): `when` (toutes doivent coller: `repo`, `text`, `pr`, `run`) et `actions` (`add`, `remove` un tag, `section`), `on`, `position`. Un nouveau tag rejoint tes tags. |
| `delete_tag_rule` | Session, externe | Supprime une règle ou une ligne du Statut de PR. Les tags et sections posés restent. |
| `move_tag_rule` | Session, externe | Déplace une règle (ou une ligne dans son groupe) à `position`: la règle la plus haute gagne la section. |
| `set_status_rules` | Session, externe | Crée le groupe Statut de PR (ouverte vers main ou master: To MEP, vers staging: To staging, en prod (son code est dans main ou master): Done, aucune PR: In progress), ou le change: `on`, `repos`, `sections` (ranger aussi dans une section du même nom), `reset`, `delete`. |
| `rename_tag` | Session, externe | Renomme un tag partout: sessions, lancements de pipeline, tes tags habituels et les sections rangées par tag. |
| `tune_session` | Session, externe | Change le `model`, l'`effort` ou le `permissionMode` d'une session. Depuis une session, seulement une qu'elle a lancée avec `create_session`, et le mode de permission ne fait que baisser. |
| `duplicate_session` | Session, externe | Copie la conversation d'une session dans une nouvelle session. Depuis une session, seulement une qu'elle a lancée avec `create_session`. |
| `switch_account` | Tous | Passe une session sur un autre compte Claude, dès son prochain message. Des sous-agents, du travail en arrière-plan ou un réveil planifié le retardent jusqu'à leur fin, sauf si l'ancien compte est à sa limite. Depuis une session, elle-même ou une qu'elle a lancée. |
| `launch_pipeline` | Tous | Lance un pipeline sur une tâche maintenant. |
| `delete_trigger` | Tous sauf un bot | Supprime un déclencheur. Tu es prévenu et tu peux le restaurer. |
| `move_to_section` | Tous sauf un bot | Range une session ou un run de pipeline dans une de tes sections. Avec `pipelineId` ou `triggerId`, range un pipeline ou un déclencheur dans les sections des pages Pipelines et Automates. |
| `list_section` | Tous sauf un bot | Liste ce que contient une section. Avec `of: "pipelines"`, une section des pages Pipelines et Automates ; `list_pipelines` et `list_triggers` donnent aussi la `section` de chacun. |
| `link_pull_request` | Session | Lie une pull request à la session, par son adresse ou son numéro, et la surveille. |
| `notify` | Session, externe | Envoie un texte dans ta discussion Telegram. La réponse revient à la session. |
| `read_memory` | Session | Lit la mémoire du projet: une note par son nom, celles qui parlent d'un sujet, ou leur liste. Offert à une session sur un autre agent que Claude (qui a ses propres outils) quand « Partager la mémoire entre les agents » est allumé. |
| `save_memory` | Session | Écrit une note dans la mémoire du projet, signée du nom de l'agent. Refusé en mode plan. Offert comme `read_memory`. |
| `session_messages` | Session, externe | Liste ce qui a été demandé dans une conversation, avec le `seq` qui désigne chaque message. Depuis une session, la sienne ou une qu'elle a lancée avec `create_session`. |
| `fork_session` | Session, externe | Lance une nouvelle session à partir d'une conversation telle qu'elle était avant un message (`before`), ou telle qu'elle est maintenant. `prompt` facultatif. Depuis une session, la sienne ou une qu'elle a lancée. |
| `rewind_session` | Session, externe | Ramène une session avant un message, avec ses fichiers si `files: true`. `preview: true` dit seulement ce qui partirait, `undo: true` annule le retour. Depuis une session, seulement une qu'elle a lancée. |
| `retry_session` | Session, externe | Repose le dernier message d'une session, avec un autre `model` au besoin. Depuis une session, seulement une qu'elle a lancée. |
| `mark_unread` | Session, externe | Marque une session non lue dans la liste: `sessionId`, sinon celle qui appelle. |
| `list_machines` | Session, externe | Liste les autres ordinateurs que tu as liés, avec leur état et leurs sessions. |
| `start_on_machine` | Session, externe | Lance une session sur un ordinateur lié: `machine`, `cwd` (un dossier de là-bas) et `prompt` sont obligatoires. Jamais dans un mode de permission plus libre que celui de la session qui appelle. |
| `install_mod` | Tous sauf un bot | Installe un mod du catalogue (`entry`), ou liste le catalogue sans `entry`. |
| `use_mac_apps` | Session | Te demande d'activer les apps du Mac pour la session. Ton accord ne compte que donné dans Snowkite, sur le Mac: ni téléphone, ni Telegram, ni l'app Claude. La session est ensuite relancée avec ces outils et reprend seule. Chaque app reste demandée. Pas proposé à un run, un pipeline ni une session sur un autre agent. |
| `connect_tool` | Session | Te demande de connecter un outil de la page Outils (Notion, Linear, Sentry...). Une fois ton accord donné, sa page de connexion s'ouvre dans ton navigateur; la session ne voit jamais de clé. Elle est ensuite relancée avec l'outil. Figma et GitHub se connectent depuis la page Outils. |
| `pin_session` | Tous | Épingle une session (`sessionId`, sinon la sienne) ou un lancement de pipeline (`runId`) en haut de la liste, ou le désépingle (`pinned`). |
| `manage_section` | Tous | Crée (`create: true`), renomme (`rename`), déplace (`move`: `up` ou `down`) ou supprime (`delete: true`) une section de la liste, trouvée par son nom. Ses sessions retournent dans « À ranger ». `of: "pipelines"` le fait sur une section des pages Pipelines et Automates. |
| `pipeline_run` | Tous sauf les agents du pipeline | Agit sur un lancement de pipeline: `action` vaut `stop`, `halt`, `continue` ou `reopen`; `name` le renomme. |
| `configure_mod` | Tous | Change le `name`, l'`icon`, le `refresh` (secondes) ou le `refreshTrigger` d'un mod. Ses variables ne sont jamais touchées d'ici. |
| `answer_permission` | Externe | Répond à ce qu'une session attend : une permission avec `allow`, `deny` ou `always` (quand c'est proposé), ou une question avec ses réponses. Une demande de clés ne se répond que dans Snowkite. |
| `send_file` | Session, bot | Envoie un fichier dans ta conversation Telegram par son chemin absolu, avec une légende facultative. Le bot est facultatif quand tu n'en as qu'un. |
| `rename_session` | Tous | Renomme une session (`sessionId`, sinon la sienne) ou un lancement de pipeline (`runId`). |
| `set_pending` | Session | Dit ce que la session qui appelle laisse en suspens, une ligne courte par point (8 au plus), à la place de la liste d'avant : une PR à ouvrir, une clé à fournir. Une liste vide l'efface. Les lignes s'affichent dans le panneau État, sous « En suspens ». |
| `show_result` | Session | Montre une carte de résultat dans le fil: `items`, jusqu'à 8 captures, vidéos ou pages HTML en liste horizontale, ouvertes en grand au clic (deux images de même forme se superposent), et `checks`, des commandes déjà lancées: Snowkite montre comment chacune a vraiment fini, ses tests comptés et sa sortie. Sans écran, les `checks` seuls. Une seule carte par tour; le même `title` la remplace par une v2. Refusée quand il n'y a rien à voir. |
| `finish_run` | Session | Pour le run d'un déclencheur seulement : dit que la tâche est faite. La session se ferme à la fin du tour, et sa conversation reste dans Reprendre. Facultatif, `quiet: true` : rien pour l'utilisateur, les bots ne sont pas prévenus que ce run a fini (ses fichiers et une erreur le sont quand même). Ailleurs, il renvoie une erreur. |
| `with_approval` | Session | Lance `run_trigger`, `launch_pipeline` ou `create_trigger` pour un déclencheur ou un pipeline qui a des droits que tu lui as donnés (règles de permission, ton Chrome, des clés, un autre agent) ou un mode de permission plus libre que celui de la session. Snowkite demande ton accord à chaque fois, avec son nom et les arguments, quel que soit le mode. Dans un run d'automate, sans réponse dans le délai des réglages, c'est non. |
| `switch_browser` | Session | Passe la session sur « Mon Chrome » (ton vrai Chrome, par défaut) ou sur le navigateur partagé, seulement si tu le lui as demandé. Claude Code te demande toujours ton accord, quel que soit le mode : dans Snowkite, sur Telegram ou dans l'app Claude avec Remote Control. Une fois validé, la session est relancée avec ce navigateur à la fin de son tour et reprend seule. |

Aucun outil n'éteint une session : ça se fait depuis l'interface. Voir [Sessions](sessions.fr.md).

Une session ou un bot ne peut pas fixer les règles d'un déclencheur (`allowedTools`) ni les déclencheurs que ses runs peuvent lancer (`mayStart`). Seul le programme externe le peut.

## Les places

`get_settings` répond aussi `places` : `max` (combien de sessions peuvent être en vie à la fois, en ce moment), `forRuns` (combien d'entre elles les runs de déclencheurs et les agents de pipeline peuvent prendre : 2 sont gardées pour les sessions que tu ouvres), `live` (combien sont en vie) et `setBy` (`settings` ou `OFFICE_MAX_LIVE`).

`update_settings` change `maxLive`, un nombre entier de 3 à 40, appliqué tout de suite. Un nombre plus bas n'arrête personne. Il est refusé tant que `OFFICE_MAX_LIVE` est fixée.

`create_trigger` et `update_trigger` changent `atOnce`, un nombre entier de 1 à 20, pour un déclencheur webhook.

Le run d'un déclencheur et l'agent d'un pipeline peuvent lire ces nombres mais pas les changer : `maxLive` et `atOnce` leur sont refusés. Une valeur hors bornes est refusée, jamais arrondie.

## Réponses courtes

Une session et l'agent d'un bot reçoivent des réponses courtes. Le programme externe reçoit tout, indenté, comme ses scripts l'attendent.

### Les listes

`list_triggers`, `list_pipelines` et `list_sessions` répondent une ligne courte par élément, puis une phrase qui dit combien sont montrés, ce qui manque et comment l'avoir.

| Liste | Ce qu'une ligne contient | Filtres |
|---|---|---|
| `list_triggers` | `id`, `name`, `enabled`, `kind`, `cron` (un déclencheur cron), `mayStart` (s'il y en a), `needsApproval` (s'il le faut) | `name`, `cwd`, `enabled` |
| `list_pipelines` | `id`, `name`, `note` (s'il y en a une), `needsApproval` (s'il le faut) | `name`, `cwd` |
| `list_sessions` | `id`, `name`, `address` (si elle en a une), `state`, `cwd`, `waitsFor` (les genres, si elle attend) | `name`, `cwd`, `state` |

- `ids` : des ids, ou des noms exacts (majuscules ou non). Ceux-là sont répondus en entier. Les noms sans correspondance sont cités, et c'est une erreur quand aucun ne correspond.
- `name` : une partie du nom. `cwd` : ce dossier absolu ou un dossier dessous, à travers un lien symbolique ou non. `enabled` : `true` ou `false`. `state` : `starting`, `work`, `perm` (attend une réponse), `wait` (tour fini), `done` ou `error`.
- `full` : pour le programme externe seulement, qui reçoit des lignes entières par défaut : `false` lui donne les courtes. Une session et l'agent d'un bot n'ont des lignes entières qu'avec `ids`, pour que lire un élément n'amène pas toute la liste.

### Les changements

Un agent d'un pipeline peut en recruter d'autres pendant un lancement : donne-lui `recruit` dans `members`, par exemple `{ "max": 4, "models": ["sonnet", "opus"], "agent": "developer" }`. Il repère, découpe et choisit combien il en faut, sans te demander. Ils ont son dossier, son compte et ses droits, jamais plus, et la suite les attend tous. Leurs places comptent dans les 12 agents d'un pipeline. `null` retire ce droit ; laissé de côté, il est gardé.

`create_trigger`, `update_trigger`, `create_pipeline` et `update_pipeline` répondent l'`id`, le `name` et ce qui a changé, pas l'objet entier :

- Un déclencheur neuf : `changed` contient ce qui diffère du défaut, avec son dossier et son mode de permission.
- Un pipeline neuf : son dossier, son mode de permission et les prénoms de ses agents.
- Une modification : `changed` contient les nouvelles valeurs. Pour les `members` d'un pipeline, il dit qui est arrivé, qui est parti, quels champs de qui ont changé et, quand des agents ont changé de place, leur nouvel ordre (`order`).
- Une valeur de plus de 200 caractères est dite par sa longueur, par exemple `(1,500 characters)`.

Avant de changer une valeur faite de plusieurs parties (le `restrict` d'un déclencheur, les `members` d'un pipeline), lis l'entier avec `ids`.

## Une liste plus courte sur OpenCode

Une session sur OpenCode ne démarre pas avec tous les outils ci-dessus. Elle a ceux dont toute session se sert, ceux que son déclencheur ou son pipeline autorise, et `find_tools`, qui ajoute les autres par leur nom quand la session en a besoin. `find_tools` passe sans demander, puisqu'il ne change que la liste. Chaque outil ajouté est ensuite demandé, autorisé ou refusé sous son propre nom. Tous les autres appelants reçoivent la liste entière.

Pourquoi : OpenCode envoie le schéma de chaque outil à chaque requête. La première requête fait environ 22 200 tokens avec la liste entière et 9 800 avec la liste courte (estimation sur OpenCode 1.19.6, sans les outils du navigateur).

## Les scripts

Un [script](automations.fr.md#scripts) est une commande que Snowkite lance lui-même, avec les droits de ton utilisateur et sans demande de permission. Aucun outil n'en écrit : ni ceux d'une session, ni ceux d'un bot, ni ceux du programme externe. Toi seul le fais, dans Snowkite.

`list_triggers` et `list_pipelines`, demandés [en entier](#réponses-courtes), montrent les scripts en place. Un outil peut en redonner un exactement tel qu'il est montré, jamais un autre. Le `script` d'un déclencheur laissé de côté est gardé. Une étape de script absente des `members` d'un pipeline est retirée, tant qu'aucune étape ne l'attend.

| Outil | Ce qui est refusé |
|---|---|
| `create_trigger` | Tout `script`. |
| `update_trigger` | Un script nouveau, modifié ou retiré (`null`). Un autre dossier pour un déclencheur dont le script n'a pas le sien, car cela déplacerait la commande. Depuis une session ou un bot, un déclencheur qui a un script garde aussi son message, son dossier, son pipeline et son mode de permission, et un déclencheur ne peut pas être modifié pour lancer un pipeline qui a une étape de script. |
| `create_pipeline` | Toute étape de script. |
| `update_pipeline` | Une étape de script nouvelle ou modifiée, ou tout autre champ d'une étape de script : redonne-la par son nom, telle qu'elle est montrée. Retirer une étape de script qu'une autre étape attend. Un autre dossier pour un pipeline qui a une étape de script sans dossier à elle. |
| `pipeline_send_back` | Renvoyer une étape de script : elle repart d'elle-même après un KO, ou tu la relances. |
| `start_pipeline_agent` | Démarrer une étape de script, sauf quand elle attend le lead. |

Les scripts que tu as écrits tournent toujours : `run_trigger` et `launch_pipeline` les démarrent comme le reste.

## Les réglages accessibles par MCP

`language`, `theme`, `pet`, `festivals`, `officeLife`, `notifications`, `autoTag`, `autoTagRule`, `remoteByDefault`, `model`, `effort`, `idleCompact`, `timeFormat`, `timestamps`, `turnDuration`, `detailedActions`, `reduceMotion`, `windowStyle`, `customStyleId`, `wallpaper`, `wallpaperVersion`, `panelOpacity`, `aquarium` (la bannière), `banner`, `bannerPlace`, `bannerMod` (un mod dans la bannière), `appIcon` (l’icône dans le Dock du Mac), `sessionLayout`, `tabsBySection`, `quietTabs`, `restoreTabs`, `tagColors`, `copyOnSelect`, `promptSuggestions`, `isolate`, `autoPip`, `railShortcuts`, `railHidden` (les pages masquées du rail), `modSort`, `railMods` (6 mods au plus), `automataPaused` (jamais depuis un run d'automate) et `tagRules` (les règles d'un bloc: les outils plus haut sont plus simples).
