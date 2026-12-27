# Le serveur seul

[English](server.md) · [Sommaire du guide](README.fr.md)

Snowkite sans l'app de bureau : un programme, `snowkite-server`, qu'on utilise depuis un navigateur. C'est ainsi qu'il tourne sous Linux, et sur un Mac qu'on n'atteint qu'en SSH. Pas de Node.js à installer, rien à compiler.

Pour suivre ses sessions depuis un autre ordinateur, commence par [Des sessions sur un autre ordinateur](machines.fr.md), qui renvoie ici le moment venu.

## Ce qu'il te faut

- Linux (x64 ou arm64, Debian 12, Ubuntu 22.04 ou plus récent) ou macOS (12 ou plus récent).
- `git`, `curl` et `bash`. `perl` sert aussi, et Debian, Ubuntu et macOS l'ont déjà.
- Un agent, installé et connecté : [Claude Code](https://code.claude.com/docs) ou [un autre](../../README.fr.md#agents-et-modèles).

## Installer

Colle ce bloc. Il prend la dernière version pour ton système, la pose dans `~/snowkite` dans un dossier à son numéro, et fait pointer `~/snowkite/current` dessus.

```bash
version=$(curl -fsSL -o /dev/null -w '%{url_effective}' https://github.com/Fantomiald/snowkite/releases/latest | sed 's|.*/v||')
name=snowkite-server-$version-$(uname -s | sed 's/Darwin/macos/;s/Linux/linux/')-$(uname -m | sed 's/x86_64/x64/;s/aarch64/arm64/')
mkdir -p ~/snowkite && cd ~/snowkite &&
curl -fL -o "$name.tar.gz" "https://github.com/Fantomiald/snowkite/releases/download/v$version/$name.tar.gz" &&
tar -xzf "$name.tar.gz" && rm "$name.tar.gz" && ln -sfn "$name" current &&
./current/snowkite-server --version
```

Il finit par le numéro de version. Tu peux aussi prendre l'archive `snowkite-server-<version>-<linux|macos>-<x64|arm64>.tar.gz` sur la [page des versions](https://github.com/Fantomiald/snowkite/releases/latest) et la décompresser toi-même. Laisse ensemble ce qu'elle contient : le programme a besoin des fichiers à côté de lui.

L'archive Mac n'est pas signée. Téléchargée avec `curl`, elle se lance telle quelle. Téléchargée avec un navigateur, macOS la bloque : autorise-la une fois dans **Réglages Système › Confidentialité et sécurité**, ou lance `xattr -dr com.apple.quarantine` sur le dossier.

## Lancer

```bash
~/snowkite/current/snowkite-server
```

Il affiche un lien qui autorise un navigateur du même ordinateur. Ouvre-le une fois (`--open` le fait pour toi sur un ordinateur avec écran), puis choisis les dossiers où les sessions peuvent travailler, ou fixe-les avant avec `OFFICE_ROOTS`. Ctrl+C l'arrête. Les autres réglages sont des [variables d'environnement](settings.fr.md).

Il n'écoute que sur `127.0.0.1`. Depuis un autre ordinateur ou un téléphone, [lie-les](machines.fr.md#lier-les-deux).

## Le laisser tourner sous Linux

Un **service** est un programme que Linux lance tout seul et relance s'il s'arrête. Ce bloc en écrit un pour Snowkite, dans ton compte, et le démarre. Lance-le connecté avec l'utilisateur qui fera tourner Snowkite (pas à travers `su` ou `sudo -u`), et colle-le en entier :

```bash
mkdir -p ~/projects ~/.config/systemd/user
cat > ~/.config/systemd/user/snowkite.service <<EOF
[Unit]
Description=Snowkite

[Service]
WorkingDirectory=$HOME
ExecStart=$HOME/snowkite/current/snowkite-server
Environment=PATH=$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin
Environment=OFFICE_ROOTS=$HOME/projects
Restart=always
KillMode=mixed

[Install]
WantedBy=default.target
EOF
systemctl --user daemon-reload
systemctl --user enable --now snowkite
sudo loginctl enable-linger $USER
```

La dernière ligne compte : sans elle, Snowkite s'arrête quand tu fermes SSH et ne repart pas après un redémarrage.

`OFFICE_ROOTS` est la liste des dossiers où les sessions peuvent travailler, séparés par `:`. Les dossiers doivent exister.

