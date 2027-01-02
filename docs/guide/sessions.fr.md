# Les sessions et leur cycle de vie

[English](sessions.md) · [Sommaire du guide](README.fr.md)

Chaque session est un processus de son agent (`claude -p` pour Claude Code, une commande ACP pour les autres). Cette page explique quand ce processus tourne, quand il s'arrête, et ce qui compte dans la limite.

## Les états

| État | Ce que ça veut dire |
|---|---|
| `starting` | Le processus démarre. |
| `work` | Claude travaille sur un tour. |
| `perm` | Claude t'attend : une permission, une question ou une clé. |
| `wait` | Rien ne tourne : le tour est fini, ou la session n'a pas encore démarré. C'est à toi. Une session dont le processus a été libéré reste en `wait`. |
| `done` | Le processus `claude` s'est terminé de lui-même, proprement. |
| `closed` | Tu l'as fermée. Elle peut être reprise. |
| `error` | Le processus est mort anormalement, ou n'a pas pu démarrer. |

## D'où part une session

Dans le lanceur, le bouton à côté du dossier dit où la session travaille. **Sur tes fichiers** : elle les modifie directement. **Dans une copie à part** : elle a sa propre branche, dans un worktree, et tes fichiers ne bougent pas. La dernière ligne du menu (**Depuis main**) dit d'où part la copie :

- une **branche**, de cet ordinateur ou du dépôt distant. Avec GitHub ou GitLab activé dans les réglages, elle est d'abord relue : la session part de ses derniers commits ;
- un **worktree existant** qu'aucune session n'utilise. Si tu l'as fait toi-même, il reste tel quel une fois la session éteinte ;
- une **pull request**, par son titre, son numéro ou son adresse. La session travaille sur sa branche, et ses push y retournent. Si elle vient d'un fork, ses hooks et serveurs MCP ne tournent pas, et tes `.env`, les dépendances et le script de création n'y sont pas mis ;
- une **issue**, qui donne à la session son premier message et nomme sa branche.

Le script de création du projet (**Réglages > Worktrees**) tourne pendant que la session travaille déjà. Une icône tourne sur sa branche, en haut de la session, jusqu'à la fin, et le fil dit comment il a fini.

## Interrompre, Repos, Éteindre

Le menu de la session propose trois façons d'arrêter.

- **Interrompre** arrête le tour en cours. La session reste ouverte et garde son processus. L'outil MCP `stop_session` et la commande Telegram `/stop` font la même chose.
- **Repos** met la session en veille. Son agent s'arrête et la session ne prend plus de place. Son prochain message relance le processus sur la même conversation. Activer Remote Control la rappelle aussi. L'outil MCP `rest_session` fait la même chose.
- **Éteindre** retire la session de Snowkite. Ses clés sont oubliées. Si elle a sa propre branche, tu choisis de la fusionner, la garder ou la jeter. Son dossier reste s'il contient des fichiers que git ignore et qui n'existent que là (un `.env` changé, une base locale), sauf si tu supprimes tout. Tu peux la reprendre depuis **Reprendre** : elle revient avec son nom, et avec tout son fil pendant 30 jours. La transcription de Claude Code elle-même n'est pas touchée.

Si la session a lancé du travail en fond (sous-agents, tâches en arrière-plan, réveils programmés), Repos demande d'abord : ce qu'elle a lancé s'arrête avec elle.

