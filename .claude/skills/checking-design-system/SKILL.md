---
name: checking-design-system
description: À utiliser avant d'ouvrir ou de merger une PR d'Atrium qui touche à l'interface (src/command, src/design, src/i18n) ou à docs/DESIGN.md. Vérifie que le code suit le design system (tokens, familles, tons, grille, icônes, textes) et que DESIGN.md dit encore la vérité.
---

# Revue du design system d'Atrium

`docs/DESIGN.md` est la référence : lis-le en entier avant de juger, puis les tokens de `src/design/tokens.css`. Relis le diff de la branche (`git diff origin/main...HEAD -- src docs/DESIGN.md`).

## 1. Ce que la machine vérifie

Lance `npm run orphans`, qui fait partie de `npm run check`. Il remonte trois sortes d'oublis :

- un composant exporté qui n'est affiché nulle part. C'est typiquement un point de montage perdu à un merge.
- un texte jamais lu ;
- une classe `cp-` que rien ne stylise.

Un oubli se corrige : on supprime, ou on branche. Une exception ne va dans `scripts/orphans-allow.json` qu'avec sa raison.

## 2. Tokens et tons

- Aucune couleur littérale hors de `src/design/`, aucun style en ligne dans `src/command/`.
- Les tons d'état (`--tone-work`, `--tone-reply`, `--tone-permission`, `--tone-peer`, `--tone-error`…) ne servent qu'à dire un état. Une marque, un fournisseur ou une catégorie prend ses propres tokens (sur le modèle des `--brand-*`), sinon on confond « Gemini » et « au travail ».
- L'ambre de « attend toi » est réservé à ce qui attend vraiment l'utilisateur. Un bandeau qui informe reste neutre.
- Les espacements sont des multiples de `.125rem`, et les tailles, rayons et ombres viennent des tokens.

## 3. Familles

Chaque élément appartient à une famille de DESIGN.md, avec une seule forme par famille : tag, badge, pastille de compte, bandeau, carte de notification, segmenté, menu, rangée de réglage…

- Un nouvel élément rejoint une famille existante telle qu'elle est.
- Sinon, la PR déclare une nouvelle famille dans DESIGN.md.
- Un tag qui prend un fond coloré n'est plus un tag.
- Un segmenté porte de 2 à 6 options courtes. Au-delà, ou si un libellé peut être long (un nom choisi par l'utilisateur), il faut une liste. Un libellé coupé prend « … » et un `title`.

## 4. Icônes et textes

- Les icônes passent par `src/command/Icons.tsx` : Lucide, ou `brand()` pour un vrai logo, repris d'une source dont la licence est citée. Pas d'emoji, pas d'icône générique quand le vrai logo existe.
- Chaque texte existe en FR et en EN, sans texte en dur dans un composant (unités comprises, comme « min »). Le pluriel passe par `plural`.
- Typographie FR du dépôt : une espace avant « ; », « … » plutôt que « ... », « Clé API ».
- Un même objet garde le même nom partout : une valeur par défaut ne s'appelle pas « Celui de Codex » à un endroit et « Celui de l'agent » à un autre. Un même mot ne désigne pas deux choses côte à côte (« Agents » pour les rôles et pour les CLI).

## 5. Accessibilité

- Un bouton qui n'a qu'une icône porte un `aria-label`, et le focus reste visible.
- Le contraste est d'au moins 4.5:1, y compris pour une pastille sur son propre ton.
- Une aide n'est jamais seulement dans un `title`, que ni le clavier ni un lecteur d'écran n'atteignent.
- Une option indisponible reste visible et grisée, avec sa raison : elle ne disparaît pas sans un mot.

## 6. DESIGN.md dit la vérité

Quand la PR change un comportement décrit dans DESIGN.md, elle met DESIGN.md à jour dans le même commit. Cherche les contradictions entre DESIGN.md, les commentaires CSS et les tests qui lisent le CSS (`src/design/*.test.ts`). Quand ils ne disent pas la même chose, le code et son test font foi : corrige le texte.

## 7. Voir pour de vrai

Ouvre chaque écran touché dans ton propre navigateur, sur une copie de test, jamais dans l'Atrium en cours :

- port à part (pas 4848) et `OFFICE_DIR` temporaire ;
- en 1440 × 900 et en 390 × 844 ;
- dans chaque état : vide, chargé, long texte, plusieurs comptes, aucun agent.

Regarde les débordements, les éléments qui sautent ou disparaissent, les titres coupés.

## Ce que tu rends

Une liste triée par priorité (haute, moyenne, basse). Pour chaque point, donne :

- `fichier:ligne` ;
- ce que dit DESIGN.md, en citation courte ;
- ce que fait le code ;
- le correctif ;
- la capture, s'il y en a une.

Pour une zone conforme, une ligne suffit.
