# Les bots Telegram

[English](telegram.md) · [Sommaire du guide](README.fr.md)

Un bot Telegram que tu crées te prévient quand une session a besoin de toi, avec des boutons pour répondre, quand elle a fini, et t'envoie ses fichiers. Tu peux aussi lui écrire normalement. Snowkite ne contacte Telegram qu'une fois un bot ajouté. Pour Discord et Slack, voir [Les bots Discord et Slack](discord-slack.fr.md).

## Ajouter un bot

1. Dans Telegram, ouvre @BotFather et envoie `/newbot`. Il te demande un nom, puis un identifiant qui finit par `bot`.
2. Copie le token qu'il te donne (une longue suite comme `123456789:AAH…`).
3. Dans Snowkite, ouvre **Réglages > Automates et connexions**, clique sur **Telegram** (ou **Ajouter un bot**) et colle le token.

Le token reste sur cet ordinateur, dans `messengers.json` sous `OFFICE_DIR`, lisible par ton compte seulement. Il n'est jamais réaffiché. Tu peux ajouter 10 bots au plus.

## Relier ton téléphone

Snowkite ne relie un bot qu'à une conversation : ta conversation privée avec lui. Les groupes et les canaux ne peuvent pas être reliés, car n'importe lequel de leurs membres pourrait lire tes sessions et répondre à leurs permissions.

Un nouveau bot n'est relié à aucune conversation. Scanne le code QR avec ton téléphone et appuie sur **Démarrer**. Sans le code QR, envoie au bot le message affiché dans Snowkite : `/start <code>`, avec un code à usage unique de 6 chiffres. Seule la conversation qui envoie ce code pilote le bot. Toutes les autres sont ignorées. Un groupe ou un canal qui essaie de se relier reçoit un court refus, et le code qu'il a montré est remplacé.

Si tu avais relié un groupe avec une version précédente, Snowkite le délie : il ne reçoit plus ni message ni bouton, rien de ce qui y est envoyé ou touché n'est pris en compte, et le bot apparaît comme non relié dans Snowkite. Relie ta conversation privée avec le nouveau code. Une conversation privée déjà reliée continue de marcher.

**Relier un autre téléphone** crée un nouveau code. **Envoyer un test** vérifie que le bot t'écrit.

## Ce que le bot te dit

Snowkite regarde les sessions toutes les 2 secondes et prévient chaque bot relié pour les sessions qu'il suit :

- une permission, avec les boutons **Autoriser**, **Refuser** et **Toujours** ;
- une question, avec un bouton par option. Tu peux aussi répondre au message avec ta propre réponse ;
- une demande de clés : un simple avis. Les clés se donnent dans Snowkite, jamais dans Telegram ;
- les fichiers qu'une session envoie ;
- une session qui s'arrête sur une erreur ;
- une session qui finit son tour, avec ses derniers mots. Pas un run qui s'est fini par `finish_run` avec `quiet` : il n'a rien pour toi.

Rien n'est coupé. Un texte trop long pour un message Telegram arrive en plusieurs, numérotés 1/3, 2/3, 3/3, environ un par seconde. Une permission montre tout, tel quel : la commande entière, ou les lignes que change l'écriture ou la modification d'un fichier. Ses boutons sont sous le dernier message, envoyé seulement une fois les autres arrivés. Si l'un d'eux n'arrive pas, il n'y a pas d'**Autoriser** : réponds dans Snowkite. Un texte qui prendrait plus de 8 messages arrive en fichier, avec les boutons dans le message en dessous. Quand l'agent ne donne pas la modification qu'il demande, le bot le dit et ne propose que **Refuser**.

Un lien qu'une session écrit `[libellé](https://…)` s'affiche comme son libellé, qu'on touche pour l'ouvrir.

Quand tu réponds dans Snowkite, les boutons disparaissent de Telegram.

Un bot suit :

- les runs des déclencheurs qui le nomment (**Prévenir sur** dans le déclencheur). Il dit quand ils ont fini si le déclencheur a **Prévenir à la fin** activé ;
- les sessions qu'il a lancées, et celles à qui tu as répondu ou dont tu as répondu à la question depuis le chat, sauf si Remote Control est activé pour elles (l'app Claude les montre déjà). Il dit quand elles ont fini, même si leur déclencheur a **Prévenir à la fin** désactivé ;
- toutes les sessions, quand **Toutes les sessions** est activé dans les réglages du bot ;
- une session choisie avec `/follow`, et pas une retirée avec `/unfollow`.

Un agent d'un pipeline, son lead compris, n'attend jamais sans que tu le saches. Quand il attend une permission, une réponse ou une clé, chaque conversation reliée reçoit le même message que pour une session suivie, même si aucune règle ci-dessus ne le couvre, et rien d'autre de cet agent : ni la fin de ses tours, ni ses fichiers. `/unfollow <nom>` le fait taire. Comme plus haut, un bot laisse de côté celui à qui tu as écrit, ou dont tu as répondu à la question, quand Remote Control est activé pour lui. Un pipeline sur un ordinateur lié n'est pas compris : ce sont les bots de cet ordinateur qui t'en préviennent.

## Écrire à une session

Réponds à un des messages du bot pour écrire à sa session. Les fichiers joints partent avec, 20 Mo au plus chacun. Le bot te donne ensuite la réponse suivante de la session à la fin de son tour, sauf si Remote Control est activé pour elle.

## Les commandes

| Commande | Ce qu'elle fait |
|---|---|
| `/sessions` | Qui fait quoi : nom, état, dossier, déclencheur, `RC` quand Remote Control est activé. |
| `/run <déclencheur> [texte]` | Lance un déclencheur. Le texte, s'il y en a un, est passé comme le corps d'un webhook. Un déclencheur cron part même si son run précédent travaille encore. |
| `/new <dossier> <tâche>` | Lance une session dans un de tes dossiers, avec Remote Control. |
| `/stop <nom>` | Interrompt ce que fait une session. Elle reste ouverte. |
| `/remote <nom>` | Active Remote Control pour une session. |
| `/follow <nom>` | Te prévient pour une session. |
| `/unfollow <nom>` | Arrête de te prévenir pour une session. |
| `/reset` | Oublie la conversation avec l'agent. |
| `/help` | Liste les commandes. |

Sans nom, `/run`, `/new`, `/stop` et les autres listent ce que tu peux choisir.

## En langage normal

Tout le reste va à un petit agent : un `claude -p` à lui, Haiku par défaut. Tu changes son modèle dans les réglages du bot (**Modèle de l'agent**), ou en le lui demandant dans le chat (« passe sur opus ») : il prend haiku, sonnet ou opus dès ton message suivant, et garde la conversation. Ses seuls outils sont ceux du serveur MCP de Snowkite. Il peut lister les sessions, leur écrire, les arrêter, les mettre au repos, activer Remote Control, lancer des sessions et des déclencheurs, et t'envoyer des fichiers. Il ne répond jamais à une permission ni à une question : tu le fais avec les boutons. Il garde sa conversation d'un message à l'autre, jusqu'à `/reset`.

## Les problèmes

Le bot affiche un problème dans Snowkite quand :

- Telegram refuse le token : recopie-le depuis @BotFather (`/mybots`, puis API Token) et utilise **Nouveau token** ;
- un autre programme lit déjà le même bot : arrête-le, ou crée un bot rien que pour Snowkite ;
- Telegram ne répond pas : ça reprend tout seul.

Supprimer le bot dans Snowkite arrête les messages. Le bot reste sur Telegram : supprime-le avec @BotFather.
