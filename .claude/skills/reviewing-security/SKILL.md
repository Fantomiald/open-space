---
name: reviewing-security
description: À utiliser avant d'ouvrir ou de merger une PR d'Atrium qui touche à un message client, un outil MCP, un réglage, un mode de permission, un agent (ACP, workers), un dossier ou un worktree, un fichier de OFFICE_DIR, ou un texte relayé (fil, relais, push, Telegram). Relit la PR comme un attaquant : qui peut appeler quoi, ce qui lance du code, ce qui lit des clés.
---

# Revue de sécurité d'Atrium

Atrium lance du code sur l'ordinateur de quelqu'un, avec ses comptes. Une faille ici donne un shell, ou les clés de tous ses bots. Lis d'abord les règles de `CLAUDE.md` (sécurité, confiance des dossiers, réseau) : cette revue vérifie qu'une PR les tient.

Relis le diff entier de la branche (`git diff origin/main...HEAD`), pas seulement les fichiers cités dans la description. Pour chaque point, ouvre le code : ne conclus jamais d'un nom de fonction.

## 1. Qui peut appeler quoi

Pour tout nouveau message client (`shared/protocol.ts`), outil MCP (`server/mcp.ts`), paramètre d'un outil existant ou réglage (`Preferences`), remplis ce tableau dans ta revue :

| Appelant | Où c'est décidé | Le peut-il ? |
|---|---|---|
| La page de l'ordinateur (cookie maître) | `server/security.ts` | |
| Un appareil lié, accès limité | liste blanche de `server/device-scope.ts` | |
| Un appareil lié, accès complet | `devicePermissions.full` | |
| Une session, par MCP (appelant `session`) | `audienceOf`, `for:` de l'outil | |
| Un bot (appelant `messenger`) | idem | |
| Un programme externe (`mcp-key`) | idem | |

Un paramètre qui lance du code ou décide comment il tourne est réservé à la page et au programme externe : agent ou `provider`, `permissionMode`, `allowedTools`, ligne de commande, dossier, navigateur, `mayStart`. Une session et un bot n'y touchent jamais, et une session créée par une session ne dépasse pas le mode de celle qui l'a créée. Cherche le même paramètre sur les outils voisins : une protection posée sur `create_trigger` doit l'être aussi sur `create_session`.

## 2. Modes et autorisations

- Jamais `bypassPermissions` ni `dontAsk`. Pour un agent tiers (ACP), aucun mode qui saute les questions : refuse par le nom (yolo, bypass, full-access, dangerously…) et par l'effet. Une config qui laisse tout passer (`* allow`) vaut un yolo.
- Ne crois jamais un texte produit par l'agent pour décider d'une autorisation : un titre d'appel, un nom de fichier ou un `rawInput` ne prouvent pas qu'un appel est un outil MCP. Juge une action sur son type (edit, delete, move, execute) et sur la liste des serveurs vraiment remis à la session.
- Le mode plan refuse toute écriture et toute commande, quel que soit le nom de l'appel. Changer de mode pendant un tour doit avoir un effet tout de suite, pas au tour suivant.

## 3. Dossiers et confiance

- Tout chemin qui vient du client ou d'un agent passe par `server/paths.ts` (realpath, racines).
- Tout dossier qui fait tourner du code (hooks, `.mcp.json`, la config d'un agent comme `opencode.json`) attend l'accord de l'utilisateur (`server/trust.ts`). Un worktree, une branche ou une session déplacée repassent par ce contrôle : une branche apporte sa propre config.

## 4. Fichiers de clés et secrets

- Les fichiers secrets de `OFFICE_DIR` sont listés à un seul endroit (`HIDDEN_FILES`, `server/index.ts`). Un nouveau fichier secret y va, sinon il va dans le coffre.
- La comparaison d'un chemin normalise `~`, `$HOME`, la casse et les liens. Une lecture que l'agent fait sans demander d'autorisation est un risque. Si la PR l'accepte, `docs/ARCHITECTURE.md` le dit, avec la liste exacte des fichiers concernés.
- Aucun secret dans `settings.json` : les sessions peuvent le lire. Aucun secret dans un message d'erreur ou dans la fin de stderr montrée aux appareils.

## 5. Textes relayés

Un texte produit par un agent et réinjecté ailleurs (relais entre agents, notification push, Telegram, résumé) ne doit pas pouvoir imiter un autre locuteur, comme une ligne « Utilisateur : … ». Cite ou indente ce qu'il contient.

## 6. Réseau

Le serveur ne fait aucun appel sortant hors des exceptions de `CLAUDE.md`. Un nouveau `fetch` ou une nouvelle dépendance réseau est une faille tant que `CLAUDE.md` ne l'ajoute pas.

## 7. La preuve

Chaque protection ajoutée ou touchée a un test. Prouve qu'il peut échouer :

1. Casse la protection.
2. Lance le test : il doit passer au rouge.
3. Restaure, puis relance.

Un test qui reste vert sans la protection ne prouve rien. Une CI verte n'est pas une revue.

## Ce que tu rends

Une liste triée par gravité (critique, haute, moyenne, basse). Pour chaque point, donne :

- `fichier:ligne` ;
- l'appelant concerné ;
- un scénario concret, de l'entrée au dégât ;
- l'extrait de code qui le prouve ;
- le correctif ;
- le test qui manque.

Sépare ce que tu as vérifié de ce qui est plausible. Pour une zone saine, une ligne suffit.
