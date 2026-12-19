# Design system d'Atrium (redesign 2026)

_L’agentique, à pleine puissance._ (EN: _Agentic coding, at full power._)

À lire en entier avant de toucher à un pixel de l'interface. Ce fichier dit **ce qu'on a construit, pourquoi, et les règles à ne pas casser**. Les valeurs exactes, sélecteur par sélecteur, sont dans [`design/reference.md`](design/reference.md). Les planches visuelles sont dans [`design/`](design/):

- `design/planche-familles.png`: toutes les familles de composants, avec leurs valeurs.
- `design/planche-pages.png`: chaque page de l'app telle qu'elle est aujourd'hui.
- `design/pages/*.png`: les captures en grand.
- `design/planche.html` et `design/pages.html`: les sources des deux planches (les rendre après un changement, voir « Vérifier »).

Périmètre: **toute l'interface d'Atrium**, sur ordinateur à toutes les largeurs et sur téléphone (section 6, « Téléphone et fenêtre étroite »). Atrium est un pur ADE: plus de pixel art, de salle ni de bascule Pixel / Focus. `data-mode='focus'` reste posé sur `.cp-app` et `html` pour les styles. Le nom « Open Space » ne survit que comme identifiant technique (paquet `open-space`, `~/.open-space`, serveur MCP `open-space`, API `OpenSpace.` des mods, dépôt GitHub).

---

## 1. L'idée en une phrase

Des **cartes sombres qui flottent sur un sol presque noir**, toutes séparées par le même gap de 8 px, avec un seul jeu de composants (boutons, segmentés, badges, menus, champs) identique sur toutes les pages, dans les fenêtres de dialogue et dans les mods. « produit de luxe », « tout se parle », « toute l'app appartient à la même famille ».

## 2. Les règles de Julien (à ne jamais casser)

Chaque règle vient d'un retour de Julien. Entre guillemets: ses mots.

### Structure
1. **Jamais une carte dans une carte.** Une carte ne contient que des lignes, des filets, des champs et des tuiles plates. Un groupe à l'intérieur d'un panneau = un titre + un filet, pas un nouveau cadre. « on dirait un container dans un container ».
2. **Tout flotte, avec le même gap.** Rail, liste, sessions, panneau de droite, pages: des cartes séparées de `--float-gap` (8 px) sur `--float-floor`, rayon `--float-radius` (10 px). Une page n'est jamais « un gros bloc »: sa barre latérale, son en-tête, son contenu et son panneau de droite sont des cartes à part. « t'as pas vrmt poussé le bail en mode cards… t'as juste fait un gros bloc ».
3. **Pas de vide.** Des colonnes de cartes étroites au milieu d'un grand espace font « ultra vide ». Préférer: contenu ou canvas à gauche + panneau permanent à droite (Pipelines), ou barre latérale + un seul bloc pleine largeur où les sections se suivent (Réglages).
4. **Rien n'est collé.** Ni à la barre latérale, ni au bord d'une carte, ni entre deux éléments (pièces jointes, réglages). Padding mini 12 px dans une carte.

### Éléments
5. **Rien qui est là « pour 0 raison ».** Pas de croix qui ne ferme rien, pas d'icône sans usage (Remote Control retiré de l'en-tête, il reste dans le menu « ⋯ »), pas de libellé qui répète une couleur (les états sont un point seul).
6. **Les actions d'un objet vont en haut à droite de son en-tête**: Dupliquer, Réinitialiser, puis la poubelle (icône seule, rouge, confirmation au 2ᵉ clic). Jamais un bloc d'actions en bas d'un formulaire.
7. **Fermer = croix en haut à droite. Revenir = flèche ← à gauche** (« Retour au pipeline »), qui désélectionne. La croix et « ⋯ » ne descendent **jamais** à la ligne.
8. **L'action principale à gauche**: Autoriser, puis Refuser, puis « Toujours dans cette session » en discret. Décision prise, ne pas la redéplacer.
9. **L'accent est réservé** à l'action principale, à l'élément actif d'un contrôle (interrupteur, touche choisie, item clavier) et aux signaux. Un choix segmenté actif n'est **jamais** en accent.
10. **On ne traduit pas les termes métier**: `low`, `medium`, `high`, `xhigh`, `max` (efforts de Claude Code), noms de modèles, `/config`, Tag. « les choses qui ne sont pas traduisibles faut pas les traduire ».
11. **Pas de libellés en capitales.** Titres de section en casse normale, petits, atténués.
12. **Chiffres en `tabular-nums`** partout où ils changent.
13. **Un état vide = icône + titre + description** (composant `EmptyState`). Jamais une phrase seule.

### Cohérence
14. **Tout se parle.** Un badge, un bouton, un menu, un segmenté ont la même forme partout: pages, fenêtres de dialogue, mods (`public/mod-kit/kit.css`) et mods de Julien (`~/.open-space/mods/*/index.html`).
15. **La page ouverte est en surbrillance dans le rail** (Sessions, Pipelines, Automates, Dashboards, Réglages).
16. **Pixel perfect.** Un chiffre dans un badge, une initiale dans un rond, un point d'état sont centrés au pixel près (vérifier en capture ×2). Les lignes d'en-tête des colonnes voisines tombent à la même hauteur. Les poignées (redimensionner la liste) sont au milieu du gap, pas sur le bord.
17. **L'interface Focus est la seule** (plus de mode Pixel depuis le 19/12): toute règle s'écrit pour elle.

### Méthode
- Toujours **rendre et regarder** une capture avant de montrer, et la comparer à une autre page de l'app.
- Pour un changement de structure: une **planche** (maquette HTML) d'abord, on applique quand Julien dit go.
- **Relire ce fichier avant de déplacer quoi que ce soit.** Une décision prise ne se rejoue pas.
- **Mettre ce fichier à jour dans la même passe que chaque modif d'interface** (règle, décision, refus, piège), et la planche si une famille change.

## 3. Où vit le style

| Fichier (`src/design/`) | Ce qu'il porte |
|---|---|
| `tokens.css` | tokens de base (texte, espaces, rayons, tons), et un bloc par **style de fenêtre** (`:root[data-window-style=…]`) qui redéfinit l'accent et les surfaces |
| `components.css` | les composants historiques (base, tous modes) et les `--panel-*` |
| `redesign-focus.css` | **le cœur du mode flottant**: variables `--float-*`, cadre, fil, champ, panneau de droite, menus, boutons unifiés, modales, en-tête 2 lignes |
| `redesign-launcher.css` | le lanceur et les actions du champ |
| `redesign-pipelines.css` | Pipelines: liste, canvas, nœuds, panneau de droite en carte, éditeur d'agent, salon |
| `redesign-automata.css` | Automates |
| `redesign-dashboards.css` | Dashboards |
| `redesign-settings.css` | Réglages (base) |
| `redesign-mobile.css` | les petites largeurs: en-tête en haut sous 40 rem, une colonne, champs en 16 px, zones sûres. Media queries seules, chargé en dernier |
| `public/mod-kit/kit.css` | le kit des mods, aligné sur les mêmes familles |

Règles d'écriture:
- `src/command/*.tsx` ne porte que des `className` et des `data-*`. **Aucun style en ligne, aucun commentaire.**
- Les ajouts du mode flottant se font **en fin de fichier**. Préfixe des règles du mode flottant: `.cp-app[data-mode='focus'][data-view]`. Il n'y a plus de mode téléphone (`data-device`, retiré le 19/12): les petites largeurs ne changent que la mise en page, par media query dans `redesign-mobile.css`, jamais une famille. `usePhone()` ne sert plus qu'aux comportements tactiles (Entrée fait un retour à la ligne, pas de focus automatique).
- Utiliser les variables (`--float-*`, `--color-accent`, `--tone-*`), jamais la couleur du thème de Julien en dur: l'accent change avec le style de fenêtre (défaut `classic` = `#9aa8ff`; le style « terminal » de Julien = corail `#e58f78`).

