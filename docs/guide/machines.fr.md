# Des sessions sur un autre ordinateur

[English](machines.md) · [Sommaire du guide](README.fr.md)

Lance des sessions sur un deuxième ordinateur (un VPS, un Mac mini, le PC du bureau) et suis-les depuis ton Snowkite. Elles continuent quand ton ordinateur dort ou est éteint.

Deux mots servent ici :

- **ton ordinateur** : là où tu regardes Snowkite.
- **la machine** : l'autre ordinateur. Elle fait tourner son propre Snowkite, sans avoir besoin d'écran.

Les deux se parlent par [Tailscale](https://tailscale.com), un réseau privé entre tes appareils : aucun port à ouvrir sur ta box ou ton pare-feu. Les clés et les comptes restent sur chaque ordinateur, rien n'est copié.

> Lier donne à ton ordinateur un terminal sur la machine et ses fichiers, autant qu'une session SSH : Snowkite ne lui montre pas les clés et les comptes de la machine, mais ce terminal permet d'aller les lire. Ne lie que tes propres ordinateurs. La machine n'a rien de ton ordinateur : aucun accès, aucune clé, aucune session.

## Ce qu'il te faut

- Une machine sous Linux ou macOS. Les commandes Linux ci-dessous sont pour Debian et Ubuntu.
- Snowkite sur ton ordinateur.
- Tailscale sur les deux, connecté au même compte Tailscale.
- Un compte pour l'agent que la machine fera tourner : ici [Claude Code](https://code.claude.com/docs).

Choisis ton cas : [Linux](#une-machine-linux), [un Mac avec l'app](#un-mac-avec-lapp) ou [un Mac sans l'app](#un-mac-sans-lapp). Ensuite, [lie les deux](#lier-les-deux).

## Une machine Linux

Connecte-toi en SSH, **directement avec l'utilisateur qui fera tourner Snowkite** : pas en `root`, ni à travers `su` ou `sudo -u`, sinon les commandes `systemctl --user` plus bas ne trouveront pas ta session.

### Tu n'as que `root` ?

Un serveur neuf arrive souvent avec `root` seul. Connecté en `root`, crée l'utilisateur :

```bash
apt-get update && apt-get install -y sudo
adduser snowkite
usermod -aG sudo snowkite
install -d -m 700 -o snowkite -g snowkite /home/snowkite/.ssh
install -m 600 -o snowkite -g snowkite /root/.ssh/authorized_keys /home/snowkite/.ssh/authorized_keys
```

`adduser` demande un mot de passe, que `sudo` te redemandera : appuie sur Entrée à ses autres questions, puis `y`. Les deux dernières lignes te laissent entrer avec la clé SSH que tu utilises pour `root` : saute-les si tu te connectes avec un mot de passe. Tape ensuite `exit` et reconnecte-toi avec `ssh snowkite@<adresse du serveur>`. Si la connexion coupe en route, `passwd snowkite` redéfinit le mot de passe.

### 1. Git

```bash
sudo apt-get update
sudo apt-get install -y git curl
```

Sur une autre distribution, installe les mêmes avec son gestionnaire de paquets. Snowkite ne demande pas Node.js ici : vois [ce qui le demande encore](server.fr.md#ce-qui-demande-encore-nodejs) si tu veux Codex ou un navigateur dans les sessions.

### 2. Claude Code

```bash
curl -fsSL https://claude.ai/install.sh | bash
```

Ferme la connexion SSH et rouvre-la, pour que la commande `claude` soit trouvée. Puis connecte-toi à ton compte :

```bash
claude auth login
```

Elle affiche une adresse. Ouvre-la dans le navigateur de ton ordinateur, connecte-toi, et colle dans le terminal le code qu'on te donne. `claude auth status` dit si c'est bon.

### 3. Tes projets

Les sessions de la machine travaillent sur les fichiers de la machine. Mets tes dépôts dans `~/projects`, et dis à git qui tu es :

```bash
git config --global user.name "Ton Nom"
git config --global user.email "toi@example.com"
mkdir -p ~/projects
git clone https://github.com/toi/ton-projet.git ~/projects/ton-projet
```

Git doit y marcher sans rien te demander : `git pull` ne doit pas s'arrêter sur un mot de passe ni sur la phrase secrète d'une clé, car le service plus bas n'a personne pour la taper. Prends une clé sans phrase secrète (une clé de déploiement avec peu de droits est un bon choix) ou un « credential helper ».

### 4. Tailscale

```bash
curl -fsSL https://tailscale.com/install.sh | sh
sudo tailscale up
sudo tailscale set --operator=$USER
```

`tailscale up` affiche une adresse pour te connecter. La dernière commande permet à ton utilisateur de publier l'adresse de Snowkite sans `sudo`.

Ensuite, dans la console d'administration de Tailscale :

1. Dans [DNS](https://login.tailscale.com/admin/dns), active MagicDNS, puis **HTTPS Certificates**. Les noms de tes machines apparaissent alors dans les journaux publics de certificats.
2. Dans [Machines](https://login.tailscale.com/admin/machines), ouvre le menu de la machine et choisis **Disable key expiry**, sinon elle sortira de ton réseau au bout de quelques mois.

### 5. Snowkite

Fais [Installer](server.fr.md#installer), avec le même utilisateur.

### 6. Le garder en marche

Fais [Le laisser tourner sous Linux](server.fr.md#le-laisser-tourner-sous-linux). Les sessions travaillent dans `~/projects` : il n'y a pas d'écran pour choisir d'autres dossiers, donc change `OFFICE_ROOTS` dans le service pour le faire.

Maintenant, [lie les deux](#lier-les-deux).

## Un Mac avec l'app

1. Installe Snowkite sur ce Mac, installe Claude Code et connecte-toi, installe Tailscale et connecte-toi.
2. Dans **Réglages › Dossiers et notes**, choisis les dossiers où les sessions peuvent travailler.
3. Dans **Réglages › Appareils**, active Tailscale (**Accès à distance**). Fais ce qu'il demande jusqu'à ce qu'il dise **Prêt**.
4. Ajoute Snowkite dans **Réglages Système › Général › Ouverture**, pour qu'il s'ouvre après un redémarrage. Pour qu'il revienne après une coupure de courant sans personne devant, le Mac doit aussi ouvrir sa session tout seul.
5. Garde le Mac éveillé : dans **Réglages Système › Énergie** (ou **Batterie**, sous **Options**), empêche-le de dormir quand l'écran est éteint.

Fermer la fenêtre de Snowkite laisse les sessions tourner. Quitter l'app les arrête, et la machine reste hors ligne jusqu'à ce que tu la rouvres.

Pour le lier, utilise là-bas **Réglages › Appareils › Lier un appareil › Donner accès à cet ordinateur** au lieu des commandes ci-dessous : il affiche une adresse à coller sur ton ordinateur, puis les mêmes 6 chiffres à comparer, et tu choisis **Oui, autoriser**.

## Un Mac sans l'app

Pour un Mac que tu n'atteins qu'en SSH. Il te faut Git (`xcode-select --install`), Claude Code connecté à ton compte, et Tailscale connecté avec les certificats HTTPS activés (voir [l'étape 4](#4-tailscale) pour la console d'administration ; sur un Mac, `--operator` ne sert pas).

Fais [Installer](server.fr.md#installer), puis [Le laisser tourner sur un Mac](server.fr.md#le-laisser-tourner-sur-un-mac). Ensuite, [lie les deux](#lier-les-deux).

## Lier les deux

Sur une machine sans écran, `snowkite-server machine` fait ce que fait **Réglages › Appareils**. Snowkite doit y tourner. Dans une session SSH sur la machine :

```bash
~/snowkite/current/snowkite-server machine on
```

La commande répond dans la langue de ta session SSH (sa variable `LANG`) : en français si elle est française, en anglais sinon. Elle dit `Accès à distance prêt : https://<machine>.<ton-réseau>.ts.net`, ou en anglais `Remote access is ready: …`. S'il manque quelque chose, elle dit quoi et comment le corriger : fais-le, et relance-la. Puis :

```bash
~/snowkite/current/snowkite-server machine link
```

Elle affiche une adresse, valable 2 minutes et une seule fois.

Dans un clone du code, `npm run machine -- on` fait la même chose que `snowkite-server machine on`. Un `PORT` ou un `OFFICE_DIR` fixé dans le service doit être donné à la commande aussi.

1. Sur ton ordinateur, ouvre **Réglages › Appareils › Lier un appareil › Piloter un autre ordinateur**, colle l'adresse et choisis **Continuer**.
2. Les deux côtés affichent 6 chiffres. Vérifie qu'ils sont identiques.
3. Dans la session SSH, à la question `Le lier ? o/N` (`Link it? y/N` en anglais), réponds `o` ou `y`.

La machine s'affiche **En ligne** dans les Réglages. Tu peux l'y renommer. Une seule machine peut être liée pour l'instant.

Garde l'adresse pour toi tant qu'elle est valable : celui qui s'en sert en premier demande à être lié, et seul ton oui le laisse entrer.

## S'en servir

Dans une nouvelle session, un choix à côté du dossier propose **Cet ordinateur** ou la machine. Sur la machine, les dossiers, dossiers récents, conversations, branches, modèles, modes et agents proposés sont ceux de la machine.

La machine a sa propre [limite de sessions actives](sessions.fr.md#la-limite-de-sessions-actives), 12 par défaut, et celles que tu lances depuis ton ordinateur y comptent. Elle se règle sur la machine : **Réglages > Sessions > Sessions en vie** là où l'app est installée, sinon `OFFICE_MAX_LIVE` ([Les variables d'environnement](settings.fr.md)).

Ses sessions sont dans ta liste avec un badge. Le fil, le terminal, le panneau Git (commit, push et pull requests, avec le GitHub de la machine), les fichiers, les branches et le navigateur des agents marchent comme d'habitude, sur la machine : les fichiers que tu joins y sont envoyés. Le navigateur demande Chrome ou Chromium sur la machine (sur Debian, `sudo apt-get install -y chromium` ; sur Ubuntu, prends [Google Chrome](https://www.google.com/chrome/), son `chromium` est un snap).

**Quand la connexion coupe**, les sessions continuent là-bas. Snowkite dit que la machine est hors ligne, et ce que tu tapes reste dans le champ. Quand elle revient, le fil se rattrape, sans rien de manquant ni de doublé. Si la machine a redémarré entre-temps, ou si la coupure a duré plus de cinq minutes, et qu'un message n'y est pas arrivé à coup sûr, Snowkite le dit et remet le texte dans le champ au lieu de l'envoyer en retard ou deux fois.

**Quand ton ordinateur est éteint**, les sessions continuent aussi. Une autorisation ou une question t'attend là-bas. Les notifications partent de ton ordinateur : tu ne les reçois que tant qu'il est allumé et éveillé.

## Sur ton téléphone

Un téléphone lié à **ton ordinateur** (pas à la machine) voit les sessions de la machine dans la même liste, avec leur badge. Il peut y faire ce qu'il peut faire sur les sessions de ton ordinateur, réglé dans **Réglages › Appareils › Droits des téléphones**, et jamais plus que ce que ton ordinateur peut faire sur la machine. Ajouter une machine, ou lier un autre ordinateur au tien, se fait seulement sur l'ordinateur, même pour un téléphone avec l'accès complet.

Ses notifications nomment la machine. Elles n'ont pas de bouton **Autoriser** ni **Refuser** : ouvre l'app pour répondre. Les machines elles-mêmes se gèrent depuis ton ordinateur seulement.

## Ce qui n'y marche pas encore

| Pas depuis ton ordinateur | Pourquoi, et quoi faire |
|---|---|
| Les réglages de la machine, ses dossiers autorisés, ses connexions et ses comptes | Ils sont à la machine. Change-les là-bas. |
| Les clés enregistrées et les autres comptes | Ils restent où ils sont. Quand une session de la machine demande une clé, tu peux en coller une pour cette session seulement. |
| Les apps du Mac | Elles s'allument, s'autorisent et se voient seulement devant ce Mac. Une session où tu les as allumées là-bas peut quand même recevoir tes messages d'ici. |
| Les pipelines, automates, bots de messagerie, outils, mods, notes, coûts, journaux, mises à jour | Un ordinateur lié ne les reçoit pas. |
| La recherche dans le texte des conversations | ⌘K trouve les sessions de la machine par leur nom, la machine, les tags et le dossier. |
| Ouvrir dans un éditeur, montrer dans le Finder, Remote Control | Ça agit sur un écran devant lequel tu n'es pas. |
| Un terminal dans ton application de terminal | Une session d'une machine ouvre le terminal intégré. |
| Une page publiée en plusieurs fichiers | C'est sa copie en un seul fichier qui s'affiche. |
| Une deuxième machine, ou les machines de la machine | Une seule machine pour l'instant, et pas de chaîne de l'une à l'autre. |

## Mettre à jour

Mets à jour les deux ordinateurs. Les deux versions peuvent différer un peu ; quand elles diffèrent trop, **Réglages › Appareils** dit quel côté mettre à jour, et les sessions de la machine ne s'affichent pas tant que ce n'est pas fait.

Sur une machine sans l'app, suis [Mettre à jour](server.fr.md#mettre-à-jour). L'app Mac se met à jour toute seule. Une machine qui tourne encore depuis un clone, avec npm, se [déplace](server.fr.md#passer-dune-installation-avec-npm) une fois : `git pull` seul ne suffit pas.

## Délier

Chaque côté peut le faire, et c'est immédiat.

- **Depuis ton ordinateur** : **Réglages › Appareils**, menu « ⋯ » de la machine, **Retirer**. Ses sessions quittent ta liste et continuent là-bas. Si la machine est hors ligne, elle ne peut pas être prévenue : délie aussi ton ordinateur sur la machine.
- **Depuis la machine** : `~/snowkite/current/snowkite-server machine list` montre les ordinateurs liés, `machine revoke <nom>` en délie un. Avec un écran, **Réglages › Appareils**. Fais-le si tu perds ton ordinateur, puis change les clés et les mots de passe gardés sur la machine : délier coupe l'accès, mais n'annule pas ce qui y a été lu ou lancé avant.

`~/snowkite/current/snowkite-server machine off` ferme tout à fait l'accès à distance de la machine. Un ordinateur qui ne s'est pas connecté depuis 30 jours est délié tout seul : lie-le à nouveau.

## Quand ça ne marche pas

| Ce que tu vois | Quoi faire |
|---|---|
| La machine est **Hors ligne** | Est-elle allumée et éveillée ? `tailscale status` des deux côtés, puis l'état du service sur la machine. |
| `Snowkite ne tourne pas sur le port 4848`, ou `Snowkite is not running on port 4848` | Démarre le service et lis ce qu'il dit. |
| `Elle ne connaît plus cet ordinateur` | Il a été délié là-bas, ou après 30 jours. Retire la machine et lie-la à nouveau. |
| Les sessions disent que Claude Code est introuvable, ou pas connecté | Connecte-toi sur la machine avec l'utilisateur qui fait tourner Snowkite. Le `PATH` du service doit contenir le dossier de `claude` (`command -v claude`). |
| Aucun dossier où lancer une session | Les dossiers de `OFFICE_ROOTS` doivent exister. Crée-les et redémarre. |
