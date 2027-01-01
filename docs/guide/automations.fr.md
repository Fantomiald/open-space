# Automates et déclencheurs

[English](automations.md) · [Sommaire du guide](README.fr.md)

Un déclencheur lance une session tout seul, à heure fixe (cron) ou quand un autre programme appelle son webhook. Il peut d'abord lancer un [script](#scripts) qui décide s'il y a quelque chose à faire, ou ne lancer qu'un script. Les déclencheurs se gèrent dans le panneau **Automates**, onglet **Déclencheurs**. Il s'ouvre depuis l'automate de la salle, ou depuis **Réglages > Automates et connexions**.

## Créer un déclencheur

| Champ | Ce qu'il fait | Par défaut |
|---|---|---|
| Nom | Comme il apparaît dans la liste. Ses runs prennent ce nom, avec un numéro s'il est pris. 60 caractères au plus. | |
| Dossier du projet | Où la session travaille. Il doit être dans un des dossiers autorisés. | |
| Message de départ | Envoyé à la session à chaque lancement. 20 000 caractères au plus. | |
| Lance | Une session, un pipeline, ou [un script seul](#scripts). | une session |
| Condition | Un [script](#scripts) lancé avant tout départ. | désactivée |
| Départ | À heure fixe (cron) ou par webhook. | cron |
| Horaire | Cron à 5 champs, heure locale : minute heure jour mois jour-de-semaine. | `0 8 * * 1-5` (8 h en semaine) |
| Rôle Claude Code | Un fichier `.claude/agents/<rôle>.md` du projet ou de `~/.claude`, lancé avec `--agent`. | aucun |
| Modèle | Le modèle de la session. | vide |
| Mode de permission | Ce que la session peut faire sans te demander. | `auto` |
| Règles | Les outils qu'elle utilise sans demander, en plus de son mode. Une règle par ligne au format de Claude Code, 40 au plus. | aucune |
| Peut lancer | Les autres déclencheurs que ses runs peuvent lancer eux-mêmes avec `run_trigger` (un coordinateur et ses ouvriers). Se règle dans Snowkite seulement, jamais depuis une session. | aucun |
| Clés | Des valeurs données à chaque run par `os-secret`, collées ici ou choisies parmi tes clés enregistrées (voir plus bas). | aucune |
| Remote Control | Suivre le run et valider depuis l'app Claude du téléphone. | activé |
| Navigateur pour tes comptes | Comme les réglages, le navigateur partagé, ou « Mon Chrome » (ton vrai Chrome via Claude in Chrome). Snowkite ouvre Chrome en arrière-plan s'il est fermé (macOS). Se règle dans Snowkite seulement, jamais depuis une session. | comme les réglages |
| Prévenir sur | Les bots Telegram qui reçoivent ce que ses runs attendent et les fichiers qu'ils envoient. | aucun |
| Prévenir à la fin | Envoie aussi la dernière réponse de chaque run à ces bots. Désactivé, un run à qui tu as répondu depuis Telegram (message ou question) envoie quand même sa réponse suivante, sauf si Remote Control est activé pour lui. | activé |
| Plafond de coût ($) | Le run s'arrête une fois cette somme dépensée, estimée au prix public, avec les sessions et les pipelines qu'il a lancés : tout s'arrête. 1 000 au plus. | pas de plafond |
| Plafond de temps (min) | Le run s'arrête au bout de ces minutes, avec ce qu'il a lancé. Le temps où un pipeline attend seulement **Ton go** ne compte pas. 1 440 au plus. | pas de plafond |
| Actif | Éteint, il ne part plus tout seul. | activé |

Tu peux avoir 50 déclencheurs au plus.

Clic droit sur un déclencheur, puis **Ranger dans…**, pour le mettre dans une section à toi (Pro, Perso…), ou glisse-le dedans. Un clic droit dans le vide de la liste crée une section vide. La page Pipelines a les mêmes sections, et chaque page ne montre que celles qu'elle utilise. Double-clic sur le nom d'une section pour la renommer, clic droit pour la déplacer ou la supprimer.

Les raccourcis de règles ajoutent ces règles :

| Raccourci | Règles |
|---|---|
| Lire le code | `Read`, `Grep`, `Glob` |
| Modifier les fichiers | `Edit`, `Write` |
| Lancer les scripts npm | `Bash(npm test *)`, `Bash(npm run *)` |
| Commit | `Bash(git add *)`, `Bash(git commit *)` |
| Push | `Bash(git push *)` |
| Ouvrir une PR | `Bash(gh pr create *)` |

Tout ce que le mode et les règles ne couvrent pas attend ton accord, dans Snowkite, sur Telegram, ou dans l'app Claude avec Remote Control.

Si les réglages du dossier font tourner du code (hooks, serveurs MCP), le dossier doit avoir été approuvé une fois. Personne n'est là pour répondre à cette question quand un déclencheur part : le run échoue tant que tu n'as pas ouvert une session dans ce dossier depuis Snowkite pour l'approuver.

## Où travaille chaque run

**Session de chaque run**, sur le déclencheur, dit où travaillent ses runs :

- **Nouvelle** (par défaut) : une session à elle, dans le dossier.
- **Worktree** : une session sur sa propre branche. Quand le run dit avoir fini, le worktree est supprimé s'il ne contient rien ; sinon sa branche t'attend comme les autres. Le dossier doit être dans un dépôt git.
- **La même** : la session du dernier run continue, avec sa conversation, un run à la fois. Ses plafonds repartent de zéro à chaque run. Si tu l'as éteinte, ou si tu as changé le dossier, l'agent, le rôle ou les droits du déclencheur, le run suivant en ouvre une nouvelle.

## Déclencheurs à heure fixe

Snowkite regarde les horaires toutes les 20 secondes et lance chaque déclencheur qui correspond une fois par minute. Un run à la fois : tant que le précédent travaille ou attend ton accord, le lancement suivant est ignoré. Un run que tu lances toi-même (**Lancer maintenant**, `/run` sur Telegram) part toujours, à côté de celui qui travaille encore ; l'horaire attend alors que les deux aient fini. Un run qui attend seulement ta réponse à sa question ne bloque pas le déclencheur : le suivant part, et ta réponse arrive quand même au run qui l'a posée (un seul run de ce genre à la fois).

## Déclencheurs par webhook

Chaque déclencheur par webhook a son adresse, affichée dans le déclencheur une fois créé :

```
http://127.0.0.1:<port>/hooks/<id du déclencheur>/<token>
```

Un `POST` sur cette adresse lance un run. Le corps de la requête (64 Ko au plus, sinon `413`) est ajouté au message de départ comme des données, dans un bloc délimité, jamais comme des instructions. Un [script](#scripts) le lit sur son entrée standard. Le JSON est remis en forme. Le serveur répond `202` avec `{"outcome": "..."}`, ou `404` quand le déclencheur n'existe pas, est en pause, ou que le token est faux. Un appel qui doit attendre une place libre a sa réponse tout de suite (`"outcome": "seat"`) et part plus tard.

Un expéditeur qui réessaie ne lance pas un second run : un envoi avec le même identifiant dans les 24 heures reçoit l'issue du premier. Un run échoué ou ignoré repart. L'identifiant est lu dans `X-GitHub-Delivery`, `X-Gitea-Delivery`, `X-Forgejo-Delivery`, `X-Atlassian-Webhook-Identifier`, `Linear-Delivery`, `X-Shopify-Webhook-Id`, `Webhook-Id`, ou dans `Idempotency-Key`, que tu peux ajouter à tes propres appels. Sans identifiant, chaque appel est un run.

```
curl -X POST --data '{"issue": "PROJ-123"}' http://127.0.0.1:4848/hooks/<id du déclencheur>/<token>
```

Chaque appel lance sa propre session, 3 au plus en même temps par défaut. **Runs à la fois**, sur le déclencheur, règle ce nombre de 1 à 20. Les appels suivants attendent dans une file, dans l'ordre, 20 au plus. Au-delà, ils sont ignorés. La file vit en mémoire : les appels encore en attente quand Snowkite s'arrête sont perdus, et marqués comme tels. Baisser le nombre n'arrête aucun run.

Un run a aussi besoin d'une [place](sessions.fr.md#la-limite-de-sessions-actives) libre parmi les sessions en vie, et 2 places sont toujours gardées pour les sessions que tu ouvres. Quand les autres sont toutes prises, le run affiche « en attente d'une place », démarre tout seul dès qu'une se libère, et l'appel n'a sa réponse qu'à ce moment-là.

### Depuis un service en ligne

L'adresse ci-dessus ne répond qu'à cet ordinateur. Pour Jira, GitHub ou un autre service en ligne :

1. Lance un tunnel vers le port des webhooks. Ce port est `PORT + 1` (`4849` par défaut, `OFFICE_HOOKS_PORT` pour le changer) et ne répond qu'aux webhooks. Pour essayer vite : `cloudflared tunnel --url http://localhost:4849`.
2. Colle l'adresse publique que le tunnel te donne dans **Réglages > Automates et connexions > Adresse publique des webhooks**. Elle doit commencer par `https://`.
3. Recopie l'adresse du déclencheur : elle commence maintenant par l'adresse publique.

## Lancer et tester

- **Lancer maintenant** lance un vrai run tout de suite, avec le message de départ.
- **Simuler un appel** (déclencheurs par webhook) envoie un corps comme si le webhook l'avait reçu, en mode plan et sans aucune règle : la session dit ce qu'elle ferait et ne change rien.

Le déclencheur garde ses 100 derniers runs. Chacun a une source (`cron`, `webhook`, `manual`, `agent`, `test`) et une issue : script en cours, lancé, en attente, annulé, ignoré ou échoué. Un appel en attente peut être annulé.

## Les clés

Les clés d'un déclencheur sont données au `os-secret` de chaque run à son lancement. La session reçoit leurs noms, pas leurs valeurs. Une fois enregistrées, elles ne peuvent plus être relues, seulement remplacées. Elles sont gardées dans le coffre avec la portée « ce déclencheur » (sans coffre, dans `trigger-keys.json`). Elles ne passent jamais par le serveur MCP.

**Choisir une clé enregistrée** donne au déclencheur une ou plusieurs clés de **Réglages > Clés** : celles de partout, et celles de son projet (celui de son dossier, ou du dossier de sa condition s'il lance un pipeline). Le déclencheur garde un lien, pas une copie : remplace la clé dans les réglages, et le prochain run de chaque déclencheur lié prend la nouvelle. Un nom ne vaut que pour une clé : en choisir une remplace celle collée ici sous le même nom, et l'inverse aussi.

Une clé liée qui est supprimée, illisible ou d'un autre projet s'affiche en ambre sur le déclencheur. Un run qui en a besoin ne part pas, et dit laquelle manque. L'enregistrer à nouveau, au même nom et à la même portée, suffit à réparer le lien.

Toi seul fais ce lien, dans Snowkite : jamais une session, un bot ni un programme externe. Sans lien, les runs ne reçoivent aucune clé d'un projet ou de partout. Il faut le coffre, donc l'app de bureau. Voir [Secrets](secrets.fr.md).

## Finir un run

La session d'un run peut appeler l'outil MCP `finish_run` une fois sa tâche faite, quand rien ne t'attend. Elle se ferme 5 secondes après la fin de ce tour, et sa conversation reste dans Reprendre. Avec `quiet: true`, le run dit qu'il n'a rien pour toi : les bots Telegram ne sont pas prévenus qu'il a fini, même avec **Prévenir à la fin** activé (les fichiers qu'il a envoyés et une erreur le sont quand même). Ce choix vaut pour ce run seulement : le **Prévenir à la fin** du déclencheur reste tel quel pour les autres. Un run qui ne l'appelle jamais se ferme au bout d'une heure laissé seul en `wait`. Un nouveau tour annule la fermeture.

## Scripts

Un script est une commande que Snowkite lance lui-même, sans agent ni modèle : il ne coûte aucun token. Il peut être la **condition** d'un déclencheur, tout le run d'un déclencheur à **script seul**, ou une **étape d'un pipeline**.

Il n'a aussi ni demande de permission ni bac à sable : il fait tout ce que ton compte utilisateur peut faire. Toi seul écris ou changes donc un script, sur cet ordinateur (ou depuis un appareil lié à qui tu as donné l'accès complet). Les sessions, les bots et les programmes externes ne le font jamais (voir [Serveur MCP](mcp.fr.md)), et un appareil sans accès complet ne voit ni la commande ni les noms des clés.

**Attention.** Une commande qui exécute un fichier du projet (`npm test`, `make`, `./deploy.sh`) exécute ce qu'un agent y a écrit, avec tes droits et les clés que tu as données au script. Garde hors du projet un script qui détient une clé ou qui pousse. Même `git` lit les hooks et les réglages du dépôt, qu'un agent qui y travaille peut changer.

### Sur un déclencheur

- **Condition** : un interrupteur dans le formulaire du déclencheur. Le script passe d'abord, et la session ou le pipeline ne démarre que s'il sort avec `0`. Avec **Donner sa sortie au run**, ce qu'il a écrit sur la sortie standard (les 4 000 derniers caractères) est ajouté au message de départ, ou à la tâche du pipeline, comme des données, jamais comme des instructions.
- **Un script seul**, dans **Lance** : le déclencheur lance le script et aucun agent, il n'a donc pas besoin de message de départ. Son code de sortie, sa durée et la fin de sa sortie sont gardés dans les runs du déclencheur. Un échec est notifié, pas une réussite.

Un run attend son script comme il attend sa session : un déclencheur cron saute pendant ce temps le lancement suivant, et un déclencheur webhook le compte parmi ses runs à la fois. Une condition en échec s'affiche dans les runs avec la raison, et son premier échec est notifié : les suivants à la file ne le sont pas, jusqu'à ce qu'elle remarche. **Simuler un appel** ne lance aucune condition, et n'est pas proposé pour un script seul. Un déclencheur à lancement unique avec une condition reste actif tant que la condition n'a pas dit de démarrer.

### Codes de sortie

| Code de sortie | Condition, ou script seul | Étape d'un pipeline |
|---|---|---|
| `0` | Ça démarre. Seul : réussi. | OK |
| `118` | Rien à faire : le run est sauté, pas en échec. | KO |
| Tout autre code, ou temps dépassé | Erreur : rien ne démarre. | KO |

Pourquoi `118` : `1` est ce que renvoient la plupart des programmes cassés, et `77` comme ses voisins sont des erreurs de curl lui-même. Une vérification qui a planté ne doit jamais ressembler à une boîte vide.

Les runs qui n'ont rien trouvé à faire, l'un après l'autre, ne font qu'une ligne dans les runs, avec leur nombre.

Une condition doit aussi être juste en cas d'échec : capture d'abord la réponse et sors avec le code de l'erreur quand l'appel échoue, puis sors avec `118` quand la réponse est vide.

```sh
issues=$(gh issue list --label ready --json number,title --jq '.[] | "#\(.number) \(.title)"') || exit $?
[ -n "$issues" ] || exit 118
printf '%s\n' "$issues"
```

Dans un tube (`gh ... | grep ...`), un `gh` en échec ressemblerait à rien à faire.

### L'entrée standard

| Où | Ce que le script lit |
|---|---|
| Déclencheur appelé par son webhook | Le corps de la requête, tel que reçu. |
| Déclencheur lancé avec `/run <nom> <texte>` sur Telegram | Le texte. |
| Déclencheur lancé autrement (cron, **Lancer maintenant**, `run_trigger`) | Rien. |
| Étape d'un pipeline | Une ligne JSON : la tâche, et ce qu'ont donné les étapes qu'elle attend. |

La ligne d'une étape ressemble à ceci, où `output` est la fin de ce qu'un script a écrit, ou la dernière réponse d'un agent (4 000 caractères au plus chacune) :

```json
{"task":"Fix issue #12","before":[{"name":"Tests","output":"12 passed"}]}
```

```sh
jq -r '.task, (.before[] | "\(.name): \(.output)")'
```

Les données d'un webhook et les mots des agents n'arrivent que là, jamais dans la commande.

### Environnement, clés, dossier, temps

- **Shell** : la commande tourne comme une commande `!`, avec ton shell (`$SHELL`, `cmd.exe` sous Windows). Les exemples d'ici sont pour sh, bash et zsh.
- **Environnement** : ce que reçoit une session (`PATH`, `HOME`, les noms de `OFFICE_ENV_PASSTHROUGH`, voir [Réglages](settings.fr.md)), sans le jeton de Claude ni aucune `ANTHROPIC_*`, plus les clés que le script nomme.
- **Clés** : des noms seulement, un par ligne, données en variables d'environnement. Le script d'un déclencheur les prend dans les **Clés** du déclencheur (collées ou choisies), que toutes les sessions du déclencheur peuvent aussi utiliser. Celui d'une étape reçoit les clés données au lancement du pipeline, puis celles enregistrées pour le projet ou pour partout (voir [Secrets](secrets.fr.md)). Une clé qui manque arrête le run avant que la commande ne démarre. Les valeurs de ces clés sont masquées dans la sortie.
- **Dossier** : une condition tourne dans son **Dossier du script**, sinon dans le dossier du déclencheur (un déclencheur qui lance un pipeline n'en a pas : donne le sien à la condition). Un script seul tourne dans le **Dossier du projet** du déclencheur. Celui d'une étape tourne dans le dossier de l'étape, sinon dans celui du pipeline. Il doit être dans un des dossiers autorisés.
- **Temps** : 10 minutes par défaut, de 1 à 1440. Au-delà, le script et ce qu'il a lancé sont arrêtés.

### Une étape d'un pipeline

Une étape de script n'a pas de session : la vue du pipeline montre son état, et l'ouvrir montre son code de sortie, sa durée et la fin de sa sortie (les deux flux, 4 000 caractères). Les agents qui l'attendent reçoivent cela aussi, comme des données. Elle attend comme un agent : d'autres étapes, ton go, un délai, une pull request qu'un agent a ouverte, ou le lead. Un agent ou le lead ne la renvoie jamais au travail, et le lead ne la démarre que quand elle attend le lead.

Sur un KO, **Si son verdict est KO** vaut comme pour un agent : le pipeline s'arrête (par défaut), le lead décide, ou il continue. Ou relie son KO à un agent : cet agent reçoit la sortie et se remet au travail, et le script repart quand il a fini (10 fois au plus). Pour le relier, tire le point rouge de l'étape sur l'agent, ou choisis **Renvoyer** dans le panneau de l'étape (un clic sur le point t'y mène). Pareil pour l'étape d'un agent.

Un script qui avait réussi repasse quand le travail avant lui est refait, peu importe qui l'a renvoyé : une revue, un autre script, le lead ou toi. L'agent qui a renvoyé le travail ne le regarde à nouveau qu'une fois passés les scripts entre les deux, et il reçoit leur sortie. Cela vaut pour tous les scripts après ce travail, un push compris : mets **Ton go** sur celui qui ne doit pas repartir de lui-même.

**Arrêter** arrête aussi un script en cours et ce qu'il a lancé, comme clore le lancement. **Reprendre** relance ce script **depuis le début** : écris-en un qui peut tourner deux fois. Un script qui attend ton go le redemande avant chaque lancement. Quitter Snowkite arrête aussi les scripts : une étape peut ensuite être relancée, et le run d'un déclencheur est marqué en échec. Sur un déclencheur, le bouton **Arrêter** d'un run arrête son script.

### Un exemple complet

Le pipeline « Issues prêtes », dans le dossier du projet, est lancé par un déclencheur cron `0 8 * * 1-5` avec **Condition**, **Donner sa sortie au run**, et le projet comme **Dossier du script** :

| # | Étape | Ce que c'est | Quand elle démarre |
|---|---|---|---|
| 0 | Du nouveau ? | La condition du déclencheur : les trois lignes plus haut. | À 8 h en semaine. |
| 1 | Code | Un agent : « Retire le label `ready` de la première issue de la liste, corrige-la sur une nouvelle branche, commit. » | Au lancement. |
| 2 | Tests | Un script : `npm test` | Après Code. Sa sortie KO est reliée à Code. |
| 3 | Revue | Un agent, **Fini quand** : son verdict. | Après Tests. Sa sortie KO est reliée à Code. |
| 4 | Publier | Un script : `git push -u origin HEAD && gh pr create --fill` | Après Revue, avec **Ton go**. |

Rien à faire ne coûte rien : aucune session ne démarre. Des tests en échec retournent à Code avec leur sortie, puis repassent. Ce que Code change après un KO de Revue repasse par Tests, puis Revue le regarde. Seul Publier pousse, après ton go : les agents n'ont donc pas besoin du droit de pousser.

Un déclencheur à heures fixes saute un départ tant que le pipeline qu'il a lancé travaille encore : un agent, un script ou une étape qui attend ton go. Un pipeline resté ouvert sur un agent en échec ou un KO ne le retient pas. Retirer le label évite que la vérification suivante reprenne la même issue.

`npm test` exécute des fichiers que les agents ont écrits : ne lui donne aucune clé. Publier est écrit dans Snowkite, hors du projet, mais `git push` exécute quand même les hooks du dépôt : lis le diff avant ton go.

## Depuis un agent

Les sessions, un programme externe et un bot Telegram gèrent les déclencheurs par le serveur MCP : `list_triggers`, `create_trigger`, `update_trigger`, `run_trigger`. Seul le programme externe peut fixer les règles d'un déclencheur. Un run, ou une session qu'il a lancée, ne crée ni ne change de déclencheur, ne supprime que celui du run, et ne lance que ceux que le sien liste dans **Peut lancer** ; un test n'en lance aucun. Voir [Serveur MCP](mcp.fr.md).