### Pièges déjà rencontrés
- **Les fenêtres de dialogue sont hors de `.cp-app`** (portées dans `body`). Les cibler avec `:root[data-mode='focus'] dialog.cp-modal` dans `@media (min-width: 701px)`, et y **redéclarer les `--float-*`** (`html` porte `data-mode`).
- `font: … inherit` est invalide et toute la déclaration saute: écrire `font-size`, `font-weight`… à part.
- Une variable non définie dans `font-weight: var(--x)` annule la règle (c'était le cas de `--weight-semibold`, ajoutée le 18/12).
- La règle unifiée des boutons touche tout `.cp-button`: les exceptions sont listées dans son `:not(...)` (`.cp-list__new`, `.cp-tune__chip`, `.cp-header .cp-button`, `.cp-pipes__new`, `.cp-dashboards__create`, `.cp-pipes__create`, `[data-variant='create']`). Un nouveau bouton spécial s'ajoute là.
- Les règles de champ excluent `input[type='color']` (sinon l'éditeur de couleurs casse).
- Un input dans un conteneur déjà encadré (palette ⌘K, « Décris le pipeline », recherche d'agent) doit être remis à zéro (pas de bord, pas de fond, pas d'anneau de focus), sinon double cadre: c'est le conteneur qui porte le liseré et l'anneau `:focus-within`.
- `overflow: hidden` sur `.cp-main__content` ou `.cp-list` coupe ce qui déborde dans le gap (la poignée): ils sont en `overflow: visible`.
- La spécificité: les règles de `components.css` sont souvent plus fortes; on monte avec `:is()` ou en doublant une classe, pas avec `!important`.
- Un sélecteur `> button` touche **tous** les boutons du parent: `.cp-list__title > button` étirait aussi le « ⋯ » d'une section, qui couvrait le titre au survol. Cibler le bouton voulu (`:not(.cp-list__add)`).
- Une liste en `display: grid` sans `grid-template-columns: minmax(0, 1fr)` grandit à la largeur de son texte: les ellipses ne marchent plus et la liste défile de côté (file d'attente du champ, panneau Contexte). Un menu en grille a la même règle.
- Centrer une pastille ronde à côté d'un texte: aligner son centre sur celui du texte et du chevron, pas plus haut (la pastille de compte dans la puce du modèle était remontée d'1 px, retiré). Vérifier en capture ×6.
- En flex, `justify-content: center` sur une colonne qui déborde crée un vide en haut: centrer avec `align-items` + largeur des enfants.

## 4. Tokens

### Surfaces flottantes (déclarées sur `.cp-app[data-mode='focus'][data-view]`)

| Variable | Valeur | Sert à |
|---|---|---|
| `--float-floor` | `#08080a` | le sol, derrière tout |
| `--float-nav` | `#0f1013` | rail, liste des sessions, barres latérales des pages |
| `--float-work` | `#17181b` | cartes de travail (session, lanceur, contenu des pages, groupes de réglages, fenêtres de dialogue) |
| `--float-head` | `#1b1c20` | en-têtes de carte |
| `--float-head-active` | `#1e1f23` | en-tête de la carte active quand plusieurs sessions sont ouvertes |
| `--float-field` | `#1f2024` | champ de saisie, menus, popovers, notifications |
| `--float-canvas` | `#141518` | panneau de droite, code, shell, diff, canvas des pipelines |
| `--float-node` | `#1b1c1f` | tuiles plates dans une carte (fichier, artefact, nœud, icône de choix) |
| `--float-edge` | `rgb(255 255 255 / .08)` | bord des cartes de travail |
| `--float-nav-edge` | `rgb(255 255 255 / .05)` | bord du rail et des barres latérales |
| `--float-line` | `rgb(255 255 255 / .11)` | bord des menus et des champs |
| `--float-gap` | `.5rem` (8 px) | le seul gap entre cartes, et autour |
| `--float-radius` | `.625rem` (10 px) | rayon de toute carte |

Les sept surfaces se règlent par style de fenêtre: chaque `--float-x` vaut `var(--theme-x, <valeur ci-dessus>)`, et un style peut poser `--theme-*` (Réglages > Apparence > « Toutes les couleurs »). Sans réglage, les valeurs du tableau restent.

Les cartes de travail ont en plus `box-shadow: inset 0 1px 0 rgb(255 255 255 / .04)` (lumière du haut).

### Blancs transparents (états)
| Alpha | Usage |
|---|---|
| `.04` | survol léger (rangée, onglet) |
| `.06` | fond d'un bouton secondaire, survol d'un item de menu, filets internes |
| `.075` | **sélectionné** (choix segmenté, onglet, rangée courante) |
| `.07` à `.08` | bord interne d'une tuile, bord de carte |
| `.11` | bord de menu et de champ |
| noir `.25` | fond d'un segmenté (`.2` dans l'en-tête, `.18` pour un champ imbriqué) |

### Échelles
- **Hauteurs**: 24 px (petit), 28 px (défaut des boutons, items de menu, champs de réglage), 32 px (actions de permission, icône du rail, champs de modale). Badges et pastilles 18 px.
- **Rayons**: 4 px (badges, pastilles, kbd), 5 à 6 px (items de menu, onglets segmentés), 7 px (boutons, champs, conteneur segmenté), 8 px (tuiles, fichiers), 10 px (cartes), 12 px (fenêtres de dialogue).
- **Police**: Geist (`--font-ui`, 19/12), qui remplace Plus Jakarta Sans, trop large et ronde, trop « landing » pour un outil. Plus Jakarta reste un choix de « Police des conversations »
- **Nettoyage du 19/12**: accent neutre par défaut (`--color-accent` #e8e8ea, texte #111113): le bouton principal est blanc, la couleur reste aux états (`--tone-*`). Graisses 400, 500, 600 seulement (`--weight-bold` vaut 600). Tailles en dur ramenées aux tokens, avec `--text-3xs` (10 px) pour les badges. Rayons en dur ramenés à `--radius-xs` à `--radius-xl`. Un interrupteur activé a un rond `--color-accent-text`, jamais blanc en dur
- **Passe 2 du 19/12**: texte 11, 12, 13, 14 px plus 16 et 20 pour les titres (`--text-3xs` retiré). Rayons 6, 8, 12 px (`--radius-xs` et `--radius-xl` retirés, `--float-radius` vaut `--radius-lg`). Les blancs transparents passent par 4 tokens: `--tint-1` (survol, 4 %), `--tint-2` (filets, 7 %), `--tint-3` (bords marqués, 11 %), `--tint-4` (emphase, 20 %), écrits `rgb(var(--ink) / x)`. Ne plus écrire `rgb(255 255 255 / x)` dans un composant
- **Passe 3 du 19/12**: ombres et fonds creusés en noir par 3 tokens `--shade-1` (18 %), `--shade-2` (30 %), `--shade-3` (50 %). Poignées de curseur et d'interrupteur: `--knob`, `--knob-off`. Les ambres d'avertissement passent par `color-mix` sur `--tone-permission`. Espacements (gap, padding, margin, inset) sur une grille de 2 px (multiples de .125rem), interlignes 1, 1.25, 1.4 ou 1.5
- **Lanceur et liste, 19/12**: en mode focus, plus de visages pixel au-dessus du titre, titre 20 px / 600, et Reprendre en une seule liste de lignes de 36 px (vignette d'état, titre, tags et âge), plus de cartes pour les 4 premières. Le raccourci ⇧N dit « tout de suite » sans répéter le dossier. Tags en couleur: un libellé sobre (bord `--tint-2`, texte secondaire) avec un point ou une icône à la couleur du tag, jamais un fond coloré. Dans la barre des sessions, le nom garde au moins 4,25rem avant que les tags ne le coupent
- **Titre de session, 19/12**: au premier message, le serveur demande un titre à Claude Code (`generate_session_title`, `persist: false`: avec `persist: true` il garde le nom déjà donné). La liste et la fenêtre montrent `title`, sinon le nom de la session (en infobulle quand il y a un titre). Un renommage efface le titre. Quand le titre change, il apparaît mot par mot (`SessionTitle`, `.cp-title-reveal`: 360 ms, 55 ms entre les mots, flou 4 px vers net), coupé en mouvement réduit
- **Intro et onboarding, 19/12** (validé « c si beau », maquette `~/Futur/open-space-pro-maquettes/onboarding/`): `Intro.tsx` (deux faisceaux de fils lumineux entrent par le pied des arches et dessinent le logo, halo, « Atrium » lettre par lettre, ⏎ passe), puis `Onboarding.tsx` en 5 écrans: vérification en direct (Claude Code, compte, git, gh), dossiers, façon de travailler, notifications, première session. Styles dans `design/onboarding.css` (`cp-intro`, `cp-onb`). Effet « fibre » réutilisable: contour qui tourne (`data-beam`, `--beam-angle`), fil vertical qui pulse (`cp-onb__wire`).
- **Effet fibre dans l'app, 19/12** (« pas partout, juste assez »), dans `design/fibre.css`: un fil de 1 px court sous l'en-tête d'une fenêtre de session au travail (`.cp-detail[data-working]`, 2,6 s), un contour conique tourne autour de la vignette d'état d'une session au travail dans la liste (`.cp-pin[data-tile]`, `--beam-angle`, 2,4 s), et chaque page (Sessions, Pipelines, Automates, Dashboards) entre en fondu de 260 ms avec 6 px de montée (`cp-page-in`). Le fil lumineux de la piste du jour des Automates est dans `redesign-automata.css`. Tout est coupé en mouvement réduit.
- **Fibre = en train de travailler, 19/12**: le contour fibre des champs « Décris le pipeline » et « Décris le mod voulu » tourne seulement pendant que Claude travaille (`data-busy`: la session lancée par le champ du pipeline est au travail, ou un mod est en fabrication), avec un cercle qui tourne à droite à la place d'Envoyer (`.cp-describe__busy`). Jamais au simple focus (« la fibre c'est l'état de load »).
- **Fibre du logo, 19/12**: seule fibre décorative, demandée par Julien: un contour qui tourne lentement (4 s) autour de la tuile du logo du lanceur (`.cp-launcher__mark::after`).
- **Compteur de Sessions dans le rail, 19/12**: hors de la page Sessions, il dit l'état le plus important (`sessionsSignal`, `src/state/queue.ts`): « ! » sur `--tone-permission` pour une question ou une permission, puis le nombre sur `--tone-error` (erreur), sur `--tone-reply` (fini), ou neutre avec une fibre bleue qui tourne autour (au travail). Sur la page Sessions, il reste neutre (accent quand une session attend). Fond toujours opaque, contour de 2 px à la couleur du fond derrière (`--float-nav`, ou `--panel-selected` sur l'onglet ouvert).
- **Une hauteur par en-tête, 19/12**: dans un en-tête de page (Pipelines, Automates, Dashboards), tout contrôle fait 28 px: segmenté, bouton, « ⋯ », et le bouton de création, qui y passe en petit (pastille de 16 px, rayon 6). Les boutons « Nouveau … » des barres latérales font 36 px. « tout a une height différente » refusé.
- **Titre trop long au survol, 19/12**: il défile jusqu'à la fin, s'arrête, puis revient au début, une seule fois (`cp-title-scroll`). Il ne reste jamais décalé quand la souris reste posée sur la ligne active.
- **Révélation mot par mot, 19/12**: Julien la trouve très soignée et veut la retrouver de temps en temps. À réutiliser (`.cp-title-reveal`, `--word`) quand un texte court change sous les yeux (titre, statut important), jamais sur du texte qui défile ou à chaque rendu.
- **Sans pixel art, 19/12**: la liste et l’en-tête de session montrent une pastille d’état (`StatusPin`, `.cp-pin`) à la place du visage: un point de 8 px avec un halo, orange quand ça travaille (pulsation) ou attend Julien, vert quand c’est fini, rouge en erreur, cercle vide quand rien. Il apparaît avec un petit rebond quand l’état change. Aucun état écrit dans la liste (refusé par Julien: « pas beau »), le libellé reste en infobulle. Ligne 1: titre et âge. Ligne 2 seulement s’il y a tags, branche ou PR. Le dernier message n’est plus affiché.
- **Liste, polish, 19/12**: titre en secondaire quand rien ne se passe, en clair quand la session bouge, est survolée ou ouverte. Survol `--tint-1`, ligne ouverte `--tint-2` avec un filet `--tint-1`. Ligne 2 de 18 px pile (hauteurs de ligne entières).
- **Vignette d’état, 19/12**: dans la liste, la pastille devient une vignette de 36 px sur deux lignes (`StatusPin tile`): carré arrondi teinté à la couleur de l’état, icône dedans (tourne quand ça travaille), rond vide sur `--tint-1` quand rien. Raison: la tête pixel remplissait la colonne, un simple point laissait du vide. Julien: « pas convaincu et à la fois pas si mal, ça passe ». L’en-tête de session garde le point. Tags du détail: la croix glisse au survol (220 ms, rotation).
- **Plus de liste repliée, 19/12**: le mode réduit aux vignettes ne disait plus qui est qui. Retiré (bouton, aperçu au survol, CSS `data-narrow`). La liste se redimensionne à la poignée entre 220 et 480 px, double clic pour revenir à la largeur par défaut.
- **Titre trop long, 19/12**: au repos, fondu à droite au lieu de l’ellipse. Au survol de la ligne (ou du titre dans l’en-tête), après 350 ms, il glisse jusqu’à sa fin (22 ms par pixel, 600 ms au moins) puis revient quand la souris part (`SessionTitle`, `.cp-title__track`).
- **Logo, 19/12**: le symbole Atrium de JBP (`BrandMark`, tracé en `currentColor`) en haut du rail, seul, sans le mot (choix de Julien).
- **Logo redessiné, 19/12** (maquette `~/Futur/open-space-pro-maquettes/logo/`, choix « épais, pointe douce »): mêmes arches, grille 64: dôme plein dehors (rayon 18, côtés à x 14 et 50, pied à y 58), arc brisé dedans, pieds de 10, fente de 6 au sommet, pointe arrondie de 2 et pieds de 0,8, sans contour (`BrandMark`, `ARCHES` de `Intro.tsx`). Icône d'app sur la forme macOS de 824 dans 1024, symbole en dégradé blanc vers `#c7cad3` avec un halo bleuté; favicon en tuile pleine avec un symbole plus grand pour rester lisible en 16 px. Non retenus: angles vifs, pointe ronde, très rond, et les directions Seuil, Nef, Oculus, Impluvium.
- **Plus de visages dans l’interface, 19/12**: recherche ⌘K, suggestions @ du champ, branches, demandes d’autorisation et questions: pastille d’état. Sous-agents du fil: icône robot. Messages d’une autre session: icône message. Reprendre: icône message. Choix de qui lance: icône personne ou robot. La recherche montre le titre de session. Il restait alors du pixel (la salle, la bascule, l’équipe, les avatars d’agents): tout a été retiré ensuite, voir « Plus de mode Pixel » et « Agents sans pixel art ».
- **Bouton de création (`data-variant='create'`), 19/12**: variante du design system pour tout bouton « Nouveau … » (session, pipeline, agent, dashboard). 36 px, fond `--tint-1`, contour inset `--tint-2`, reflet d’1 px en haut, + dans une pastille `--color-accent`, kbd sans bord. Survol ou pressé `--tint-2` / `--tint-3`, enfoncé d’1 px au clic. Pas de dégradé ni d’ombre portée (« kéké »), pas à plat non plus (« pas produit fini »). Exclu de la règle unifiée des boutons par `[data-variant='create']`.
- **Squelettes, 19/12**: `Skeleton.tsx` (`ListSkeleton`, `ResumeSkeleton`, `FeedSkeleton`) et `.cp-skeleton` (barre `--tint-1` avec un reflet `--tint-2` qui passe, lignes décalées de 80 ms, apparition après 150 ms pour ne pas clignoter). Barre des sessions avant le premier état du serveur, Reprendre pendant la recherche, fil d’une session avant son historique. Le texte de chargement reste pour les lecteurs d’écran.
- **Animations, 19/12**: fenêtres (fondu, scale .97 et 6 px, 180 ms, à l’ouverture et à la fermeture, fond compris), menus et listes en popover (fondu, scale .96 depuis le haut, 140 ms), infobulles (fondu et 2 px), une ligne de la barre qui arrive (fondu et 4 px, 260 ms). Tout coupé en mouvement réduit.
- **Pipeline, champ « Décris le pipeline » flottant, 19/12**: en bas au centre du canevas (`.cp-flow__prompt`, prop `prompt` de `TeamFlow`), 36 rem max, fond `--menu-solid`, contour `--tint-2` et ombre portée; les outils de zoom montent en haut à droite. Il n'est plus dans le panneau Réglages du canevas (il reste dans la vue Réglages).
- **Agents sans pixel art, 19/12**: un agent (pipeline, canevas, inspecteur, salon, bibliothèque) a une pastille `AgentMark`: une icône Lucide lue dans son nom, son métier puis sa commande (`src/state/agent-mark.ts`: chef = couronne, QA = fiole, déploiement = fusée, santé = activité, code, design, relecture, rédaction, référencement, marketing, juridique…; robot sinon) et une couleur stable tirée de son nom dans la palette des tags. Tuile arrondie au ton à 16 %, contour à 24 %, icône au ton plein. Tailles xs 16, sm 20, md 28, lg 36. Toi dans le salon: icône personne. L'éditeur de look a été retiré ensuite (voir « Plus de mode Pixel »).
- **Agents sans prénom, 19/12**: un agent s'appelle par son rôle (« Développeur », « Testeur QA »), plus de Pico ni de Kiki. Un seul champ « Nom » dans la fiche (il remplit aussi le métier). Au chargement, un agent qui a un métier prend ce métier comme nom (sauf un agent fourni renommé à la main), et les membres de pipeline qui portaient son ancien prénom sont renommés (« Développeur 2 » pour un doublon). Le sous-titre d'une carte ou d'une ligne ne répète pas le nom.
- **Plus d'équipe, 19/12**: Atrium est un ADE. La fenêtre « Équipe et animal » est retirée (Réglages, recherche), `crew.json` n'est plus lu sauf ton prénom, `list_crew` retiré du MCP. La salle a été retirée le même jour (voir « Plus de mode Pixel »).
- **Plus de mode Pixel, 19/12**: Atrium devient un ADE (ex Open Space). Supprimés: la salle (`src/room/`), la bascule Pixel / Focus et son raccourci, les vues Open space, Salle de repos et Salle des automates, le panneau d'état, l'éditeur de look, l'animal, les fêtes, les thèmes de salle, les anniversaires, les métiers de l'équipe, les polices Pixelify et Fredoka, l'icône d'app tirée du perso. Le mode Focus est la seule interface (`data-mode='focus'` reste posé pour les styles). Les illustrations de « Quoi de neuf » prennent les pastilles d'agent. Icônes d'app, de PWA et favicon: le logo Atrium (app-icon de JBP). L'accueil du premier lancement perd l'étape « Toi » (à refaire entièrement plus tard). Les fichiers des gens (`crew.json`, looks dans `agents.json`) ne sont pas effacés: ils sont ignorés.
- **Lanceur, premier écran, 19/12**: centré verticalement, 46 rem max. Logo Atrium dans une tuile de 48 px (`--tint-1`, contour `--tint-2`, ombre), titre 28 px / 600, -0,025 em. Champ en `--radius-xl` (16 px), contour `--tint-3`, ombre portée douce, anneau `--tint-1` de 4 px au focus. Reprendre: une ligne par conversation, titre, tags et heure, sans le dernier message (« on s'en fout ») ni prénom; l'extrait ne vient qu'avec une recherche. La recherche est discrète et s'élargit au focus; en étroit, une loupe seule. Sous 34 rem de large: tuile 40 px, titre 20 px, tags cachés. Sous 40 rem de haut: plus de tuile, espacements serrés, rail resserré.
- **Titres gardés, 19/12**: quand une session quitte Atrium, son titre est gardé avec ses tags (`conversation-tags.json`, champ `title`) : Reprendre l'affiche et une session reprise le retrouve.
- **Accueil en demi-fenêtre, 19/12**: entre 44 et 60 rem (souris), l'accueil Sessions sans session ouverte garde la liste (15 rem) et le lanceur côte à côte (`SPLIT_HOME`). Une session ouverte repasse en une colonne. Le seuil global reste 60 rem: le baisser cassait Pipelines et Réglages.
- **Mentions par titre, 19/12**: « @ » cherche dans le titre, le nom de la session et les tags; la liste montre le titre; on écrit le titre dans le texte, marqué comme mention. Le serveur reconnaît le titre (`mentionNames`, `isNamedBy`) et présente toujours la session à Claude par son nom.
- **Aquarium, 19/12**: seule exception au « plus de pixel art ». Bandeau animé en bas de l'app (`Aquarium.tsx`, `command/aquarium.ts`, `design/aquarium.css`), carte de 40 px de haut (56 jugée « encore grand »), pixels de 2 px sur 19 lignes, au gap de 8 px, cachée sous 40 rem. Interrupteur Apparence « Afficher l’aquarium » (`aquarium`, activé par défaut côté serveur, `false` côté client pour ne pas flasher au démarrage). Montagnes et village de Noël retirés du code (« pour l'instant »). Purement décoratif, donc léger: 24 images/s au plus, aucun rendu React (seul `reduceMotion` est lu), rien n'est alloué par image, l'animation s'arrête quand la barre est cachée (largeur 0) ou en mouvement réduit (figée), `contain: strict`. Environ 0,2 ms par image.
- **Texte**: 11 / 12 / 13 / 14 / 16 / 20 px (`--text-2xs` à `--text-xl`), plus 12,5 px (`.78125rem`) pour les items de menu et champs, et 15 px (`.9375rem`) pour les titres de page. Police Geist (`--font-ui`), code en `ui-monospace / SF Mono`.
- **Graisses**: 400 texte, 500 libellés de contrôle, 550 (`--weight-medium`) badges, 600 noms et titres, 650 titres de page et de modale.
- **Espaces**: 4 / 8 / 12 / 16 / 24 / 40 px.

### Tons (états)
`--tone-permission` ambre (attend toi), `--tone-reply` vert (fini, à voir), `--tone-work` bleu (au travail), `--tone-error` rouge, `--tone-idle` gris, `--tone-peer` rose (message d'une autre session). Toujours en **texte coloré sur fond du même ton à 12-16 %**, jamais en aplat plein.

## 5. Les familles

Chaque famille a **une seule forme**, partout. Détails et sélecteurs dans `design/reference.md`.

| Famille | La forme |
|---|---|
| **Bouton** | 28 px, padding 0 10 px, rayon 7, texte 12 px / 550. Secondaire: fond `.06` + liseré intérieur 1 px `.08`. Primaire: accent + texte foncé + reflet `inset 0 1px 0 rgb(255 255 255/.25)`. Discret: sans fond. Danger: rouge sur rouge 12 %. Petit 24 px rayon 6. Icône seule: carré 28 (32 dans le rail). Désactivé: opacité .4 |
| **Segmenté** | conteneur noir `.25`, padding 2, rayon 7; choix 24 px, rayon 5, 12 px / 500; actif = blanc `.075` + texte normal. Même forme pour les onglets de l'en-tête de session, du panneau de droite, des pipelines, des filtres d'automates, de la question |
| **Interrupteur** | 26 × 16, piste `.12`, pastille 12 px `#c9cace`; allumé = accent, pastille blanche |
| **kbd** | 18 px, rayon 4, fond `.04` + liseré `.1` et ombre basse `.07`, 11 px / 500 |
| **Badge / pastille** | 18 px, padding 0 6, rayon 4, 11 px / 550, texte du ton sur ton 12-16 % (modèle, tag, « en erreur », PR, CI) |
| **État d'une session** | **un point seul** de 6 px dans une case de 14 px, libellé caché (lu par les lecteurs d'écran, montré au survol). Au travail: halo 3 px du ton |
| **Menu / popover** | fond `--float-field`, bord `.11`, rayon 10, ombre `0 16px 40px rgb(0 0 0/.55)`, padding 4; items 28 px, rayon 6, 12,5 px; survol `.06`; filet `.07`; danger en rouge |
| **Champ** | 28 px (réglages) ou 32 px (modale, inspecteur), rayon 7, fond `--float-field`, liseré intérieur `.11`; focus = liseré accent 60 % + halo 3 px accent 14 % |
| **Pas de trait coloré** | **Jamais de barre de couleur sur le bord gauche** d'une carte, d'une ligne ou d'un bandeau (« signe d'IA de fou »). La nature ou l'état se lit par l'icône colorée et le texte; la sélection par le fond `.075`. Seule exception: les lignes ajoutées et supprimées d'un diff, comme dans git |
| **Carte du fil** | tuile plate `--float-node`, liseré intérieur `.07`, rayon 8 (fichier, artefact) ou 10 (branche, autre session), sans trait de couleur: l'état d'une carte de branche est son icône colorée. Icône de fichier dans une case de 36 px rayon 6 |
| **Code, shell, diff** | fond `--float-canvas`, rayon 8, liseré `.07`, 11,5 px, interligne 1,7 |
| **Notification** | 40 px, padding 0 14, fond `--float-field`, bord `.11`, rayon 10, point d'état 6 px, ombre de menu. Pas de fond teinté |
| **Enregistrement auto** | jamais de texte: une icône de 14 px, cercle qui tourne pendant l'enregistrement, coche verte quand c'est fait (s'efface après 2 s), seul un échec s'écrit en rouge avec l'icône d'alerte. Le libellé reste pour les lecteurs d'écran et l'infobulle (`SaveNote`) |
| **Dictée** | bouton micro `.cp-icon-button` 28 px juste après le + du champ, en `--color-text-muted`, survol `.06`. Clic = dicter, clic à nouveau = transcrire, maintenir = parler tant qu'on appuie, Échap = annuler. Pendant l'enregistrement: icône en `--tone-error` sur son ton à 14 %, 4 barres de niveau (`data-level` 0 à 4, `currentColor`, éteintes à 25 %) et minuteur 12 px `tabular-nums` en `--color-text-secondary`. Pendant la transcription: l'icône tourne. Le texte s'ajoute à la fin du champ, jamais envoyé seul. Un échec s'écrit court en rouge avec l'icône d'alerte, la marche à suivre dans l'infobulle; la dictée rétrécit avant la puce du modèle. Pas de pilule rouge pleine, pas d'accent (réservé à Envoyer) |
| **État vide** | icône dans une case 40 px rayon 8 (`--float-node`, liseré `.11`), titre 13 px / 600, description 12 px atténuée, centré |
| **Fenêtre de dialogue** | fond `--float-work`, bord `.11`, rayon 12. En-tête de titre sur `--float-head` avec filet; corps padding 0 20 20; pied d'actions avec filet. Choix en **tuiles**: icône 36 px dans une case `--float-node`, titre + description, chevron à droite; survol `.05`. Les logos de fournisseurs gardent leurs couleurs (Claude `#d97757`) |

## 6. Écrans

### Le cadre
Rail de 56 px à gauche (deux blocs `--float-nav`: navigation en haut, outils en bas, icône de la page ouverte en surbrillance), puis la liste des sessions (`--float-nav`, 268 px par défaut, poignée de redimensionnement au milieu du gap), puis les cartes de session côte à côte. Tout est séparé de 8 px.
- **App Mac, barre de titre intégrée (19/12)**: plus de barre système. La fenêtre principale a `titleBarStyle: 'hidden'`, boutons à `{ x: 16, y: 7 }` (`desktop/main.ts`), centrés dans une bande de 28 px du sol: `.cp-app` prend 20 px de plus en haut (`:root[data-titlebar='inset']`, posé par `main.tsx` quand le preload dit `insetTitleBar`), et `.cp-titlebar` (fixe, 28 px) sert à déplacer la fenêtre. Les fenêtres sorties gardent leur propre en-tête.

### Lanceur étroit (moins de 34 rem, à côté d'autres sessions)
Titre 15 px / 650, une seule ligne d'outils dans le champ: +, dossier (sans chevron), Qui en icône seule, modèle, Envoyer. Pas de ligne « dossier + raccourci ⇧N » sous le champ (sauf l'option branche quand elle existe). Reprendre: recherche pleine largeur de 28 px, chaque conversation sur deux lignes comme la liste des sessions (tête, nom, heure, puis l'aperçu). Avec 4 fenêtres il est aussi court (moins de 450 px): marges 16 px, champ de 2 lignes, croix alignée sur le titre. Le lanceur est un conteneur `launchercard`: ses règles étroites passent par `@container launchercard`, celles des outils du champ par `@container launcher` (le champ).

### Carte de session
- **En-tête sur 2 lignes au plus**, 6 px entre les deux (pas plus), séparé du fil par un filet `.06`. Ligne 1: point d'état, titre, bouclier ambre quand le dossier tourne sans ses réglages (texte en infobulle, plus de ligne à part), tags (« + Tag » toujours, même sans tag), puis à droite « ⋯ » et la croix, qui ne descendent jamais. Ligne 2: à gauche les onglets (Fil, Changements, Fichiers, Navigateur, Pages, Agents), à droite **la bande d'état** (19/12, maquette `~/Futur/open-space-pro-maquettes/entete-session/`): une seule bande de 24 px (`--tint-1`, liseré `--tint-2`, rayon 6, padding 2) dont chaque info est un segment de 20 px séparé du précédent par un filet de 12 px, survol `--tint-2`. Plus de pastilles séparées. Ordre fixe: PR (état, numéro, checks, +N), diff (`+120 −30` en mono, sans libellé, caché quand il vaut 0), branche (mono, 18 caractères au plus), plan (anneau de progression + `4/9`, `PlanRing`), clés (icône + nombre), tâches en fond (icône + nombre). Un segment n'apparaît que s'il a quelque chose à dire. Quand les onglets sont dans le panneau de droite, l'en-tête tient sur une seule ligne: la bande monte avant « ⋯ », les tags gardent le premier et une pile. À plusieurs sessions ou en fenêtre étroite (téléphone compris), on garde le premier segment et le reste part dans « +N », un menu d'une ligne par info avec son libellé et sa valeur.
- **L'en-tête suit la largeur de sa carte** (`@container head`): au-dessus de 52 rem, tous les onglets ont leur libellé; sous 52 rem, seul l'onglet actif le garde et les tags deviennent le premier tag puis une pile « +N » (points aux couleurs des tags, `TagPile`, qui ouvre la liste: renommer, retirer); sous 34 rem, une seule pile avec le nombre, « + Tag » en icône seule, « Agents » sans libellé; sous 25 rem, onglets en icônes seules, sans nombre.
- **Le fil**: messages de l'utilisateur dans une bulle `--float-field` à droite (coin bas droit de 4 px), réponses en texte libre, actions en lignes icône + cible (pas de bulles), sous-agents en lignes avec leur icône robot.
- **Le champ** (`--float-field`, rayon 10, marge 16): texte, puis une rangée d'outils (+, à gauche; compte, modèle et effort, rond d'usage, Envoyer à droite, espacés de 8 px).
- **Dans le champ, tout est à plat**: les messages en attente (titre 12 px, bouton « Envoyer maintenant » en petit primaire, une ligne par message, crayon et croix au survol) puis le bandeau de contexte sont des bandes pleine largeur séparées par un filet, sans cadre ni coins à eux. Jamais un cadre pointillé ou arrondi dans le champ: ses coins laissent des trous contre ceux du champ.
- **« À finir »** (ce que la session laisse à faire, en tête du champ): même bande plate que les messages en attente. En-tête de 24 px: chevron, « À finir » 12 px / 500 secondaire, nombre en pastille de 18 px (fond `.06`), « Plus tard » en petit bouton secondaire de 24 px à droite. Lignes de 28 px, 13 px secondaire, une icône de 14 px atténuée alignée sous le chevron: cercle pour une tâche de l'agent, branche pour la ligne git; croix au survol.
- Permission: la ligne sous le nom de l'outil est la description que l'agent donne à l'appel (champ `description` de Bash), sinon sa phrase juste avant s'il n'a fait qu'une action depuis. Jamais un vieux message sans rapport.
- Permission d'une édition: en-tête tête 18 px + nom de l'outil, 6 px entre les deux, centrés. Le diff est un seul bloc `--float-canvas`: chemin en mono (padding 8/12), « N lignes ajoutées » en petit, puis les lignes sous un filet, 12 rem de haut au plus.
- Panneau Contexte (rond d'usage): padding 14/16, une ligne par catégorie (pastille 8 px, libellé qui prend la place et se coupe en « … », jetons, %), lignes de 28 px séparées par un filet `.05`.
- **Question et permission s'accrochent au-dessus du champ** et forment un seul bloc avec lui (coins hauts arrondis, léger voile ambre). Question: tête de la session « X te pose une question », options numérotées, touches 1 à 9 qui choisissent, la dernière ouvre « Autre réponse ». Permission: Autoriser (primaire) à gauche, Refuser, « Toujours dans cette session » en discret.
- **Panneau de droite** (`--float-canvas`, filet à gauche): onglets segmentés Changements, Fichiers, Navigateur, Pages, Agents, croix à droite. Changements: une ligne par fichier (pastille M/A/D de 16 px, chemin en mono, +/− à droite). PR en tête quand il y en a une.

### Liste des sessions
- Poignée de redimensionnement (liste et entre sessions): invisible au repos, trait blanc `.16` au survol, accent seulement pendant qu'on tire. Le rail est au-dessus (z-index 20): ses menus passent devant la poignée.
- Largeur 268 px; repliée (mode étroit), 56 px comme le rail: chaque tête dans une case de 44 px centrée, 4 px entre les cases, survol `.04`, active `.075`, filet entre les sections.
Sections repliables: chevron, nom, nombre; au survol, un « ⋯ » de 24 px à droite (Renommer, Supprimer la section), le titre reste visible.
- **Ligne d'une session** (voir aussi « Vignette d’état » et « Liste, polish », section 4, qui remplacent la tête et le dernier message d'avant le 19/12): vignette d'état de 36 px, puis deux lignes. Ligne 1 centrée verticalement, sans jamais déborder: le titre se coupe en premier (4,25 rem au moins), les tags ensuite, la PR n'est qu'une marque (icône d'état + coche, numéro et « +N » dans l'infobulle et l'en-tête), l'heure reste toujours visible, au format court: « < 1m », « 42m », « 8h26 », « 3j » (jamais « à l'instant » ni « 42 min », trop longs). Ligne 2 seulement s'il y a tags, branche ou PR; le dernier message n'est plus affiché (le serveur garde `lastMessage` et `lastWords` pour ce qu'un agent de pipeline passe au suivant).
- Le nombre de sessions qui attendent sur une section repliée est une pastille de 18 px (rayon 4, 11 px / 600), chiffre centré.

### Pipelines
Lignes de la liste: 2 px entre chaque (jamais collées, sinon le survol et la sélection se touchent), survol `.04`, sélection `.075`, pastilles des agents (`AgentMark`) sans fond derrière.
Liste à gauche (`--float-nav`, segmenté Pipelines | Agents, « + Nouveau pipeline »). Au centre l'en-tête (`--float-head`) collé au canvas (`--float-canvas`, points tous les 20 px, nœuds `--float-node` de 13 rem). **À droite, toujours, une carte séparée de 268 px** (comme la liste) (« dans une card avec un gap »): segmenté Réglages | Lancements quand rien n'est choisi; les réglages de l'agent quand on clique un nœud, avec une flèche ← « Retour au pipeline » qui désélectionne, et Dupliquer / Retirer en haut, en icônes seules (24 px). Un éditeur d'agent est fait de cartes séparées; en-tête avec Dupliquer, Réinitialiser, poubelle rouge, sans croix.

### Automates
Refait le 19/12 au soir d'après la maquette `automates-refonte` (« trop fouillis »), puis affiné le même soir d'après `automates-refonte-2` (« un IDE hyper premium »: plus fin, plus calme). Un seul panneau à droite, plus de page d'édition à part. Les règles de la 2e passe sont à la fin de `redesign-automata.css`, au-dessus de 40 rem seulement:
- **En-tête** de 48 px (`--float-head`): titre, résumé atténué (« 6 actifs · 1 en cours · prochain départ 07:00 »), segmenté Automates | Historique | Runs externes (ce dernier seulement si un dossier de runs externes existe), Nouvel automate (`data-variant='create'`), « ⋯ » (tout mettre en pause, compte des automates, connexions). Tout en pause: pastille ambre et « Tout reprendre » à la place du résumé.
- **Pouls**: une carte avec 3 chiffres en ligne sans icône (runs sur 7 jours et mini barres de 3 px, réussite et tendance, « À vérifier » en ambre, sa légende soulignée, cliquable qui filtre), la légende à droite, puis la frise 48 h en fil: trait de 1 px, lumière blanche de 1 px qui court jusqu'à « maintenant » toutes les 7 s, point « maintenant » cerclé qui pulse, runs passés en bâtonnets de 3 × 12 px (décalés de 5 px quand ils tombent à la même heure), départs prévus en ronds creux de 5 px.
- **Liste**: filtres segmentés en tête de carte, tri discret à droite. Lignes de 50 px: tuile de 28 px (contour fibre bleu qui tourne quand un run travaille), nom, sous-titre « horaire · modèle » (ou le pipeline), 5 derniers runs en barres de 6 × 14 px, prochain départ sur une ligne calée à droite (heure puis délai; « En cours » en bleu avec la durée quand un run travaille; pastille cerclée en pause ou sur appel; un simple « - » quand tout est en pause), interrupteur. Ligne choisie et segment actif en blanc 7,5 %. Pas de colonnes ni d'en-tête de tableau. Sous 70 rem, les 5 runs disparaissent.
- **Panneau de droite** (26 rem): tuile de 36 px (fibre pendant un run), nom, horaire, interrupteur; Lancer maintenant (primaire, secondaire et désactivé pendant un run), Simuler un appel pour un webhook, « ⋯ » (copier l'adresse, supprimer); une bande d'état de 32 px sur `--float-canvas` (prochain départ, attend un appel, en pause, ou « travaille » en bleu avec Ouvrir et Arrêter); segmenté Aperçu | Réglages | Historique; un filet sous l'en-tête. Aperçu: prochain départ et 5 derniers runs dans un seul cadre coupé en deux (« Tout est en pause » quand tout l'est), consigne sur `--float-canvas`, réglages et derniers runs en lignes de 32 à 34 px séparées d'un filet.
- **Réglages**: le formulaire complet en 6 sections toujours ouvertes (Tâche, Départ, Session, Droits, Allègement, Alertes) avec une barre de sections collante qui suit le défilement, l'enregistrement auto à droite, et Supprimer en bas sous un filet. Les sections sont séparées d'un filet, leur titre en petit atténué. Lignes sans icône: titre et aide à gauche, contrôle à droite, ou dessous pour un champ large. Un nouvel automate ouvre le même formulaire avec Annuler / Créer en pied collant.
- **Historique**: tous les runs groupés par jour (Aujourd'hui, Hier, puis la date, avec leur nombre), filtre Tous | Ratés; le nom ouvre l'automate sur son historique.
- **Runs externes**: plus d'en-tête à part (le segmenté suffit): la liste dans une carte de 268 px sur `--float-nav`, le détail dans une carte à côté, en-tête de 48 px sur `--float-head` (rôle, statut, durée), faits en deux colonnes, fil sous un filet.

### Dashboards
Barre latérale de 268 px (`16.75rem`), comme la liste des sessions et celle des pipelines. Même structure que Pipelines: liste à gauche, en-tête de page en carte, tuiles de mods en cartes (`--float-work`, en-tête `--float-head` de 44 px). La barre latérale se masque par le bouton à gauche de l'en-tête (icône de panneau, 28 px, comme la liste des sessions), retenu dans le navigateur: les mods prennent toute la largeur et les dashboards passent en segmenté dans l'en-tête, à la place du titre (point accent sur celui qui a du nouveau).

### Réglages
Barre latérale de rubriques à gauche (pas collée au rail, même gap, sans trait en bas), puis **un seul bloc pleine largeur** séparé d'elle: en-tête de rubrique collant de 48 px (`--float-head`, filet) avec **le titre seul** (15 px / 650, centré) et ses actions à droite, comme les en-têtes des autres pages; la description de la rubrique est le premier paragraphe du contenu (12,5 px atténué, 46 rem au plus, padding 16/24), jamais à côté du titre (elle passait à la ligne et décentrait le titre, refusé le 19/12). Puis les sections l'une sous l'autre (titre petit et atténué, lignes séparées par un filet, sections séparées par un filet). Pas de colonnes, pas de cartes par groupe (refusé le 18/12). Les tuiles d'Usage sont des tuiles plates `--float-node`. L'icône Réglages du rail est en surbrillance.
- **Un thème = 6 couleurs de base** (fond, panneaux, bordures, texte, texte discret, accent) d'où le reste est calculé, **plus 16 couleurs avancées** derrière « Toutes les couleurs »: les 7 surfaces flottantes (sol, navigation, cartes, en-têtes, champs et menus, panneau et code, tuiles), texte secondaire, texte sur l'accent, focus, et les 6 tons d'état. Elles sont gardées dans `more` du style (`shared/custom-style.ts`), appliquées en variables par `src/design/custom-style.ts`. Une couleur avancée non réglée montre la valeur du style.
- Dans Apparence, les couleurs suivent la grille des styles sans filet, sous le titre « Couleurs de X » (13 px / 600, Dupliquer à droite): c'est la même rubrique. **Les 6 couleurs de base** sont des tuiles plates de 36 px (`--float-node`, liseré `.07`, rayon 7) sur 3 colonnes: pastille 24 px, nom, code en mono à droite. **« Toutes les couleurs »** ouvre 3 colonnes alignées sur les mêmes (Surfaces, Texte et accent, États), en lignes compactes de 28 px: pastille 16 px, nom, code à droite, survol `.04`. Jamais de grille lâche de pastilles avec le code en dessous (refusé: « aucune hiérarchie, trop de gap »).
- Tous les champs des Réglages (texte, liste, zone de texte) ont la même forme: 28 px, fond `--float-field`, liseré `.11`, rayon 7, 12,5 px. Le texte d'une ligne s'arrête à 46 rem pour rester lisible en pleine largeur.
- Usage: les blocs (coût par jour, totaux, par modèle, par projet) sont des sections séparées par un filet, pas des cartes; seules les 3 tuiles du haut sont des tuiles plates.
- **Refonte du 19/12** (maquette `~/Futur/open-space-pro-maquettes/reglages-refonte/`, sommaire validé par Julien). En-tête de 48 px en 3 colonnes: rubrique du menu à gauche (12 px, `--color-text-faint`), titre centré (15 px / 600), actions puis enregistrement auto à droite. Le contenu prend toute la largeur, avec à droite un sommaire « Sur cette page » collant (11,5 rem, `SettingsToc`): un lien par titre de section (`h4.cp-prefs__group-title`, `.cp-devices__step`), point blanc sur la section visible. Usage, Clés et Journaux n'ont pas de sommaire (`WIDE_SECTIONS`). Lignes sans icône: titre 13 px / 500, aide 12 px, 56 px au moins, filet `--tint-1` entre elles, `--tint-2` en tête de section. Un réglage qui dépend du précédent est décalé de 16 px (`Row sub`: cache, consigne du tag, mot-clé et taille des workflows, modèles de Codex et Gemini). Un choix de 2 à 6 options courtes est un segmenté (`Choice`, `PrefsRow.tsx`): format de l'heure, terminal, effort (en mono, plus de curseur), autorisations, navigateur des comptes, durée et affichage du cache, niveau de détail des notifications. Le badge `/config` est discret: 18 px, mono 11 px, `--tint-1`, sans bord. Le pied de la barre latérale montre les versions d'Atrium et de Claude Code. Tout cela ne vaut qu'au-dessus de 40 rem: le téléphone garde sa liste en cartes.

### Téléphone et fenêtre étroite
Le téléphone est **le design du bureau en responsive**: aucun mode à part, aucun JSX propre au téléphone, mêmes tailles que le bureau. Décidé le 19/12 (« si on la vire et qu'on utilise juste le responsive »).
- **Sous 60 rem**: rail vertical gardé, une colonne: liste puis le champ « Décris la tâche » collé dessous, ou la conversation pleine largeur. Le bouton envoyer du champ replié reste dans la carte (marge de 6 px).
- **Sous 40 rem**: le rail devient un **en-tête en haut**, carte `--float-nav` à 8 px des bords (zone sûre du haut en plus): onglets à gauche, outils (recherche, mods, compte, réglages) à droite, boutons de 40 px rayon 7, sélecteur Pixel art caché. Les menus compte et quota s'ouvrent vers le bas.
- **Nouvelle session** (sous 40 rem): pas de champ en bas de la liste, un **+ flottant** en bas à droite (48 px, rayon 10, accent, à 16 px du bord de la liste et du pied « au repos ») qui ouvre le lanceur clavier ouvert, caché quand « au repos » est déplié (il couvrait la liste). Le champ reste dans la page, caché, pour que le + lui donne le focus dans le geste (sinon iOS n'ouvre pas le clavier).
- **Conversation** (sous 40 rem): l'en-tête de l'app disparaît, la conversation prend tout l'écran; ← retour à la place de la croix.
- **Lanceur ouvert**: plein écran, 8 px de marge sur les côtés (pas 32: « trop de padding partout »), le bouton envoyer dans la rangée d'outils du champ (jamais en pied de page: le clavier iOS le cache).
- **Pipelines** (sous 60 rem, pas 40: à 768 px liste, canevas et panneau s'écrasaient sur 3 colonnes): liste, puis le pipeline seul avec ← et un segmenté Déroulé / Lancements / Réglages pleine largeur. En-tête à 8 px partout, ← aligné sur le segmenté. Toucher un agent du Déroulé ouvre son réglage en feuille en bas (72 % de haut au plus), ← pour la fermer.
- **Automates** (sous 60 rem, `WIDE_LAYOUT` dans `AutomataBoard.tsx`): la liste seule, puis le panneau seul avec ←. Sous 40 rem en plus, l'en-tête passe à la ligne (pastille « Tout est en pause » dessous), les filtres restent sur une ligne qui défile, fondu à droite (à la ligne, la 2e ligne collait au bord). Le sous-titre « horaire · modèle » finit en « … » (en flex, l'ellipse ne marchait pas).
- **Réglages** (entre 40 et 60 rem): page à côté du rail, la page Sessions est cachée dessous (une règle à 60 rem la réaffichait par transparence).
- **En-tête de session** (sous 40 rem): comme une carte de moins de 34 rem (pile de tags, « + » seul, un segment puis « +N »), ← à la place de la croix.
- **Intro et onboarding** (sous 52 rem): une colonne `minmax(0, 1fr)` (la grille prenait la largeur des cartes de 31 rem et coupait l'écran des deux côtés); sous 40 rem, carte à 8 px des bords plus les zones sûres, titre 24 px, orbe 72 px, pied de 72 px. `onboarding.css` est chargé avant `redesign-mobile.css`.
- **Dashboards**: en-tête en carte `--float-head`, onglets en segmenté (choix 28 px rayon 5, actif `.075`).
- **Feuille de réglage de session** (modèle, effort, permissions): carte flottante en bas, à 8 px des bords, tailles du bureau. **Fenêtres de dialogue**: largeur de l'écran moins 8 px, croix en haut à droite.
- **Menus** (« + » du champ, ⋯): lignes de 44 px, texte 15 px, icônes 18 px, pour le pouce.
- **Clavier ouvert**: `trackViewport` pose `data-keyboard` sur `html` quand la zone visible est plus courte que la fenêtre de 120 px au moins (`keyboardOpen`), et la marge du bas de l'iPhone (zone sûre de la barre d'accueil) saute: sinon un trou de 40 px restait entre le champ et le clavier.
- **Champs** en 16 px sur tout écran tactile (`@media (pointer: coarse)`, pas une largeur: un iPad ou un téléphone en paysage zoomaient aussi), pour tout `input`, `textarea`, `select` et `contenteditable`, fenêtres de dialogue, appairage (`link.css`) et mods (`kit.css`) compris. C'est le seul `!important` de l'app (directive Biome à côté): un champ de composant plus lourd passait sous 16 px. Le viewport n'a plus `maximum-scale=1`: on ne bloque jamais le zoom de la page (accessibilité).
- **Cibles tactiles** (`pointer: coarse`): chaque bouton, onglet et interrupteur a une zone de 40 px au moins par un `::before` invisible centré, sans changer le dessin. Exclus parce qu'ils ont déjà un `::before`: lignes du navigateur, notifications, tags colorés, et les `input` (interrupteurs de la feuille de modèle). Un nouveau `::before` sur un bouton s'ajoute à cette liste.
- Pièges: un commentaire CSS non fermé avale toutes les règles jusqu'au `*/` suivant sans erreur de build (le nettoyage du pixel art en avait laissé 11 dans `components.css`: interrupteurs sans rond, quota, horaire des automates). La page des Dashboards est en `position: absolute` (inset 0): sa marge se donne par `left`/`right`. Une règle d'une page (Automates, Pipelines) a souvent un sélecteur doublé côté bureau: la règle mobile doit être au moins aussi lourde.

## 7. Ce qui a été essayé et refusé
- Une colonne de cartes pour les réglages d'un pipeline: « ultra vide ». Remplacé par le panneau permanent à droite.
- Le panneau de droite collé au canvas: refusé, il doit être une carte à part avec le gap.
- Les états de session avec libellé (« terminé, à voir », « au travail », « prête »): un point suffit.
- « Shell en fond » écrit en toutes lettres: icône + nombre.
- L'icône Remote Control dans l'en-tête: inutile, retirée.
- La croix et Dupliquer en bas de l'éditeur d'agent: remplacés par les actions en haut à droite.
- Autoriser à droite: remis à gauche (décision antérieure).
- Les efforts traduits (« très »…): on garde `low` à `max`.
- Pages en un seul gros bloc arrondi: chaque partie est une carte.
- Réglages en groupes-cartes sur deux colonnes: « pas hyper sûr », remplacé par un seul bloc pleine largeur.
- Un dégradé en bas des tuiles de mods (pour suggérer qu'il y a plus): retiré, « enlève le ».
- Les barres colorées à gauche des cartes (branche, autre session, bandeau de pause, ligne d'automate, item de `/` et `@`, encadrés des mods): « signe d'IA », retirées le 18/12.
- Le « + » en pointillé sous le dernier nœud d'un pipeline: inutile, retiré (on ajoute avec le + d'un nœud).
- « Enregistrement… » écrit en toutes lettres dans un en-tête: faisait passer le titre à la ligne, remplacé par une icône.
- Un champ dans un cadre (recherche « Ajouter un agent »): un champ = un seul cadre, l'icône dedans.
- Un téléphone « app native » à part (fond plein bord à bord, en-têtes à gros titre, boutons ronds, styles propres): refusé le 19/12, le téléphone reprend les cartes et les familles du bureau.
- Le mode téléphone (`data-device='phone'`: barre d'onglets en bas, cibles de 44 px, texte 15 px, gros « + »): « hideux », retiré le 19/12 au profit du responsive du bureau.
- Trois hauteurs dans l'en-tête de session (onglets, `+0 −0`, clé en tag) et 18 px entre ses lignes: « pas pro », remplacés par une seule forme de pastille le 19/12, puis par une seule bande d'état le même soir.

## 8. Dettes connues (à nettoyer sans changer le rendu)
- Rayons et graisses écrits en littéraux (5, 7, 10 px; 500 à 650) au lieu de tokens: créer `--radius-control: 7px`, `--radius-item: 6px` et remplacer.
- Hauteurs de champs qui varient selon le contexte (24, 26, 28, 32, 44 px): à ramener à 28 et 32.
- Sélection: `.075` presque partout, mais `--panel-selected` dans le rail et la liste, `.06` sur les rangées des pipelines.
- Règles écrasées restées dans `redesign-focus.css` (rail à 3.25rem, `order: 10` de l'en-tête, titre des réglages à 1.125rem, soulignement accent des onglets du panneau, rayon `.375rem` des rangées de pipelines): à supprimer.
- Tuiles internes tantôt `--float-node`, tantôt `--float-work` (boîtes de l'éditeur d'agent).

## 9. Vérifier
- Une copie de test tourne sur **un port à part** (jamais le 4848, le vrai Atrium de Julien) avec **son propre `OFFICE_DIR`** temporaire; l'UI Vite est servie sur un autre port en hot reload. Le port change d'une session à l'autre (4949 et 5174 ont servi): le choisir libre, ne jamais reprendre celui d'une autre copie. Sur le serveur de test: ne lancer aucune session ni pipeline, ne cliquer ni Lancer, ni Envoyer, ni Répondre, ni Go, ne changer aucun réglage.
- Captures: un script Playwright avec `chrome-headless-shell` (jamais Chrome headless), viewport 1440 × 900, `deviceScaleFactor: 2`, qui ouvre `/pair?secret=…` puis passe en Focus, et injecte de faux états par `useSessions.setState` (question, permission, fil complet). Les scripts de la session du 18/12 sont dans `~/Futur/open-space-pro-maquettes/outils-captures/` (`fake.js`).
- Planches: `docs/design/planche.html` (familles) et `docs/design/pages.html` (pages, à partir de `design/pages/*.png`) sont des pages autonomes (police et icônes à côté). Après un changement de famille, mettre à jour `planche.html`, refaire les captures des pages touchées, puis rendre les deux en PNG (`chrome-headless-shell`, largeur 1600, `deviceScaleFactor: 2`, page entière) vers `planche-familles.png` et `planche-pages.png`, et les regarder.
- Avant de rendre: `npm run check`, `npx biome lint server src shared desktop scripts`, `npm test`.

## 10. Reste à faire
- Le navigateur et la page Pages, avec un vrai site.
- La puce des shells en fond, jamais vue à l'écran.
- Les dettes de la section 8.
