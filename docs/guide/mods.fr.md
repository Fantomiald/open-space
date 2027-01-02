# Les mods et les dashboards

[English](mods.md) · [Sommaire du guide](README.fr.md)

Un mod est une petite fenêtre flottante de Snowkite, écrite par un de tes agents : tes coûts Claude de la semaine, un minuteur pomodoro, les sessions qui t'attendent. Un dashboard range plusieurs mods sur une grille.

Dans l'app, un mod est dessiné par la vue web de ton système. Sous Linux il faut WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`) et X11 : sur un bureau Wayland avec XWayland, Snowkite dessine sa fenêtre par X11 pour montrer les mods. S'il en manque un, le panneau du mod dit lequel, et le reste de l'app marche. Sous Windows il faut le composant WebView2.

## Créer un mod

1. Clique sur le bouton **Mods**.
2. Sous **Nouveau mod**, décris le mod que tu veux, puis **Créer**.
3. Un agent l'écrit dans une session. Pendant qu'il travaille, la fenêtre affiche « En fabrication… » et **Voir la session** ouvre cette session. La fenêtre se remplit dès que l'agent a fini.

Tu peux aussi en demander un dans n'importe quelle session Claude Code, avec tes mots (« fais-moi un mod qui montre mes pull requests ouvertes »). L'agent le crée avec `create_mod`, par le [serveur MCP](mcp.fr.md) : il est dans le panneau des mods, et l'agent dit ce qu'il montre et où le trouver.

## Reprendre un mod de Claude Code

Claude Code a ses propres mods : des plugins qui dessinent un volet dans le terminal. Ils ne sont pas listés dans le panneau des mods, et Snowkite ne dessine pas leurs volets. Demande à une session d'en faire un mod de Snowkite : elle écrit un nouveau mod au même contenu, et garde l'ancien dossier tant que tu ne dis pas le contraire. Une page ne fait pas tout ce que fait un plugin : les hooks sur les appels d'outils ou les prompts, les thèmes, la ligne d'état et les notifications restent dans Claude Code.

## Gérer un mod

Dans le panneau des mods, chaque mod a :

- **Modifier** : rouvre la session qui l'écrit, pour demander un changement.
- **Réglages** : son nom, sa description, son icône, son rafraîchissement tout seul, et ses variables d'environnement.
- **Supprimer** : met son dossier à la corbeille, après **Confirmer**.

La fenêtre d'un mod a un bouton ↻. Il recharge la page, ou, quand le mod est lié à un déclencheur, relance ce déclencheur puis recharge. Le rafraîchissement tout seul (jamais, ou toutes les 1, 5, 15, 30 ou 60 minutes) ne fait que recharger, et seulement tant que la fenêtre est ouverte et dépliée.

Quand un fichier du dossier `data/` d'un mod change alors que sa fenêtre est fermée, Snowkite affiche un « ! » sur le bouton Mods.

## Les variables

La page d'un mod peut avoir besoin d'une clé ou d'un réglage, une clé d'API par exemple. Tu les remplis dans les **Réglages** du mod, sous **Variables d'environnement**. Snowkite les garde dans son coffre de clés avec la portée « ce mod » (sans coffre, dans `mods-env.json` sous `OFFICE_DIR`), hors du dossier du mod : l'agent qui écrit le mod n'en voit jamais la valeur, et seule la page du mod les reçoit.

## Un mod qui modifie un fichier

Un mod peut porter un vrai formulaire sur un fichier hors de son dossier, un fichier de réglages par exemple. Son `mod.json` nomme chaque fichier, un par un (10 au plus). Demande-le à l'agent qui écrit le mod.

La première fois, la fenêtre du mod montre, à la place de la page, le vrai chemin de chaque fichier (liens suivis) avec ce que le mod en dit. Rien n'est lu ni écrit avant ta réponse :

- **Autoriser** : le mod peut lire et modifier ces fichiers, sans redemander. Un fichier qu'un autre programme lit peut changer ce que fait ce programme. La page du mod peut aussi appeler des adresses web : ce qu'elle lit peut donc quitter ton ordinateur.
- **Pas maintenant** : la page s'affiche sans accès aux fichiers.

Pour autoriser plus tard ou retirer ton accord, ouvre les **Réglages** du mod, sous **Fichiers**. La question revient quand un chemin change, ou quand un lien mène ailleurs. Un fichier qui a changé depuis que la page l'a lu n'est pas écrasé.

Un mod ne peut jamais ouvrir le dossier de Snowkite (les autres mods compris), ce qui est dans `.ssh`, `.gnupg`, `.aws`, `.git`, `.claude`, `.codex`, `LaunchAgents` ou `LaunchDaemons`, les fichiers `.env`, `.claude.json`, `.mcp.json`, `snowkite.json`, `.gitconfig`, les fichiers de démarrage du shell, `git`, `systemd`, `autostart`, `fish`, `environment.d` et `powershell` sous `~/.config`, `~/.local/share/systemd`, les fichiers exécutables ni les dossiers. Aucune liste ne peut nommer tous les fichiers sensibles : lis le chemin avant d'autoriser.

## Un mod qui lance un déclencheur

Un mod peut nommer un de tes déclencheurs. Sa page demande alors à le lancer, et Snowkite te le demande à chaque fois (« Lancer … ? ») avant de le faire.

## Un mod qui lance un pipeline

Un mod peut aussi nommer un de tes pipelines. Sa page demande à le lancer sur une tâche, un ticket par exemple : Snowkite te montre la tâche et te demande de confirmer. Le mod suit ensuite les étapes du run en direct.

## Les dashboards

Un dashboard est une grille de tes mods. Crée-en un avec **Nouveau dashboard**, puis **Ajouter un mod**. Glisse un mod par son titre pour le déplacer, tire son coin pour le redimensionner. **Retirer** enlève un mod du dashboard. Supprimer un dashboard garde ses mods.

## Où vivent les mods

Chaque mod est un dossier sous `OFFICE_DIR/mods`, avec un `mod.json` et un `index.html`. Snowkite sert les pages sur un port à elles (`OFFICE_MODS_PORT`, voir [Réglages](settings.fr.md)), chaque mod à sa propre adresse `<id>.localhost`.

## Écrire un mod à la main

Les règles que suit un agent pour écrire un mod sont dans [`public/mod-kit/GUIDE.md`](../../public/mod-kit/GUIDE.md). Snowkite copie ce fichier en `CLAUDE.md` du dossier des mods : chaque session qui écrit un mod le lit.
