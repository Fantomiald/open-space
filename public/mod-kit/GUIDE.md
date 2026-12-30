# Mods de Snowkite : règles pour l'agent qui en écrit un

Snowkite copie ce fichier en `CLAUDE.md` du dossier des mods à chaque lancement : ne le modifie pas ici, il serait écrasé.

Un mod est une petite page que Snowkite affiche en carte dans un dashboard, ou dans sa propre fenêtre. Tu travailles dans **son dossier** (celui où ta session a démarré, sous ce dossier-ci). Snowkite l'affiche dans un cadre isolé et le recharge tout seul dès que tu enregistres un fichier.

## Ce que contient le dossier

- `mod.json` : `name` (court, 2 ou 3 mots, sans « mod »), `description` (une ligne, ce qu'on y voit), `icon` (un parmi `puzzle chart bars coins timer list bell calendar star heart bolt globe note terminal trophy shield message hourglass pull-request branch merge commit code bug test robot workflow webhook server database cloud cpu package rocket plug key lock wrench activity gauge trend pie target table layers board dashboard search eye alert inbox mail send tasks ticket flag pin tag bookmark clock alarm folder file book link briefcase building user users bulb brain sparkles palette image camera video music headphones mic game phone monitor card wallet receipt cart store gift home sun moon fire leaf paw coffee food fitness school car plane map compass`), au besoin `logo` (montré à la place de l'icône : le nom d'un service, comme `github`, `slack` ou `stripe`, ou une image PNG du dossier, 96 px, comme `icons/acme.png`), `width` et `height` en pixels (la taille d'ouverture, sans la barre de titre ; 240 à 1280 et 120 à 900 ; la fenêtre prend ensuite la hauteur de son contenu et ne la dépasse jamais, même redimensionnée ; laisse donc le contenu à sa hauteur naturelle, sans `height: 100%` ni `100vh` sur la page ; dans un dashboard, l'utilisateur choisit la taille de la carte, et les graphiques remplissent la hauteur libre, voir « Graphiques »), `draft`, et au besoin :
  - `refresh` : tous les combien la fenêtre rafraîchit le mod, en secondes, parmi `0` (jamais), `60`, `300`, `900`, `1800`, `3600`, `21600`. Choisis-le selon la donnée (des ventes : `900` ; un minuteur : `0`). L'utilisateur le change dans les réglages du mod.
  - `env` : les variables dont la page a besoin (une clé d'API, un identifiant), par exemple `[{ "name": "STRIPE_KEY", "label": "Clé secrète Stripe, dans Développeurs > Clés API" }]`. Le `label` dit à l'utilisateur ce que c'est et où la trouver. Il remplit les valeurs dans les réglages du mod (l'engrenage) ; tu ne les vois jamais.
  - `files` : des fichiers **hors du dossier du mod** que la page lit et modifie, après l'accord de l'utilisateur (voir « Un fichier hors du dossier »). Seulement si l'utilisateur le demande.
  - `trigger` : l'identifiant d'un déclencheur Snowkite que la page peut lancer (un bouton « Lancer… » qui démarre une session), par exemple `"f0bbff1129e1da16"`. L'identifiant est dans la liste des déclencheurs (outil `list_triggers`). Seulement si l'utilisateur le demande.
  - `pipeline` : l'identifiant d'un pipeline Snowkite (outil `list_pipelines`) que la page peut lancer sur une tâche et suivre en direct (`OpenSpace.launchPipeline`, `OpenSpace.watch('pipeline')`). Seulement si l'utilisateur le demande.

  L'utilisateur peut aussi changer `name`, `description`, `icon` et `logo` dans les réglages : relis `mod.json` avant de le réécrire, et garde ce qu'il y a mis.
- `index.html` : la page. Elle part du modèle déjà là ; garde ses deux lignes `kit.css` et `kit.js`.
- `data/` (facultatif) : les fichiers de données que tu écris ou qu'un script met à jour. Quand un fichier de `data/` change alors que la fenêtre est fermée, Snowkite le signale : un point sur l'onglet Dashboards et sur la carte du mod, « nouveau » dans la fenêtre Mods.

## Le déroulé

1. Lis la demande, puis ce fichier en entier.
2. Remplis `mod.json` (nom, description, icône, taille qui convient au contenu). Laisse `draft: true` pendant que tu travailles : la fenêtre affiche « en fabrication ».
3. Écris `index.html` avec les composants ci-dessous. Une donnée externe (une API) : deux façons.
   - **Depuis la page**, si l'API accepte les appels d'un navigateur (CORS ouvert ; la page a son origine à elle, `http://<id>.localhost:<port>`) : déclare la clé dans `env` de `mod.json`, lis-la avec `await OpenSpace.env()` et appelle l'API en `https`. Branche le rechargement avec `OpenSpace.onRefresh`. Sans clé remplie, affiche un `<os-empty>` qui dit d'ouvrir les réglages du mod (l'engrenage de sa fenêtre) pour la donner.
   - **Par un script**, si l'API refuse les navigateurs : demande la clé avec `os-secret ask NOM --why "…"`, écris un petit script qui dépose les données dans `data/`, et dis à l'utilisateur comment il tourne (un déclencheur Snowkite, par exemple).
   Dans les deux cas, jamais de clé dans un fichier du dossier.
   Un contenu d'un autre site (une vidéo YouTube, une playlist Spotify, une carte) : son lecteur intégré, dans une `<iframe>` en `https` (l'adresse « embed » que le site donne pour l'intégrer ailleurs). Un site qui refuse d'être intégré (`X-Frame-Options`, `frame-ancestors`) reste vide dans une iframe, et sa connexion aussi : propose plutôt un lien qui l'ouvre dans le navigateur.
4. Teste : ouvre la page dans ton navigateur à **quatre largeurs**, 260, 420, 900 et 1300 px (`browser_resize`), vérifie qu'aucun texte ne déborde, qu'aucune barre de défilement horizontale n'apparaît, que les états chargement, vide et erreur s'affichent. L'adresse de la page est dans le fichier `.address` du dossier (sans cookie : elle marche dans ton navigateur). Hors de Snowkite, la page prend le style sombre par défaut et ne reçoit pas les données d'`OpenSpace.watch` : teste la mise en page avec des données d'exemple, puis retire-les.
5. Passe `draft` à `false`. Le mod apparaît dans la fenêtre de l'utilisateur.
6. Dis à l'utilisateur en deux ou trois phrases ce que le mod montre, d'où viennent ses données et où le trouver : le bouton Mods, à son nom. Ses « Réglages » ont « Modifier avec un agent » pour demander un changement, ainsi que son nom, son rafraîchissement et ses clés.

Pour modifier un mod plus tard, la même règle : l'utilisateur te le demande dans la session ouverte sur ce dossier.

## Reprendre un mod de Claude Code

Un mod de Claude Code est un plugin qui dessine un volet dans le terminal. Son panneau n'est pas dans la fenêtre Mods de Snowkite : quand l'utilisateur veut le garder ici, réécris-le en mod de Snowkite.

Lis d'abord son `hooks/register.tsx` et son `.claude-plugin/plugin.json`. Puis :

| Dans le mod de Claude Code | Dans le mod de Snowkite |
|---|---|
| Le dessin du volet | `index.html`, avec le kit |
| `Button`, `Input` | `.os-button`, `.os-input` |
| `$.state`, `$.store` | `OpenSpace.store` |
| `$.clock` | `refresh` dans `mod.json` et `OpenSpace.onRefresh` |
| `$.fs` | Un fichier nommé dans `files` de `mod.json`, avec `OpenSpace.files` (voir « Un fichier hors du dossier ») |
| `$.process` | Pas d'équivalent dans une page : un script écrit `data/`, un déclencheur le lance |
| Sa commande slash | Le bouton Mods |

Les hooks sur les appels d'outils ou les prompts, les thèmes, la ligne d'état et les notifications ne se reprennent pas : dis lesquels, et laisse-les où ils sont.

Ne modifie et ne supprime jamais l'ancien dossier tant que l'utilisateur n'a pas vu le nouveau mod et ne l'a pas demandé.

## Les règles qui ne se discutent pas

- **Rien que le kit pour le style** : pas de couleur, de police, de taille ni de rayon en dur, tout vient des variables (la liste est dans « Variables »). Jamais de blanc ni de noir transparent (`rgb(255 255 255 / x)`) : illisible en thème clair, prends `--tint-1` à `--tint-4`. Snowkite remplace ces variables par celles du thème de l'utilisateur (sombre, clair ou à lui) : ton mod change de thème avec lui.
- **Pas de fond** : la page est transparente, la surface est celle de la carte. Pas de `background` sur `body`, et jamais une carte dans une carte : un groupe, c'est un `<os-section>` ou un filet, pas un cadre. `<os-card>` est réservé à des objets de même nature posés côte à côte (des offres, des tickets, des réponses), à plat sur la surface du mod. Un mod est une seule fenêtre : deux zones se séparent par un filet (`<os-split>`), jamais par un vide qui ferait croire à deux fenêtres.
- **Sobre** : pas de barre de couleur sur le bord gauche d'un bloc, pas de dégradé décoratif, pas de libellé en capitales, pas d'emoji. La couleur est réservée aux états (`tone`), aux séries des graphiques et aux petites pastilles (`os-tile`, `os-avatar`, `os-tag`), l'accent à une seule action principale.
- **Trois graisses** : 400, 500, 600 (`--weight-regular`, `--weight-medium`, `--weight-semibold`). Rien entre, rien au-dessus.
- **Pas de titre en haut** : le nom est déjà dans la barre de la fenêtre.
- **Compact** : un mod se lit d'un coup d'œil. Trois ou quatre chiffres clés au plus, un graphique, une liste courte. Rien qui défile de côté.
- **Toutes les largeurs** : de 240 à 1300 px, le kit s'adapte (il mesure le mod, pas l'écran). N'impose pas de largeur fixe. Étroit, tout est l'un sous l'autre ; large, rien ne s'étire : les sections passent côte à côte (`os-grid`), les cartes sur plusieurs colonnes (`os-cards`), le détail à droite de la liste (`os-split`). Pour un réglage à toi, `@container mod (max-width: 22rem)`, jamais `@media`.
- **De vraies images** : une liste d'apps, de personnes ou d'entreprises se lit par ses icônes. Mets les images dans le dossier du mod (`icons/`, 96 px) et montre-les avec `os-avatar` ; sans image, il dessine l'initiale.
- **Les textes longs** : un nom de branche ou un montant peut être très long. Les composants du kit coupent avec « … » et montrent tout au survol. Dans ta propre mise en page : `min-width: 0` sur l'enfant d'un flex, `minmax(0, 1fr)` dans une grille, puis `overflow: hidden; white-space: nowrap; text-overflow: ellipsis`.
- **Les trois états** : chargement (`<os-loading>`), vide (`<os-empty>`), erreur (`<os-error>`). Jamais une page blanche ni un « undefined ».
- **Le squelette fait partie du mod** : écris-le en même temps que la page, à la forme exacte de ce qui va s'afficher (les mêmes colonnes, les mêmes cartes, le détail à droite), pour que rien ne bouge quand les données arrivent. Jamais quelques barres grises sur toute la largeur. `<os-loading shape="…">` donne les formes courantes ; mets-en un de chaque côté d'un `os-split`. Il s'affiche dès l'ouverture, seulement tant qu'il n'y a rien : un rafraîchissement garde ce qui est à l'écran, et une réouverture reprend `OpenSpace.last`.
- **Une liste d'objets à suivre** (tickets, pull requests, erreurs, commandes) prend la forme des mods livrés avec Snowkite : `os-split`, à gauche un `os-board` par état ou une liste, à droite le détail de l'élément choisi et son action. Pas une grille de petites listes ni un `os-head` qui répète les nombres des colonnes.
- **Pas de bibliothèque externe** quand le kit suffit. Si une vraie raison l'impose, une seule, depuis un CDN en `https`, version figée.
- **Pas de secret dans le dossier** : les clés passent par `env` et `OpenSpace.env()`. Pas d'appel à Snowkite autre que ceux du kit : la page est servie à part, sans cookie ni accès au serveur de Snowkite, c'est voulu.
- **Les textes dans la langue de l'utilisateur**, courts, sans emoji.
- Formate nombres, sommes, dates et durées avec `OpenSpace.format` (il suit la langue de Snowkite).

## Le kit

Une page de mod commence toujours ainsi (c'est le modèle) :

```html
<!doctype html>
<meta charset="utf-8">
<link rel="stylesheet" href="/mod-kit/kit.css">
<script src="/mod-kit/kit.js"></script>
```

Tous les composants, avec des données d'exemple, sont dans la galerie : `/mod-kit/gallery.html` à la même adresse que ta page (remplace `/mods/…` par `/mod-kit/gallery.html`). Regarde-la avant d'écrire.

### Les composants prêts à l'emploi

| Besoin | Composant |
|---|---|
| Ce qu'il faut savoir d'abord, et son action | `os-head` |
| Titre d'un bloc, blocs côte à côte | `os-section`, `os-grid`, `os-row` |
| Objets à traiter un par un | `os-cards` + `os-card` |
| Étapes, kanban | `os-board` + `os-column` + `os-card` |
| Une liste et le détail d'un élément | `os-split` + `os-detail` |
| Un run, ses étapes | `os-steps`, `os-history` |
| Nom et valeur | `os-facts` |
| Icône, pastille, image, mot coloré | `os-icon`, `os-tile`, `os-avatar`, `os-tag`, `os-state` |
| Chiffres clés | `os-stats` + `os-stat`, `os-spark` |
| Part d'un total | `os-meter`, `os-ring` |
| Évolution, comparaison | `os-line`, `os-bars`, `os-rows`, `os-legend` |
| Lignes, tableau | `os-list`, `os-table` |
| État, étiquette, fraîcheur | `os-badge`, `os-updated`, `.os-note` |
| Choix, action, saisie | `os-tabs`, `.os-button`, `.os-input`, `.os-select` |
| Chargement, vide, erreur | `os-loading`, `os-empty`, `os-error` |

Prends-les avant d'écrire du HTML à toi : ils ont déjà la forme des pages de Snowkite, les thèmes, les textes longs et les états vides.

Les composants sont des balises `os-*`. Les données passent en attribut JSON (`data='[…]'`) ou par la propriété du même nom en JavaScript (`el.data = […]`), ce qui redessine. Tous se redessinent quand la fenêtre change de taille.

### Mise en page

- `<os-head tone="warn" title="Décembre en baisse" text="3 choses à faire"><button class="os-button">Attaquer le plan</button></os-head>` : la première ligne du mod quand il a un verdict. Une phrase qui dit quoi savoir, jamais les chiffres affichés juste dessous.
- `<os-grid>…</os-grid>` : des sections entières côte à côte dès que le mod est large (deux colonnes vers 650 px, trois vers 1000). `os-row` reste pour de petits blocs.
- `<os-cards>` contenant des `<os-card>` : autant de colonnes que la largeur le permet. Dans une carte, dans cet ordre et selon le besoin : `<header>` (avatar, nom, date ; le dernier élément va à droite), `<h3>` (le titre), `<p>`, un champ, `<footer>` (les actions, sous un filet). `href` ouvre une page, `action` fait partir l'événement `open` au clic, `selected` la marque.
- `<os-board>` contenant des `<os-column title="En cours" tone="warn" progress="0.4">` et leurs `<os-card>` : un kanban sur fond pointillé. Quand les colonnes deviendraient trop fines (moins de 144 px), une seule à la fois sous des onglets. N'affiche pas une étape toujours vide. `progress` (0 à 1) dessine le petit disque ; `count` si toutes les cartes ne sont pas affichées ; `empty` pour une colonne vide.
- `<os-split back="Tous les tickets"><div>la liste</div><os-detail></os-detail></os-split>` : la liste à gauche, l'élément choisi à droite. Remplis le détail avec `detail.show(…éléments)` et marque le choix avec `split.setAttribute('open', '')`. Sous 704 px, le détail prend la place de la liste avec un bouton de retour (événement `close`). Côte à côte, chaque côté défile seul : mets `os-split` seul dans le mod, rien au-dessus, et n'ajoute pas de zone qui défile dedans. Montre toujours un élément au départ pour ne pas laisser un panneau vide, sans poser `open`.
- `<os-clamp lines="5"><p>…</p></os-clamp>` : un texte long (description, avis) coupé après quelques lignes, avec « Voir plus » s'il en reste. À prendre dès qu'un texte peut cacher ce qui le suit. `open` le déplie, l'événement `toggle` dit s'il est ouvert.
- `.os-actions` : une rangée de boutons ; `.os-push` envoie un élément à droite.
- `<os-section title="Par app" action="30 jours">…</os-section>` : un titre discret au-dessus d'un bloc ; dans un `<os-detail>`, il ressort et un filet sépare les blocs.
- `.os-heading` : l'en-tête d'un `<os-detail>`. Sur la première ligne d'où vient l'élément et, à droite, un bouton icône vers l'outil (`external-link`, avec `title` et `aria-label`) ; dessous le `<h2>`, puis son état.
- `<os-row>…</os-row>` : des blocs côte à côte quand il y a la place, l'un sous l'autre sinon.

### Chiffres

- `<os-stats>` contenant des `<os-stat label="30 jours" value="1 284 $" delta="+18 %" tone="good" hint="vs mois dernier">`. `tone` : `good`, `warn`, `bad` (la couleur du delta). Un nombre trop long est coupé : `OpenSpace.format.compact` le garde lisible. `size="large"` pour un seul chiffre héros.
- `<os-spark values='[3,4,6,5,9]' tone="good">` : une mini-courbe à côté d'un chiffre.
- `<os-meter label="Quota 5 h" value="62" max="100" text="62 %" tone="warn">` : une jauge.
- `<os-ring label="Objectif" value="41" max="60" text="41">` : la même en anneau.

### Graphiques

- `<os-line series='[{"name":"SteadyMen","values":[1,2,3]}]' labels='["1 nov","2 nov","3 nov"]' unit="$" legend area>` : courbes avec axe, grille, info-bulle au survol. `area` remplit sous une courbe seule ; `legend` sous plusieurs.
- `<os-bars data='[{"label":"lun","value":12}]' unit="$">` : barres verticales avec info-bulle.
- `<os-rows data='[{"label":"Ismaël","value":6.1,"text":"6,10 $"}]' colors>` : barres horizontales classées (un nom, sa barre, son nombre). `max="100"` pour une échelle fixe, `colors` pour une couleur par ligne.
- `<os-legend>` : la légende seule, si tu la places toi-même : `<os-legend><span><span class="os-dot" style="--dot: var(--series-1)"></span><span>SteadyMen</span></span></os-legend>`.
- **Hauteur** : sans attribut `height`, `os-line` et `os-bars` partent de 150 px (110 sous 300 px de large) et grandissent pour remplir la hauteur libre de la carte, 352 px au plus ; s'il y en a plusieurs, ils se la partagent. `height="90"` fixe la hauteur : pour un petit graphique secondaire.
- `empty="…"` sur `os-line`, `os-bars`, `os-rows`, `os-list` et `os-table` : la phrase montrée quand les données sont vides. Sans elle, les graphiques et les listes disent « Rien à afficher », `os-rows` et `os-table` ne montrent rien.
- Les couleurs des séries suivent `--series-1` à `--series-8` dans l'ordre : ne les choisis pas à la main, sauf `color` pour une donnée qui a déjà sa couleur.

### Listes

- `<os-list data='[{"title":"…","text":"…","value":"…","tone":"good","href":"https://…"}]' wrap empty="Rien aujourd'hui">` : des lignes (un point de couleur si `tone`, un lien si `href`). `wrap` laisse le texte sur trois lignes.
- `<os-table columns='[{"key":"app","label":"App","wide":true},{"key":"mrr","label":"MRR","align":"right"}]' rows='[…]'>`. Une seule colonne `wide` : elle prend la place restante et passe à la ligne ; les autres restent sur une ligne, coupées si besoin. Trois colonnes au plus pour tenir à 260 px.

- `<os-facts data='[{"label":"Priorité","value":"Haute","icon":"chevrons-up","tone":"bad"}]'>` : un nom à gauche, sa valeur à droite (un texte ou un élément).
- `<os-steps data='[{"title":"Dev","text":"Code le ticket","icon":"code-xml","color":"1","state":"done","value":"24 min"}]'>` : les étapes d'un run, reliées. `state` : `done`, `now`, `next`, `failed`. `compact` ne garde que les pastilles, pour le pied d'une carte.
- `<os-history data='[{"tone":"good","title":"lundi"}]' slots="14">` : un bloc par jour ou par passage, le dernier à droite. `size="small"` dans une ligne de liste.
- Une ligne d'`os-list` prend aussi `icon` (une pastille, avec `color`) ou `avatar` (l'adresse d'une image, `""` pour l'initiale).

### Petits éléments

- `<os-icon name="play">` : une icône Lucide. Les noms disponibles sont dans la liste `LUCIDE` de `kit.js`. En JavaScript : `OpenSpace.icon('play')`. Un bouton d'icône seule : `<button class="os-button" data-icon title="…">`.
- `<os-tile icon="flask-conical" color="3" size="32">` : une icône dans son carré teinté. `color` : un `tone`, une série (`1` à `8`) ou une couleur.
- `<os-avatar name="SteadyMen" src="icons/steadymen.png" size="28">` : une image, sinon l'initiale sur une couleur qui reste la même pour ce nom.
- `<os-tag color="warn" icon="git-pull-request">2 retours</os-tag>` : un mot sur fond teinté. Un état qu'on cherche des yeux dans une liste ; `os-badge` reste pour un état discret.
- `<os-state progress="0.4" tone="warn">` : un disque qui se remplit, coché à 1.
- `<os-badge tone="good">en hausse</os-badge>` : un état, un point et son mot (`good`, `warn`, `bad`, `info`, `idle`). Sans `tone`, une étiquette neutre ou un compte.
- `<os-updated at="2026-11-10T08:00:00Z" label="RevenueCat">` (« RevenueCat · il y a 4 min », tenu à jour).
- `<os-tabs options='["Jour","Semaine","Mois"]' value="Jour">` : émet `change` avec `event.detail`.
- `<button class="os-button">` : secondaire. `data-variant` : `primary` (une seule par mod), `quiet` (sans fond), `danger`. `data-size="small"` : 24 px au lieu de 28.
- `<input class="os-input">`, `<textarea class="os-input">`, `<select class="os-select">`, `<p class="os-note">` (une note discrète).

### Variables

- Texte : `--color-text`, `--color-text-secondary`, `--color-text-muted`. Tailles : `--text-2xs` (11 px, métadonnées et axes), `--text-xs` (12, boutons et lignes secondaires), `--text-sm` (13, le texte), `--text-md` (14), `--text-lg` (16, un chiffre clé), `--text-xl` (20, le chiffre héros). Polices : `--font-ui` (Geist, déjà posée sur la page), `--font-mono`.
- Fonds et filets : `--tint-1` (4 %, fond léger), `--tint-2` (7 %, filet, sélection), `--tint-3` (11 %, survol, bord marqué), `--tint-4` (20 %, emphase), `--shade-1` à `--shade-3` (creux et ombres), `--color-border`, `--color-border-strong`, `--menu-solid` (fond opaque d'un menu). `--glass-tint` et `--glass-edge` restent pour les anciens mods.
- États : `--tone-good`, `--tone-warn`, `--tone-bad`, `--tone-info`, `--tone-idle`. Un élément avec `data-tone="good"` reçoit aussi `--tone`.
- Action : `--color-accent`, `--color-accent-text`, `--color-accent-soft`, `--color-focus`.
- Séries : `--series-1` à `--series-8`.
- Formes : `--space-1` à `--space-5` (4, 8, 12, 16, 24 px), `--radius-sm` (6, petits éléments), `--radius-md` (8, boutons, champs, tuiles), `--radius-lg` (12).

### États

- `<os-loading shape="board" columns="3" rows="3">` : le squelette de ce qui arrive. `shape` : `board`, `list`, `cards`, `detail` ou `stats` ; `rows` : combien de cartes ou de lignes. Sans `shape`, des lignes de texte qui respirent, et `block` pour un graphique.
- `<os-empty title="Pas encore de ventes" text="Elles s'afficheront ici.">`, `<os-error title="Impossible de lire les ventes" text="…">`.

### JavaScript : `window.OpenSpace`

- `OpenSpace.json('data/sales.json')` : lit un fichier du mod, à jour.
- `OpenSpace.watch(nom, (valeur) => …)` : ce que Snowkite sait, maintenant puis à chaque changement. Renvoie de quoi arrêter.
  - `sessions` : `[{ id, name, state ('starting' | 'work' | 'perm' | 'wait' | 'done' | 'closed' | 'error'), resting, folder, tags, model, turns, createdAt, stateSince, busySince, subagents, context: { used, max } | null, links }]`. `links` : les adresses du ticket et des pull requests de la session, pour la retrouver depuis un ticket ou une PR.
  - `quota` : `{ fiveHour (0 à 1), resetsAt, windows: [{ name, utilization, resetsAt }] }` ou `null`. `fiveHour` et `resetsAt` sont `null` sur un plan sans fenêtre de 5 heures (Max Ultra : seulement la semaine, dans `windows`).
  - `pipeline` : le pipeline nommé dans `mod.json`, ou `null` : `{ id, name, steps: [{ name, job }], runs: [{ id, task, at, ended, halted, steps: [{ name, state ('next' | 'now' | 'done' | 'failed'), blocked, startedAt }] }] }`, le run le plus récent d'abord. `task` est le texte donné au lancement : retrouve par lui le run d'un ticket.
  - `costs` : `{ scanning, today, total, days: [{ day, usd, turns }] (30 jours), models: [{ name, usd }], projects: [{ name, usd }] }` en dollars au prix de l'API, ou `null` au premier chargement.
- `OpenSpace.data(nom)` : la même chose une seule fois (une promesse).
- `OpenSpace.env()` : les variables que l'utilisateur a remplies dans les réglages du mod, `{ NOM: valeur }` (une promesse, relue à chaque appel ; `{}` hors de Snowkite). Une variable vide n'y est pas.
- `OpenSpace.runTrigger()` : lance le déclencheur nommé dans `trigger` de `mod.json`. Snowkite demande d'abord à l'utilisateur de confirmer ; sans `trigger`, il ne se passe rien. Ne l'appelle que sur un clic.
- `OpenSpace.launchPipeline('PROJ-1371')` : lance le pipeline nommé dans `pipeline` de `mod.json` sur cette tâche. Snowkite montre la tâche à l'utilisateur et lui demande de confirmer. Le run arrive ensuite dans `watch('pipeline')`. Ne l'appelle que sur un clic.
- `OpenSpace.draftSession('Corrige le bug du panier…')` : ouvre une nouvelle session de Snowkite avec ce texte déjà écrit dans son champ. Rien ne part : l'utilisateur choisit le dossier et envoie lui-même. 4 000 caractères au plus. Ne l'appelle que sur un clic. Pour un ticket, ajoute `{ ticket: { key: 'PROJ-3', title: 'Panier vide', url: 'https://…' } }` : la session le garde, sa branche commence par la clé et sa pull request le nomme. `{ folder: '/chemin/du/projet' }` choisit le dossier d'avance ; l'utilisateur peut en changer.
- `OpenSpace.openSession(id)` : montre une session reçue par `watch('sessions')`. Ne l'appelle que sur un clic.
- `OpenSpace.files.read(nom)`, `OpenSpace.files.write(nom, texte)` : un fichier nommé dans `files` de `mod.json` (voir « Un fichier hors du dossier »).
- `OpenSpace.watch('connection', …)`, `OpenSpace.connect()`, `OpenSpace.call(opération, arguments)` : un mod branché sur un service (voir « Un service à connecter »).
- `OpenSpace.toast('Ticket créé', { tone: 'good' })` : le même message bref que ceux de Snowkite, en haut du mod. `tone` : `good`, `bad`, `warn` ou `info` ; `action: { label: 'Réessayer', run: () => … }` ajoute un bouton. C'est là que se dit une action refusée ou ratée, pas dans une ligne rouge au milieu de la page. Ce qui empêche toute la page de s'afficher reste un `<os-error>`, et un champ à remplir se montre à sa place.
- `OpenSpace.onRefresh(() => …)` : appelé quand la fenêtre rafraîchit le mod (son bouton ↻, ou le rythme `refresh`). Sans lui, la fenêtre recharge la page entière. Recharge tes données dedans, sans effacer ce qui est affiché avant d'avoir la réponse. Renvoie une promesse (une fonction `async`) : le bouton ↻ tourne jusqu'à ce qu'elle se termine. `onRefresh` renvoie de quoi arrêter.
- `OpenSpace.store` : ce que le mod enregistre (une liste cochée, des réglages), gardé par Snowkite dans son dossier (`.store/`, à ne pas écrire toi-même) et retrouvé à la réouverture. `await OpenSpace.store.get('nom')` (null si rien), `OpenSpace.store.set('nom', valeur)` (JSON, 256 Ko au plus, nom en lettres, chiffres, `-` et `_`), `OpenSpace.store.watch('nom', (valeur) => …)` pour suivre les autres fenêtres du même mod (renvoie de quoi arrêter). Préfère-le à `localStorage` : celui-ci reste dans un seul navigateur et repart à zéro si l'adresse du mod change.
- `OpenSpace.last` : ce que la page affichait la dernière fois, pour qu'elle s'ouvre pleine et sans squelette. Dès que les données arrivent, `OpenSpace.last.set(données)` (256 Ko au plus, renvoie `false` si c'est trop gros : garde alors une version allégée). À l'ouverture, lance la lecture fraîche tout de suite et, sans l'attendre, `OpenSpace.last.get()` : `{ value, at }` ou `null`. Affiche `value` seulement si les données fraîches ne sont pas déjà là, avec `at` dans `<os-updated>` pour qu'on voie leur âge. Fais-le pour tout mod qui lit une API ou un service ; inutile pour un fichier de `data/`. Ne garde que la vue par défaut, pas le résultat d'un filtre. Snowkite l'oublie quand le compte change.
- `OpenSpace.format` : `number`, `compact` (1,3 k), `money(v, 'USD')`, `percent(0.62)`, `ago(date)`, `duration(minutes)`, `date(date)`.
- `OpenSpace.language` : la langue de Snowkite (`fr`, `en`), connue une fois `OpenSpace.ready` tenue. Pour un mod que d'autres installeront : ses textes dans les deux langues, choisis avec elle.
- `OpenSpace.h(tag, attributs, ...enfants)` : crée un élément.
- `OpenSpace.ready` : une promesse tenue une fois le thème appliqué. L'événement `os:theme` (sur `window`) part à chaque changement de thème : utile seulement si tu dessines dans un `<canvas>`, le reste suit tout seul.
- Pour des données qui changent sans Snowkite (un fichier de `data/`, une API), relis-les dans `OpenSpace.onRefresh` et donne un `refresh` à `mod.json`, plutôt qu'un `setInterval` à toi : l'utilisateur garde la main sur le rythme.

## Un service à connecter

Pour un mod qui travaille avec GitHub, GitLab, Jira, Linear ou Sentry, **ne demande jamais de jeton** : mets `"connection": "github"` (ou `gitlab`, `jira`, `linear`, `sentry`) dans `mod.json`, sans `env`. L'utilisateur choisit un de ses comptes déjà connectés dans Outils (GitHub passe par sa commande `gh`, GitLab par `glab`), Snowkite affiche ce choix à la place de ta page tant qu'il n'est pas fait, et le compte se change en haut du mod.

Tout passe alors par `await OpenSpace.call(opération, arguments)` :

- **GitHub** (lecture seule) : `me` ; `pulls` et `issues`, avec `{ role, state, repos, owners }`. `role` : `author` (par défaut), `review` (à relire, `pulls` seulement), `assigned`, `involved`, `all` (il faut alors `repos` ou `owners`). `state` : `open` (par défaut), `closed`, `merged`. `repos` : `['acme/site']` ; `owners` : `['acme']`. Une pull request : `{ number, title, url, repo, state, author, avatar, createdAt, updatedAt, labels, comments, draft, branch, base, added, removed, files, conflicts, checks, review, threads }`, `checks` valant `passed`, `failed`, `running` ou `null`, `review` valant `approved`, `changes`, `waiting` ou `null`, `threads` le nombre de commentaires de review pas encore résolus.
- **GitHub et GitLab** : `work`, sans argument, ce qui attend l'utilisateur sur tous ses dépôts : `{ items, failed }`. Un élément : `{ kind ('pull' | 'issue'), lists (parmi 'review', 'mine', 'issues'), number, title, url, host, repo, author, avatar, state ('open' | 'draft'), branch, base, added, removed, files, checks ('success' | 'failure' | 'pending' | 'none'), review ('approved' | 'changes_requested' | 'none'), conflicts, threads, comments, labels, body, createdAt, updatedAt }`. `failed` : les comptes qui n'ont pas répondu, `{ host, why }`. C'est la seule opération de GitLab.
- **Jira et Linear** : `tickets` avec `{ mine, query }`, puis avec `{ key }` : `ticket`, `moves`, `move` (`move`), `assign` (`person`), `prioritize` (`priority`), `label` (`label`, `on`), `estimate` (`points`), `comment` (`text`), `set` (`field`, `value`). `projects`, `kinds` (`project`), `needs` (`project`, `kind`, Jira seulement: les champs obligatoires) et `create` (`project`, `kind`, `title`, `text`, `set`) pour en créer. `ticket` donne `fields`, les champs propres au ticket: `{ id, name, kind, value, required, options }`. `move` et `create` prennent `set`, `{ 'nom du champ': valeur }`, à remplir d'abord.
- **Sentry** : `setup`, puis avec `{ organization }` : `issues`, `issue`, `notes`, `members`, `change`, `note`.

- `<os-connect>` : l'écran qui propose de se connecter. Il se cache seul une fois connecté. Pose son attribut `refused` quand le service refuse la clé.
- `OpenSpace.watch('connection', ({ connected, problem }) => …)` : rappelé à chaque changement, une clé redonnée comprise. Charge tes données quand `connected` est vrai.
- `OpenSpace.connect()` : ouvre la fenêtre de Snowkite qui connecte. Ne l'appelle que sur un clic.
- Une erreur d'`OpenSpace.call` porte `reason` : `disconnected` ou `failed`, et un `message` déjà écrit pour l'utilisateur. Quand un ticket est refusé faute d'un champ, `fields` donne les champs à remplir.
- Un agent peut agir à travers le mod (`act_on_mod`): ta page est alors rappelée par `OpenSpace.onRefresh`, et ce qu'il enregistre arrive dans `OpenSpace.store.watch`.
- Les mods livrés avec Snowkite acceptent aussi une clé collée, déclarée dans `env` : `watch('connection')` donne alors `through` à `keys` au lieu de `account`. N'en ajoute pas dans un nouveau mod.

## Un fichier hors du dossier

Pour qu'une page modifie pour de vrai un réglage qui vit ailleurs (le fichier de configuration d'un outil ou d'un projet), nomme le fichier dans `mod.json` :

```json
{ "files": [{ "name": "limits", "path": "~/team/limits.json", "label": "Les limites de l'équipe" }] }
```

`name` : des lettres, des chiffres, `-` et `_`, un par fichier. `path` : un seul fichier, en chemin absolu ou commençant par `~/`, dans un dossier qui existe déjà. `label` : ce que c'est, en quelques mots (80 caractères au plus). 10 fichiers au plus, chacun en texte et de 100 Ko au plus.

La page ne donne jamais un chemin, seulement le `name` :

- `await OpenSpace.files.read('limits')` : le texte du fichier, ou `null` s'il n'existe pas encore.
- `await OpenSpace.files.write('limits', texte)` : remplace son texte. Lis toujours avant d'écrire.

Une erreur porte `reason` :

- `not-allowed` : l'utilisateur n'a pas (ou plus) autorisé ce fichier, ou la page est ouverte hors de Snowkite.
- `changed` (à l'écriture) : le fichier a changé depuis sa lecture, rien n'a été écrit. `error.text` est le fichier tel qu'il est maintenant : montre-le et laisse l'utilisateur enregistrer à nouveau.
- `failed` : le reste, avec un `message` déjà écrit pour l'utilisateur.

Les règles :

- Seulement quand l'utilisateur demande de modifier quelque chose hors du mod, et seulement les fichiers nécessaires.
- N'écris que sur un clic de l'utilisateur, jamais au chargement, sur une minuterie ou à un rafraîchissement.
- Ne change que ce que le formulaire montre, garde tout le reste du fichier. Un contenu que la page ne comprend pas : ne l'écrase pas.
- Jamais de clé ni de mot de passe dans un de ces fichiers.
- L'accord se donne dans Snowkite, qui montre le vrai chemin de chaque fichier à la place de ta page, et se retire dans les réglages du mod. N'ajoute pas de bouton « Autoriser » à toi.
- Toujours fermés, inutile de les demander : le dossier de Snowkite (les autres mods compris), `.ssh`, `.gnupg`, `.aws`, `.git`, `.claude`, `.codex`, `LaunchAgents`, `LaunchDaemons`, les fichiers `.env`, `.claude.json`, `.mcp.json`, `snowkite.json`, `.gitconfig`, les fichiers de démarrage du shell (`.zshrc`, `.bash_profile`…), `git`, `systemd`, `autostart`, `fish`, `environment.d` et `powershell` sous `~/.config`, `~/.local/share/systemd`, les fichiers exécutables et les dossiers.

Un exemple entier : un réglage d'un fichier JSON, les autres clés gardées.

```html
<!doctype html>
<meta charset="utf-8">
<link rel="stylesheet" href="/mod-kit/kit.css">
<script src="/mod-kit/kit.js"></script>

<style>form { display: grid; gap: var(--space-2); justify-items: start; }</style>
<os-loading rows="2"></os-loading>
<os-error hidden></os-error>
<form hidden>
  <label for="limit">Limite</label>
  <input class="os-input" id="limit" type="number" min="0" required>
  <button class="os-button" data-variant="primary">Enregistrer</button>
  <p class="os-note" role="status"></p>
</form>

<script>
  const [loading, failure, form] = ['os-loading', 'os-error', 'form'].map((each) => document.querySelector(each));
  const limit = document.getElementById('limit');
  const button = form.querySelector('button');
  const said = form.querySelector('[role=status]');
  let settings;

  function fail(title, text) {
    loading.hidden = form.hidden = true;
    failure.setAttribute('title', title);
    failure.setAttribute('text', text);
    failure.hidden = false;
  }
  function refused(error) {
    if (error.reason === 'not-allowed') fail('Pas d\'accès au fichier', 'Autorise-le dans les réglages de ce mod.');
    else fail('Impossible de lire ou d\'enregistrer le fichier', error.message);
  }
  // false si le fichier n'est pas ce que le formulaire modifie : l'enregistrer l'écraserait
  function show(text) {
    try { settings = JSON.parse(text ?? '{}'); } catch { settings = null; }
    if (!settings || typeof settings !== 'object' || Array.isArray(settings)) {
      fail('Ce fichier n\'est pas une liste de réglages', 'Il reste tel quel.');
      return false;
    }
    limit.value = settings.limit ?? '';
    loading.hidden = true;
    form.hidden = false;
    return true;
  }
  OpenSpace.files.read('limits').then(show, refused);

  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    const wanted = Number(limit.value);
    button.disabled = true;
    said.textContent = 'Enregistrement…';
    try {
      // seule cette clé change, les autres restent
      await OpenSpace.files.write('limits', JSON.stringify({ ...settings, limit: wanted }, null, 2) + '\n');
      settings.limit = wanted;
      said.textContent = 'Enregistré.';
    } catch (error) {
      if (error.reason !== 'changed') refused(error);
      else if (show(error.text)) said.textContent = `Le fichier a changé entre-temps : ${wanted} n'est pas enregistré. Voici sa valeur actuelle.`;
    }
    button.disabled = false;
  });
</script>
```

## Une bannière

Un mod peut vivre dans la bannière de Snowkite: une bande de 40 px de haut, large comme la fenêtre, en haut ou en bas. Mets `"banner": true` dans `mod.json`, écris la page pour cette bande, puis affiche-la avec `update_settings` et `{ "bannerMod": "<id du mod>" }`. `""` remet la bannière d'avant.

- **38 px de haut, de 700 à 2 500 px de large**: `html, body { height: 100%; margin: 0; padding: 0; min-height: 0; overflow: hidden }`. Rien qui défile, rien sous 11 px. Les composants du kit sont faits pour une fenêtre: dans la bande, écris ton HTML à toi, avec les couleurs du kit.
- **Remplis toute la largeur**: un décor se répète ou s'étire, des informations se rangent sur une ligne. Quand la place manque, enlève des éléments au lieu de les couper.
- **Elle a sa miniature**: dans les Réglages, la même page est montrée à 250 px de large. On doit la reconnaître: le plus important d’abord, à gauche, toujours sur une ligne. Regarde-la aussi à cette taille.
- **Elle est toujours là**: 24 images par seconde au plus, un seul `<canvas>` pour un décor animé, et aucune image quand `document.hidden` est vrai ou que `prefers-reduced-motion` est demandé.
- **Un décor suit le thème**: redessine sur l'événement `os:theme`, et prévois un thème clair et un thème sombre.

## Exemple complet

```html
<!doctype html>
<meta charset="utf-8">
<link rel="stylesheet" href="/mod-kit/kit.css">
<script src="/mod-kit/kit.js"></script>

<div id="loading">
  <os-loading shape="stats" rows="2"></os-loading>
  <os-loading rows="3" block></os-loading>
</div>
<div id="content" hidden>
  <os-stats>
    <os-stat id="today" label="Aujourd'hui"></os-stat>
    <os-stat id="month" label="30 jours"></os-stat>
  </os-stats>
  <os-section title="Par jour"><os-bars id="days" unit="$"></os-bars></os-section>
  <os-section title="Par projet"><os-rows id="projects"></os-rows></os-section>
</div>

<script>
  const { watch, format } = OpenSpace;
  watch('costs', (costs) => {
    if (!costs) return;
    loading.hidden = true;
    content.hidden = false;
    today.setAttribute('value', format.money(costs.today));
    month.setAttribute('value', format.money(costs.total));
    days.data = costs.days.slice(-14).map((day) => ({ label: format.date(day.day, { day: 'numeric' }), value: day.usd }));
    projects.data = costs.projects.slice(0, 5).map((project) => ({ label: project.name, value: project.usd, text: format.money(project.usd) }));
  });
</script>
```
