# Les variables d'environnement

[English](settings.md) · [Sommaire du guide](README.fr.md)

Snowkite lit ces variables une fois, au démarrage du serveur (`server/common/src/base/config.rs`). Changes-en une, puis relance Snowkite.

| Variable | Par défaut | Effet |
|---|---|---|
| `PORT` | `4848` | Le port du serveur. |
| `OFFICE_HOOKS_PORT` | `PORT` + 1 | Un port qui ne répond qu'aux webhooks, à placer derrière un tunnel. Voir [Automates](automations.fr.md). |
| `OFFICE_MODS_PORT` | `PORT` + 2 | Le port où sont servies les pages des mods, chacune sous `<mod>.localhost`. Voir [Mods](mods.fr.md). |
| `OFFICE_ROOTS` | les dossiers choisis dans la page | Les dossiers où les sessions peuvent travailler, séparés par `:` sous macOS et Linux, `;` sous Windows. `~` est développé, et un dossier qui n'existe pas est écarté. Une fois fixés, la page ne peut plus les changer. |
| `OFFICE_DIR` | `~/.open-space` | Où Snowkite garde ses données : les sessions et leurs journaux, et les fichiers que les autres pages placent sous `OFFICE_DIR`. |
| `OFFICE_MAX_LIVE` | `12` | Le nombre maximal de processus `claude` en vie en même temps. Fixée, elle passe avant **Réglages > Sessions > Sessions en vie**. Voir [Sessions](sessions.fr.md). |
| `OFFICE_SEAT_WAIT_MINUTES` | `120` | Combien de minutes un run d'automate ou un agent de pipeline attend une place quand elles sont toutes prises, avant d'échouer. |
| `OFFICE_IDLE_MINUTES` | `30` | Après ce nombre de minutes, une session en attente libère son processus. |
| `OFFICE_ENV_PASSTHROUGH` | aucune | Des noms de variables d'environnement en plus, passés à `claude`, séparés par des virgules (par exemple `GH_TOKEN,AWS_PROFILE`). Un nom qui n'est pas un nom de variable valable, ou qui commence par `ANTHROPIC_`, est ignoré. |

Les variables numériques (`PORT`, `OFFICE_HOOKS_PORT`, `OFFICE_MODS_PORT`, `OFFICE_MAX_LIVE`, `OFFICE_SEAT_WAIT_MINUTES`, `OFFICE_IDLE_MINUTES`) doivent être des nombres entiers positifs. Toute autre valeur fait prendre la valeur par défaut, ou pour `OFFICE_MAX_LIVE` le nombre de la page Réglages.

## Garder l'ordinateur éveillé

**Réglages > Général > Garder l'ordinateur éveillé** empêche la veille tant qu'une session travaille. Sur un Mac, **Même capot fermé** le fait aussi quand tu fermes l'écran, sauf sur batterie sous 20 %. macOS réserve ce droit à l'administrateur : il te demande ton mot de passe une fois, et Snowkite écrit `/etc/sudoers.d/snowkite-lid`, qui n'autorise que les commandes `pmset` de ce réglage et son propre retrait. Éteindre le réglage supprime ce fichier. La veille revient dès que plus rien ne travaille, ou si Snowkite s'arrête. Un Mac qui travaille capot fermé chauffe : pas dans un sac.

## Les sessions en vie

Sans `OFFICE_MAX_LIVE`, la limite se choisit dans **Réglages > Sessions > Sessions en vie** : de 3 à 40, `12` par défaut, appliquée sans redémarrage. La baisser n'arrête aucune session. La variable, quand elle est fixée, passe avant et n'a pas de maximum. 2 places sont gardées pour les sessions que tu ouvres. Une session en vie prend environ 500 Mo de mémoire (une estimation). Voir [La limite de sessions actives](sessions.fr.md#la-limite-de-sessions-actives).

## Le coffre de clés

L'app de bureau passe deux variables au serveur qu'elle lance : `OPEN_SPACE_VAULT` (le chemin de `keys-vault.json` dans le dossier propre à l'app) et `OPEN_SPACE_VAULT_STORAGE` (`keychain`, `windows` ou `linux`). Les deux sont vides sans coffre (pas d'app de bureau, ou Linux sans trousseau). Ne les règle pas toi-même. Voir [Secrets](secrets.fr.md).

L'app fait aussi sceller par le système le secret de Snowkite lui-même, celui qui laisse entrer un navigateur de cet ordinateur: il est dans `secret.sealed` sous `OFFICE_DIR`, et plus en clair dans `secret`. Sans l'app (`npm start`) ou sans trousseau, il reste dans le fichier `secret`, lisible par ton compte seulement. Un serveur lancé sans l'app à côté d'un secret scellé en utilise un à lui: en passant de l'un à l'autre, un navigateur de cet ordinateur rouvre le lien affiché. Les téléphones et ordinateurs reliés le restent. Si le trousseau refuse d'ouvrir le secret, rien n'est remplacé: Snowkite démarre avec un secret temporaire, le dit dans **Réglages › Logs**, et retrouve le vrai dès que le trousseau s'ouvre.

## Le navigateur des agents

`OFFICE_CHROME` (lue dans `server/drivers/src/browser/`, pas dans `server/common/src/base/config.rs`) est le chemin du navigateur Chromium que Snowkite lance pour les agents. Quand elle est fixée et que le fichier n'existe pas, aucun navigateur n'est trouvé. Sans elle, Snowkite prend le premier installé parmi Google Chrome, Chromium, Microsoft Edge et Brave.