Interrompre garde aussi tes messages en attente : ils restent au-dessus du champ, et partent quand tu cliques **Envoyer** ou que tu écris de nouveau. Pareil après un tour raté (une panne d'API, par exemple).

## Écrire pendant que l'agent travaille

- **Envoyer** (Entrée): Claude lit ton message à sa prochaine étape et continue. Il reste au-dessus du champ jusque-là, et tu peux le retirer.
- **Couper et envoyer**, à côté des messages en attente: le tour s'arrête et ils partent tout de suite. ⌘⇧Entrée (Ctrl+Maj+Entrée ailleurs) le fait directement depuis le champ.

Un agent qui ne sait pas lire un message en route (Codex, Gemini…) reçoit le message à la fin du tour.

Dans un champ vide, la flèche haut reprend tes derniers messages, et la flèche bas revient.

## Répondre à une demande

- **Refuser et dire pourquoi** envoie ta raison à l'agent avec le refus.
- **Toujours dans cette session** tient aussi après un repos ou un redémarrage. La liste est dans le menu ⋯ de la session, **Toujours autorisé**: la corbeille retire une règle.

## Reprendre une conversation

Sous le champ d'une nouvelle session, **Reprendre** liste les conversations du dossier, ou de tous tes dossiers avec **Partout**. Celles de Claude Code et de Codex lancées dans un terminal y sont aussi.

## Quand Snowkite s'arrête

Une session coupée en plein travail, par un arrêt, une mise à jour ou un plantage, reprend toute seule au lancement suivant. Son agent est prévenu et vérifie où il en était avant de refaire une action. Un run d'automate garde ce qu'il lui reste de son plafond.

Elle attend plutôt ton message, en erreur dans la liste, si la coupure date de plus de 24 h, si elle a déjà été reprise 3 fois sans finir un tour, ou si tu as éteint **Réglages > Sessions > Reprendre le travail coupé**.

## La limite de sessions actives

**Réglages > Sessions > Sessions en vie** dit combien de sessions peuvent être en vie à la fois : de 3 à 40, `12` par défaut. Chaque processus `claude` vivant compte, y compris une session en `wait` qui attend seulement ton prochain message. Le changement s'applique tout de suite, sans redémarrage. Baisser le nombre n'arrête aucune session : les nouvelles attendent, ou sont refusées, jusqu'à ce qu'assez d'entre elles soient finies.

Quand la variable `OFFICE_MAX_LIVE` est fixée, c'est elle qui décide : la page montre son nombre et ne peut pas le changer.

**2 places sont gardées pour les sessions que tu ouvres.** Les runs d'automate et les agents de pipeline ne démarrent que s'il resterait 2 places libres après eux : à `12`, ils s'en partagent 10. Tes sessions peuvent prendre toutes les places.

Compte environ 500 Mo de mémoire par session en vie avec ses processus annexes, et plusieurs fois plus pendant qu'elle compile. La page prévient quand le nombre choisi prendrait plus de la moitié de la mémoire de l'ordinateur.

Quand une nouvelle session a besoin d'un processus et que la limite est atteinte, Snowkite libère la session vivante qui attend depuis le plus longtemps. Il ne libère jamais une session qui travaille, qui te demande quelque chose, ou qui garde son processus (voir plus bas). S'il n'y en a aucune à libérer, la nouvelle session ne démarre pas et un message dit d'en arrêter une.

Un run d'automate ou un agent de pipeline, que personne n'est là pour relancer, attend plutôt son tour : le panneau Automates montre le run « en attente d'une place (10/10) », le salon du pipeline dit quel agent attend, et **Réglages > Sessions** nomme tous ceux qui attendent. Un run ou un agent endormi qui reçoit un message de son pipeline, ou des nouvelles d'une pull request, attend de même avant de se réveiller : le message est gardé et envoyé à ce moment-là. Il démarre dès qu'une place se libère (une session qui finit son tour et peut être libérée, une session mise au repos, un run qui se termine), les plus anciens d'abord. Au bout de `OFFICE_SEAT_WAIT_MINUTES` (par défaut `120`), il échoue et une notification en donne la raison.

Une session libérée garde sa place et sa conversation. Son prochain message lance un nouveau processus.

## La libération après inactivité

Une session en `wait` libère son processus au bout de `OFFICE_IDLE_MINUTES` (par défaut `30`). Elle reprend au prochain message. Si elle a un réveil programmé, le délai court à partir de ce réveil.

## Ce qui garde un processus en vie

Une session n'est pas libérée, ni par l'inactivité ni pour faire de la place, tant que l'un de ces cas est vrai :

- un sous-agent tourne encore ;
- une tâche en arrière-plan tourne encore ;
- Remote Control est activé ;
- un réveil programmé est en attente : un réveil de `/loop` (entre 1 minute et 1 heure) ou une tâche cron récurrente créée par Claude (gardée 7 jours).

Ces sessions comptent dans la limite tant qu'elles tournent. Avec **Réglages > Claude Code > Remote Control** activé, les nouvelles sessions démarrent sans Remote Control quand il resterait moins de 2 places libres. Leur bouton l'active quand même.

## Plusieurs sessions ouvertes

**Réglages > Apparence > Disposition** choisit entre **Fenêtres** (par défaut), côte à côte, et **Onglets**. Sur un écran étroit, une seule session s'affiche à la fois.

En onglets :

- Un clic dans la liste ouvre un onglet provisoire, en italique : le prochain prend sa place. Un double-clic, un message ou une réponse le garde.
- Fermer un onglet n'arrête pas sa session. L'horloge de la barre rouvre les derniers fermés.
- Les onglets suivent les sections de la liste. Un clic sur le nom d'une section la replie. Ceux qui n'ont pas la place sont derrière **+N**.
- Le clic droit déplace un onglet, l'envoie dans une autre fenêtre ou en ferme plusieurs. On peut aussi le glisser, même celui d'une page comme Pipelines, à poser entre deux sessions. Ctrl/Cmd+clic l'ouvre dans une nouvelle fenêtre.
- Au clavier : les flèches vont d'un onglet à l'autre, Entrée ouvre, Suppr ferme (fn+⌫ sur un Mac).

Le même endroit des réglages peut fermer les onglets calmes au bout d'un jour ou d'une semaine : ceux d'une session au repos, qui n'attend rien de toi et n'a pas de message non envoyé.

**Réglages > Général > Enchaîner les réponses** ouvre la session suivante qui t'attend dès que tu as répondu, sauf si tu es en train d'écrire.

## Le terminal

**Réglages > Général > Terminal** choisit où s'ouvre le terminal d'une session (Ctrl/Cmd+Alt+T, la palette, le bouton terminal de la session) :

- **Dans une fenêtre** (par défaut) : une fenêtre de terminal de ton ordinateur, comme avant.
- **Dans Snowkite** : un tiroir en bas de la fenêtre de la session.

Sous Windows, la ligne **Shell** (cmd, PowerShell, Git Bash) vaut pour les deux.

Dans le tiroir, chaque onglet est un vrai shell dans le dossier de la session (son worktree pour une session isolée). Une session a 8 onglets au plus. Les shells continuent de tourner quand tu masques le tiroir ou recharges la page, et la sortie récente revient. Ils s'arrêtent quand tu fermes leur onglet ou oublies la session. Le shell reçoit ton environnement, sans les variables de connexion propres à Claude.

Les touches tapées dans le terminal vont au shell (Échap, Ctrl+K…), sauf Ctrl/Cmd+Alt+T.

Les blocs de code shell des réponses de Claude ont un bouton **Exécuter** à côté de Copier. Un clic colle la commande dans le terminal intégré de la session sans l'exécuter ; Maj+clic l'exécute. Il passe toujours par le terminal intégré, quel que soit le réglage. Copier reste, pour une autre machine. Sur un shell qui exécuterait les lignes collées une à une (cmd), un bloc de plusieurs lignes est collé en une seule.

## Apps du Mac

Sur un Mac avec macOS 15 ou plus récent, une session sur Claude peut se servir des apps de ton Mac : en ouvrir une, voir sa fenêtre, y cliquer, taper et faire défiler. Tout se passe en arrière-plan : la fenêtre de l'app quitte ton écran le temps que l'agent s'en serve, puis revient à sa place, ta souris et ton clavier restent à toi, et tu suis l'agent dans l'onglet. C'est éteint par défaut.

### L'activer

Ouvre l'onglet **Apps du Mac** de la session et clique sur **Activer pour cette session**. L'onglet est proposé aux sessions que tu as ouvertes toi-même, sur Claude, dans un dossier approuvé : pas aux runs d'un déclencheur ou d'un pipeline, ni à une session lancée par un autre agent. L'agent reçoit les outils à ton message suivant, sur la même conversation. Une session avec un sous-agent, une tâche en arrière-plan ou Remote Control les reçoit une fois que c'est fini.

La première fois, l'onglet montre ce qui manque :

1. **Le pilote.** Clique sur **Installer** pour télécharger [Cua Driver](https://github.com/trycua/cua) (licence MIT, 14 Mo) depuis GitHub, dans `~/.open-space/computer`. Snowkite vérifie le programme avant de le lancer.
2. **Enregistrement de l'écran**, pour que l'agent voie les fenêtres.
3. **Accessibilité**, pour qu'il y clique et y tape. De macOS 27.0 à 27.2, elle s'appelle **Device Control and Data Access**. Depuis macOS 27.3, ouvre **System & App Protection Override** dans Confidentialité et sécurité, clique sur **+**, ajoute Snowkite (ou ton terminal), puis **Override System Protections** : pas **Choose Apps**, avec lequel il ne clique pas de façon fiable.

macOS donne ces deux autorisations au programme qui fait tourner Snowkite : l'app, ou le terminal où tu as lancé `npm start`. **Elles valent pour tout ce programme, pas seulement pour le pilote** : celle d'un terminal pour tous les programmes qui y sont lancés, celle de Snowkite pour toutes les sessions, qui pourraient s'en servir par une commande, sans les cartes ci-dessous et même apps du Mac désactivées. Seules les autorisations de commande de Claude Code les retiennent alors. Reprends-les quand tu ne te sers plus des apps du Mac (voir plus bas). Si une étape reste ouverte après avoir coché, redémarre Snowkite (en quittant d'abord le terminal, s'il tourne depuis un terminal).

### Ce qu'il demande

- La première fois que l'agent veut une app, une carte demande : **Pour cette session**, **Toujours** ou **Refuser**. **Toujours** vaut pour toutes les sessions où tu actives les apps du Mac, jusqu'à ce que tu le retires dans **Réglages > Navigateur et apps > Apps du Mac**. Le Finder, les navigateurs web (tes comptes y sont ouverts) et les apps ci-dessous ne le proposent jamais. La réponse se donne sur l'ordinateur. Autoriser une app vaut pour tout ce qu'elle permet, dans toutes ses fenêtres et tous ses onglets.
- Ceux-ci redemandent à chaque action : les gestionnaires de mots de passe, Trousseaux d'accès et Mots de passe, Réglages Système, les terminaux, les éditeurs de code et agents de code (VS Code, Cursor, Xcode, JetBrains…), les outils d'automatisation (Éditeur de script, Automator, Raccourcis, Raycast, Alfred…), et Snowkite lui-même (de même pour une fenêtre qui montre une page de Snowkite, et pour tout navigateur web tant qu'une y est ouverte). La carte dit alors ce qu'il s'apprête à faire : le texte entier, la touche, ou le point du clic sur l'image. « Autoriser une fois » vaut pour ça et rien d'autre. « Toujours pour cette session » laisse l'agent regarder, cliquer et taper dans cette app sans redemander, jusqu'à ce que la session s'arrête ; ce choix n'existe ni pour les mots de passe ni pour Snowkite.
- La carte nomme l'app que macOS ouvre vraiment. Quand plusieurs apps de ton Mac portent le même identifiant, elle les nomme toutes : l'accord vaut pour chacune.
- En mode plan, l'agent ne peut que regarder.

### Ce qu'il ne fait jamais

- Agir dans une fenêtre de sécurité de macOS (demande de mot de passe ou d'autorisation) ou dans Spotlight.
- Taper, presser une touche ou prendre une image quand la fenêtre contient un champ de mot de passe.
- Presser un raccourci qui quitte l'app, comme Cmd+Tab, Cmd+Espace, Cmd+H, Cmd+Q ou une capture d'écran.
- Agir hors de la fenêtre de l'app qu'il a ouverte, dans la barre de menus ou sur le Dock.
- Regarder tout l'écran : une image montre la fenêtre de cette app.

Un texte que tu as copié peut être collé par l'agent dans une app acceptée, et il le voit alors : ne laisse pas un mot de passe dans le presse-papiers.

Ce que l'agent voit fait partie de sa conversation avec Claude, comme un fichier qu'il lit. Ne lui montre pas ce que tu n'y enverrais pas.

### Comment l'arrêter

- **Stop**, dans l'onglet ou dans la barre en haut de la fenêtre, arrête tout de suite : le pilote est coupé, les apps du Mac sont désactivées pour la session et son tour est interrompu. Un téléphone lié peut aussi l'utiliser, mais ne peut ni activer les apps du Mac, ni répondre à une carte.
- **Va dans l'app dont il se sert** (par le Dock) : sa fenêtre revient sur ton écran. Tant que tu y agis, il attend, et reprend tout seul 2 secondes après ta dernière action. Dans les autres apps, vous travaillez chacun de votre côté.
- Une app que l'agent démarre peut passer devant un court instant, le temps de s'ouvrir. Certaines le font exprès : Snowkite les remet derrière.
- **Désactiver**, en haut de l'onglet, éteint les apps du Mac pour la session. La mise au repos, la fermeture et un redémarrage de Snowkite aussi. Les apps acceptées pour la session sont redemandées la fois suivante.

Une seule session à la fois se sert des apps du Mac. Les autres attendent leur tour.

### Reprendre les autorisations

Dans **Réglages Système > Confidentialité et sécurité**, décoche Snowkite (ou ton terminal) sous **Enregistrement de l'écran** et sous **Accessibilité**. Pour retirer le pilote, supprime `~/.open-space/computer`.

### Pas encore pris en charge

Windows et Linux, macOS antérieur à 15, les autres agents que Claude, la barre de menus, le Dock et le glisser-déposer.

## Les runs des automates

Une session lancée par un déclencheur se ferme toute seule : 5 secondes après son appel à `finish_run`, ou au bout d'une heure laissée seule en `wait`. Un nouveau tour annule cette fermeture. Voir [Automates](automations.fr.md).