Le service ne lit pas les réglages de ton shell (`.bashrc`). Son `PATH` doit contenir le dossier de chaque programme que Snowkite lance : ton agent (`command -v claude`), et [Node.js](#ce-qui-demande-encore-nodejs) si un script, un serveur MCP ou un agent à toi l'appelle. Une variable dont une session a besoin se met dans le fichier sur une autre ligne `Environment=`, et son nom dans `OFFICE_ENV_PASSTHROUGH`. Après avoir changé le fichier, lance `systemctl --user daemon-reload`, puis `systemctl --user restart snowkite`.

| Pour | Commande |
|---|---|
| Voir s'il tourne | `systemctl --user status snowkite` |
| Lire ce qu'il dit, avec le lien pour un navigateur | `journalctl --user -u snowkite -n 50` |
| L'arrêter | `systemctl --user stop snowkite` |
| Le relancer | `systemctl --user start snowkite` |

## Le laisser tourner sur un Mac

`launchd` le lance quand tu ouvres ta session et le relance s'il s'arrête.

```bash
mkdir -p ~/projects ~/Library/LaunchAgents
cat > ~/Library/LaunchAgents/local.snowkite.plist <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>local.snowkite</string>
  <key>ProgramArguments</key>
  <array><string>$HOME/snowkite/current/snowkite-server</string></array>
  <key>WorkingDirectory</key><string>$HOME</string>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key><string>$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
    <key>OFFICE_ROOTS</key><string>$HOME/projects</string>
  </dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>$HOME/Library/Logs/snowkite.log</string>
  <key>StandardErrorPath</key><string>$HOME/Library/Logs/snowkite.log</string>
</dict>
</plist>
EOF
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/local.snowkite.plist
```

L'utilisateur doit être connecté sur le Mac : active la connexion automatique s'il doit repartir seul après un redémarrage, et empêche-le de dormir. Sur macOS, Claude Code garde sa connexion dans le Trousseau, verrouillé dans une session SSH : connecte-toi depuis un Terminal sur le Mac lui-même, ou lance d'abord `security unlock-keychain`.

| Pour | Commande |
|---|---|
| Voir s'il tourne | `launchctl print gui/$(id -u)/local.snowkite` |
| Lire ce qu'il dit | `tail -n 50 ~/Library/Logs/snowkite.log` |
| Le redémarrer | `launchctl kill SIGTERM gui/$(id -u)/local.snowkite` |
| L'arrêter | `launchctl bootout gui/$(id -u)/local.snowkite` |
| Le relancer | `launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/local.snowkite.plist` |

## Mettre à jour

Fais-le quand aucune session ne travaille : un redémarrage arrête le tour en cours, avec les terminaux et tout ce que les sessions ont lancé. Les conversations sont gardées : écris à une session et elle reprend.

Relance le bloc [Installer](#installer), puis redémarre :

```bash
systemctl --user restart snowkite                      # Linux
launchctl kill SIGTERM gui/$(id -u)/local.snowkite     # Mac
```

Si le téléchargement échoue, `current` reste comme il était et Snowkite continue avec la version qu'il avait. Relance le bloc.

## Revenir à la version d'avant

Chaque version reste dans son dossier. Fais pointer `current` sur celle que tu veux, puis redémarre comme ci-dessus :

```bash
ls ~/snowkite
ln -sfn snowkite-server-<version>-<system> ~/snowkite/current
```

Tes sessions, réglages et clés ne sont pas dans ces dossiers mais dans `~/.open-space` (`OFFICE_DIR`), que toutes les versions lisent. Supprime les vieux dossiers quand tu n'en veux plus.

## Passer d'une installation avec npm

Pour une machine qui fait tourner Snowkite depuis un clone, dans `~/open-space`, avec Node.js. Tes sessions, réglages, ordinateurs liés et téléphones sont dans `~/.open-space`, et le nouveau serveur s'en sert là où ils sont.

**Ne fais pas de `git pull` et ne supprime pas `~/open-space`** : intact, c'est ton chemin de retour. Fais-le quand aucune session ne travaille.

1. [Installer](#installer). Snowkite tourne encore pendant ce temps.
2. Garde une copie de ton service, puis arrête-le. Il porte l'ancien nom de l'app, `atrium` :

```bash
# Linux
cp ~/.config/systemd/user/atrium.service ~/snowkite/npm.service
systemctl --user disable --now atrium

# Mac
launchctl bootout gui/$(id -u)/local.atrium
mv ~/Library/LaunchAgents/local.atrium.plist ~/snowkite/npm.plist
```

3. Écris le nouveau service avec le bloc de [Linux](#le-laisser-tourner-sous-linux) ou d'[un Mac](#le-laisser-tourner-sur-un-mac). Si ton ancien fichier avait d'autres lignes (`Environment=`, d'autres dossiers dans `OFFICE_ROOTS`, un `PORT`, un `OFFICE_DIR`), reporte-les dans le nouveau.
4. Vérifie que tes sessions sont là.

Node.js peut rester : voir [ce qui le demande encore](#ce-qui-demande-encore-nodejs). Si tu gardes Node.js d'un gestionnaire de versions et que tes scripts, serveurs MCP ou agents à toi l'appellent, ajoute son dossier au `PATH` du service.

Pour revenir, remets ta copie et redémarre :

```bash
# Linux
systemctl --user disable --now snowkite
systemctl --user enable --now atrium

# Mac
launchctl bootout gui/$(id -u)/local.snowkite
mv ~/Library/LaunchAgents/local.snowkite.plist ~/snowkite/
cp ~/snowkite/npm.plist ~/Library/LaunchAgents/local.atrium.plist
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/local.atrium.plist
```

Si tu avais déjà fait un `git pull`, remets d'abord le clone sur la version que tu avais : `git -C ~/open-space checkout v<version>`, puis `cd ~/open-space && npm ci && npm run build`.

Sans service, arrête `npm start` avec Ctrl+C et lance `~/snowkite/current/snowkite-server` à la place, avec les mêmes variables.

## Compiler depuis le code

Il te faut Git, [Rust](https://rustup.rs) 1.91 ou plus récent pour le serveur, un compilateur C et un éditeur de liens (`build-essential` sur Debian et Ubuntu, `xcode-select --install` sur un Mac), et [Node.js](https://nodejs.org/en/download) 22.18 ou plus récent, qui ne sert qu'à construire la page : ce que tu obtiens ne l'utilise pas.

```bash
git clone https://github.com/Fantomiald/snowkite.git
cd snowkite
npm ci --ignore-scripts
npm run build
```

Puis construis la même archive qu'une version publiée, pour cet ordinateur, et installe-la comme le fait le bloc [Installer](#installer). L'archive reste aussi dans `release/` :

```bash
file=$(node scripts/server.ts archive) &&
mkdir -p ~/snowkite && tar -xzf "$file" -C ~/snowkite &&
ln -sfn "$(basename "$file" .tar.gz)" ~/snowkite/current
```

Pour seulement essayer le code, `npm start` le compile et le lance ([README](../../README.fr.md#lancer-depuis-le-code)).

## Ce qui demande encore Node.js

Pas le serveur. Ceci, oui, et se sert du Node.js de l'ordinateur, avec l'app Snowkite comme avec le serveur seul. Snowkite n'en livre aucun et n'en télécharge aucun.

| Quoi | Pourquoi | Sans Node.js |
|---|---|---|
| Codex | Son adaptateur est un script pour Node.js 18 ou plus récent. La commande `codex` est nécessaire aussi. | Codex reste dans la liste et dit qu'il lui faut Node.js. |
| Le navigateur d'une session | Il passe par le [serveur MCP de Playwright](https://github.com/microsoft/playwright-mcp), lancé avec `npx` : ton Node.js (20 ou plus récent) doit le fournir. Chrome ou Chromium est nécessaire aussi. | La session n'a pas de navigateur pour son agent, et son onglet Navigateur dit pourquoi. |
| Le simulateur iOS (Mac avec puce Apple et Xcode) | [serve-sim](https://github.com/EvanBacon/serve-sim), qui montre un appareil et le touche, est un paquet pour Node.js 20 ou plus récent. L'app et l'archive de ces Mac le contiennent. | L'appareil ne s'affiche pas, et Snowkite dit pourquoi. Le reste marche. |
| La dictée, le micro d’un champ de message | Son moteur, [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), est un paquet pour Node.js 18 ou plus récent. L'app et l'archive le contiennent. Le modèle est téléchargé au clic sur **Installer**. | Le téléchargement du modèle n'est pas proposé, ce que tu dictes n'est pas écrit, et le journal du serveur dit pourquoi. Le reste marche. |
| Un script à toi (d'un déclencheur ou d'une étape de pipeline) qui appelle `node` ou `npm` | C'est ta commande. | Il échoue, avec le message du shell. |

De même pour un serveur MCP ou un agent à toi lancé avec `node` ou `npx`. Claude Code, installé avec son propre installeur, n'en demande pas.

Pour ce que Snowkite lance lui-même (Codex, le navigateur, le simulateur iOS, la dictée), Node.js est cherché dans le `PATH` avec lequel Snowkite a été lancé (celui du service, si tu en as un ; l'app Snowkite sur Mac prend le `PATH` de ton shell de connexion), dans `/opt/homebrew/bin` et `/usr/local/bin`, puis parmi les versions installées par nvm, fnm, Volta, asdf et mise. Tu viens de l'installer ? **Vérifier à nouveau** relance la recherche. Tes scripts, serveurs MCP et agents à toi ne trouvent `node` et `npx` que dans ce `PATH`. Le Node.js des paquets de Debian et d'Ubuntu peut être trop vieux pour le navigateur ; [NodeSource](https://github.com/nodesource/distributions) en a des récents.
