# Les bots Discord et Slack

[English](discord-slack.md) · [Sommaire du guide](README.fr.md)

Un bot à toi te prévient et te laisse répondre depuis Discord ou Slack, comme [celui de Telegram](telegram.fr.md): mêmes messages, mêmes boutons, même agent. Snowkite se connecte vers l'extérieur, sans adresse publique, et seulement une fois un bot ajouté.

## Relier Discord

1. Sur [discord.com/developers/applications](https://discord.com/developers/applications), clique sur **New Application** et donne-lui un nom.
2. Page **Bot**, clique sur **Reset Token** et copie le token. Aucun droit spécial (« Privileged Intents ») à activer.
3. Dans Snowkite, ouvre **Réglages > Automates et connexions**, choisis **Discord** et colle le token.
4. Clique sur **Ajouter à un serveur** et choisis un serveur à toi. S'il t'en faut un, crée-le dans Discord, pour toi seul.
5. Clique sur **Ouvrir la conversation**, puis envoie au bot le code affiché, en message privé.

## Relier Slack

1. Dans Snowkite, ouvre **Réglages > Automates et connexions**, choisis **Slack**, puis **Créer l'app dans Slack**. Le formulaire est prérempli: choisis ton espace et clique sur **Create**. Un admin de l'espace peut devoir accepter.
2. Page **Install App**, installe l'app et copie la clé `xoxb-…`.
3. Page **Basic Information**, partie **App-Level Tokens**, crée une clé avec le droit `connections:write` et copie-la (`xapp-…`).
4. Colle les deux clés dans Snowkite, ouvre la conversation avec l'app et envoie-lui le code affiché.

Seule la conversation qui envoie le code pilote le bot. Le code vaut 15 minutes. Les clés restent sur cet ordinateur et ne sont jamais réaffichées.

## Ce qui change par rapport à Telegram

| | Discord | Slack |
|---|---|---|
| Écrire à une session | Réponds au message du bot | Réponds dans le fil du message |
| Commandes | `/sessions`, `/run`… | `/snowkite sessions`, `/snowkite run`… |
| Fichiers envoyés par une session | 10 Mo au plus | 50 Mo au plus |
| Donner une clé | Un bouton ouvre un formulaire | Un bouton ouvre un formulaire |

Ne donne jamais une clé dans un message: un bot Discord ou Slack ne peut pas effacer le tien.

## Les problèmes

- **Token refusé**: sur Discord, refais **Reset Token** et colle le nouveau. Sur Slack, vérifie les deux clés et le droit `connections:write`.
- **Discord ne laisse pas écrire au bot**: tu dois partager un serveur avec lui, et y accepter les messages privés.
- **Aucune réponse du service**: la liaison reprend toute seule.

Supprimer le bot dans Snowkite arrête les messages. Le bot ou l'app reste chez Discord ou Slack: supprime-le là-bas aussi.
