# Référence des valeurs, interface d'Atrium (mode Focus flottant, bureau)

Section 0 revue le 20/12. Sections 1 à 13: relevé du 18/12/2026, avant le nettoyage du 19/12 (alphas `.06`/`.075`/`.11` devenus `--tint-2`/`--tint-3`, rayons 7 et 10 devenus 8 et 12, graisses 550 et 650 devenues 500 et 600, badge d’état devenu point + texte, accent neutre, tokens `--tint-*` et `--shade-*`, rayons 6, 8, 12 px, texte 11 à 20 px, Geist, plus de pixel art ni de salle): en cas de doute, `DESIGN.md` (section 4) et le CSS font foi. Les numéros de ligne vieillissent: chercher le sélecteur. Lire `../DESIGN.md` d'abord.

Scope: `.cp-app[data-mode='focus'][data-view]`. Lignes = `src/design/…`. F = redesign-focus.css, C = components.css, T = tokens.css, L = redesign-launcher.css, P = redesign-pipelines.css, A = redesign-automata.css, D = redesign-dashboards.css, S = redesign-settings.css.
Les règles de F:356+ gagnent sur F:1-340 et C (spécificité + ordre). Valeurs marquées `~` = calculées (color-mix), pas lues.

## 0. Tokens littéraux

### Échelles (revu le 20/12 dans le CSS)
| Échelle | Valeurs |
|---|---|
| Texte (T:--text-*) | 2xs .6875rem=11px, xs .75rem=12, sm .8125rem=13, md .875rem=14, lg 1rem=16, xl 1.25rem=20. Littéraux restants: .9375rem (15, titres d'en-tête) et .78125rem (12,5, deux fois) |
| Graisses | regular 400, medium 500, semibold 600, bold 600. Littéraux restants: `550` trois fois |
| Espaces | space-1 .25rem(4), 2 .5rem(8), 3 .75rem(12), 4 1rem(16), 5 1.5rem(24), 6 2.5rem(40); grille de 2 px |
| Rayons tokens | sm 6px, md 8px, lg 12px (= --float-radius). xs 4px et xl 16px restent pour de rares cas (champ du lanceur, cases à cocher) |
| Teintes | --ink (255 255 255, inversé en Clair); --tint-1 4 %, -2 7 %, -3 11 %, -4 20 %; --shade-1 18 %, -2 30 %, -3 50 % de noir; --knob #ececee, --knob-off #c9cace |
| Hauteurs | 24 px (petit, choix segmenté), 28 px (boutons, items, champs de réglage, contrôles d'en-tête de page), 32 px (champs de modale), 36 px (bouton de création en barre latérale). Tokens anciens: --control-height 2rem, --badge-height 1.5rem, --count-height 1.25rem, --pill-height 2.5rem |
| Bordure | --border-width 1px |
| Police | --font-ui 'Geist Variable', system-ui…; --font-mono ui-monospace, SF Mono… |

### Palette « classic » (défaut)
- **Relevé du 18/12 (périmé): accent `#9aa8ff`.** Depuis le 19/12 l'accent par défaut est neutre: `--color-accent: #e8e8ea`, texte `#111113` (bloc `:root` de `tokens.css`). Les autres valeurs de cette liste (`-soft`, `--color-focus`) sont à relire dans le CSS.
- Pas redéfini par le mode focus. Redéfini seulement par `:root[data-window-style=…]` (T:216 nightowl #82aaff, 253 #61afef, 290 #2f81f7, 327 #a6e22e, 368 #5ff08f, 394 #e58f78, 421 #cba6f7, 458 #bd93f9, 495 #7aa2f7, 532 #88c0d0, 569 #fabd2f, 606 #c4a7e7, 633 = classic en preview) et par `custom-style.ts:46` (style custom: `--color-accent` = style.accent, `-text` auto, `-soft` alpha .24). Valeur par défaut `preferences.windowStyle: 'classic'` (state/sessions.ts:614).
- Texte: `--color-text #e7e9ec`, `--color-text-muted #8a9099`, `--color-text-secondary` = mix(text 60%, muted) ~`#c2c5cb`, `--color-text-faint` = mix(muted 70%, bg) ~`#646971`.
- Base: bg #0d0f13, surface #14171d, surface-sunken #0a0c10, surface-raised #1b1f26, border #252a33, border-strong #2f343e.
- Tons: permission #ffb866 (soft #3a2812), reply #6fdc9b (soft #12301f), work #8cc2ff (soft #12263d), error #ff8f8a (soft #3a1614), idle #a0a5b3 (soft #1d2333), peer #f29bd2, compact #c9a6ff. Diff add #6fdc9b / remove #ff8f8a.
- Verre: --glass-rgb 16 18 23, --glass-dense-rgb 27 30 37, --glass-edge rgb(255 255 255/.10), --menu-solid rgb(27 30 37).
- `--panel` = rgb(16 18 23) (#101217). Dérivés (C:~4084): active ~rgb(21 23 28) (blanc 2%), input ~(3%), line ~rgb(26 28 32) (4%), bubble (5%), raised ~rgb(24 26 31) (3.5%), divider ~rgb(38 39 44) (9%), selected ~rgb(35 37 42) (8%), edge ~rgb(50 51 56) (14%), sunken ~rgb(12 14 17) (noir 25%).

### Variables flottantes (F:278-287, F:356-358)
Chaque surface vaut `var(--theme-x, repli)`: `themeVariables` (`themes.ts`) pose toujours les `--theme-*`. Replis:
| Var | Repli | Rôle |
|---|---|---|
| --float-floor | #08080a | sol |
| --float-nav | #0f1013 | rail, liste, barres latérales |
| --float-work | #17181b | cartes de travail, fenêtres de dialogue |
| --float-head | #1b1c20 | en-têtes de carte |
| --float-head-active | mix(head 97 %, encre) | en-tête de la carte active |
| --float-field | #1f2024 | champs, menus, popovers, notifications |
| --float-canvas | #141518 | panneau de droite, code, canevas |
| --float-node | #1b1c1f | tuiles plates |
| --float-edge, --float-nav-edge | --theme-edge, sinon --tint-2 | bord des cartes |
| --float-line | --theme-line, sinon --tint-3 | bord des menus et champs |
| --float-gap | .5rem | le seul gap |
| --float-radius | --radius-lg (12px) | cartes et menus |

## 1. Surfaces et cadre
Grille `.cp-app` : `grid-template-columns: 3.5rem minmax(0,1fr)`, bg --float-floor (F:367). (F:262/267 disaient 3.25rem: **mort**, écrasé par F:367/369.)

| Élément | Valeurs | Réf |
|---|---|---|
| Rail `> .cp-header[data-rail]` | width 3.5rem, padding .5rem 0 .5rem .5rem (= gap), bg none, border-right 0, colonne, gap .5rem, justify space-between | F:369, 262-268 |
| Blocs du rail `.cp-header__where` / `__tools` | padding .25rem, bg #0f1013, border 1px rgb(255 255 255/.05), radius .625rem, colonne gap 2px | F:370, 269 |
| Contenu `.cp-main` | padding .5rem, gap .5rem, bg none | F:372 |
| Liste `.cp-list` | bg #0f1013, border 1px .05, radius .625rem, overflow hidden, padding 0; largeur `--list-width: var(--list-chosen, 16.75rem)` (≥60.01rem) | F:373, 334-335 |
| Carte de session `.cp-detail` | bg #17181b, border 1px rgb(255 255 255/.08), radius .625rem, box-shadow inset 0 1px 0 rgb(255 255 255/.04), overflow hidden | F:374 |
| En-tête de carte `.cp-detail__head` | bg #1b1c20 (actif multi: #1e1f23), padding-block .625rem, padding-inline 1rem (C:474), border-bottom 1px (C `--panel-line`), align-items flex-start, container `head/inline-size` | F:375, 394, 849, 738; C:474 |
| Carte active en multi (`.cp-stack:not([data-count=1])`) | border-color color-mix(accent 50%, transparent) ; inactive: nom/titre opacity .6 | F:376-377 |
| Launcher | = cp-detail (bg #17181b, bord .08, radius .625rem, inset .04) | F:378 |
| Champ `.cp-composer` | margin 0 1rem 1rem, padding 0, bg #1f2024, border 1px rgb(255 255 255/.11), radius .625rem; focus-within border .18 | F:395-396 |
| Actions du composer | gap .5rem, padding .375rem .5rem .5rem; tools gap .25rem; textarea padding .6875rem .875rem .25rem, 0.875rem/1.375rem | L:436-439 |
| Panneau droit `.cp-detail__split > .cp-work` | border-left 1px rgb(255 255 255/.06), bg #141518 (--float-canvas); tabs min-height 2.75rem, padding 0 .5rem, border-bottom .06 | F:564-565 |
| Titre carte (h2 nom session) | .875rem (C:4131), weight 600 (C:3982) | C |
| Nom session dans liste | .8125rem weight 600 | F:324, 336 |

Redimension liste: poignée `right: calc(-5.5px - .25rem)`, trait 2px (F:763-764).

## 2. Boutons
**Règle unifiée** F:474-487: sélecteur `.cp-button:not(.cp-list__new, .cp-tune__chip, .cp-header .cp-button, .cp-pipes__new, .cp-dashboards__create, .cp-pipes__create)`. Hors exclusions → valeurs ci-dessous. Modales: même jeu recopié sur `dialog.cp-modal .cp-button` (F:813-821).

| Variante | Valeurs |
|---|---|
| Défaut (secondaire) | min-height 1.75rem (28), height auto, padding 0 .625rem, gap .375rem, border 0, radius .4375rem (7), bg rgb(255 255 255/.06), box-shadow inset 0 0 0 1px rgb(255 255 255/.08), color --color-text, font .75rem / 550. Hover bg .09. disabled opacity .4. Icône .875rem |
| Primary `[data-variant=primary]` | bg --color-accent (#9aa8ff), box-shadow inset 0 1px 0 rgb(255 255 255/.25), color #0d1230. Hover bg color-mix(accent, white 8%). disabled: opacity 1, bg .06, shadow none, color muted. kbd dedans: bg rgb(0 0 0/.08), inset 1px rgb(0 0 0/.14) |
| Quiet | bg none, shadow none, color text-secondary; hover bg .06 + color text |
| Danger (`data-variant=danger` ou `data-tone=danger`) | bg color-mix(--tone-error 12%, transparent), shadow none, color #ff8f8a; hover 18% |
| Small `[data-size=small]` | min-height 1.5rem (24), padding 0 .5rem, radius 6px, font .71875rem |
| Pressed `[aria-pressed=true]:not(primary)` | box-shadow inset 1px color-mix(accent 50%), color accent |
| Icône seule `.cp-icon-button` | base 2rem carré (C:263: --control-height), radius 8px, bg transparent, color muted; hover bg surface-raised; aria-pressed color accent; `data-size=small` 1.75rem. Dans panneaux focus: 1.75rem, radius 6px, icône .875rem (F:576-577, 671, D:189, P:318). `[data-variant=outlined]` en focus: border 0, inset 1px .08, bg .06 (F:488). Dans composer: 1.75rem (var control-height) |
| Taille 24/28/32 | 24 = small (1.5rem); 28 = défaut (min-height 1.75rem); 32 = `--control-height` (icon-button base, boutons du rail hors règle, chips composer hors) |
| Permission / go actions | `.cp-permission__actions .cp-button`, `.cp-pipes__goactions .cp-button`: height/min-height --control-height (2rem), padding 0 .75rem, radius 8px, .8125rem/500 (primary 600); non-primary: border 1px --color-border (#252a33), bg transparent, hover surface-raised (F:245-248). **Écrase la règle unifiée (valeurs 2rem, pas 1.75rem)**. Dans cp-detail le 3e bouton: bg none, shadow none, secondary (F:470) |
| Exclus (autres styles) | `.cp-list__new` (F:305: height 2rem, margin 0 .5rem .375rem, padding 0 .5rem, gap .5625rem, radius 8px, bg none, color text-secondary .8125rem/550, hover mix(text 4.5%), actif launcher ouvert: --panel-selected); `.cp-pipes__new`/`.cp-dashboards__create` (F:259, P:292: height 2rem, margin 0 .5rem .375rem, padding 0 .5rem, gap .5625rem, .8125rem/500, hover/pressed surface-raised); `.cp-pipes__create` (dashed, centre); `.cp-tune__chip` (L:1-6, 442: height/min 1.75rem dans composer, padding 0 .5rem, gap .375rem, .8125rem/500, border transparent bg transparent, hover/expanded bg surface-raised #1b1f26, color text-secondary→text); `.cp-header .cp-button` (rail, 2.25rem carré, F:274) |
| Envoyer `.cp-composer__send` | 1.75rem carré (var control-height dans composer), radius .4375rem, bg accent, color accent-text, icône 1rem stroke 2.25; disabled bg text 8%, color faint; stop = bg text, color bg (L:269-278, 440) |
| Réponses dans liste `.cp-list__answers .cp-button` | min-height 1.375rem, padding 0 .5rem, radius 5px, bg .045, inset 1px .07, .71875rem/500, last-child (icône) 1.375rem carré (F:490-494) |
| Compact hint bouton | height 1.5rem, padding 0 .5rem, radius .375rem, .75rem/600, bg color-mix(currentColor 12%) (L:430) |
| Chip pipelines head launch | height 1.75rem, padding 0 .75rem 0 .625rem, radius .4375rem, 600 (P:310) |

Transitions base: 140ms cubic-bezier(.2,.7,.3,1). `:active` translateY(1px) (C:256).

## 3. Segmenté
`.cp-segmented` (F:711-722). Base C:296-305: inline-flex gap 2px padding 3px border 1px radius 8px bg surface-sunken.
| Focus | Valeurs |
|---|---|
| Conteneur | gap 1px, padding 2px, border 0, radius .4375rem (7), bg rgb(0 0 0/.25) |
| Bouton | min-height 1.5rem, padding 0 .5rem, radius 5px, .75rem/500 (small: padding 0 .4375rem, .6875rem) |
| Actif (`aria-pressed|selected|checked=true`) | bg rgb(255 255 255/.075), box-shadow none, color --color-text |
| Hover | color text (base) |
| Variantes même look | onglets entête carte `.cp-detail__head .cp-tabs__list` (F:401-409: bg rgb(0 0 0/.2), padding 2px, gap 1px, radius .4375rem; bouton 1.5rem haut, min-w 1.625rem, padding 0 .3125rem, radius .3125rem, icône .9375rem, actif bg .075, couleur muted→text); tab question (F:458-460: bg .25, bouton 1.5rem, .75rem, radius 5px, actif .075); `.cp-tune__modes` (F:509-511: margin .125rem .25rem .25rem→(.125 .5 .375 rem après F:769), bouton 1.5rem radius 5px .75rem, actif .075); `.cp-browser__lanes` (F:617-619: bouton 1.5rem, .71875rem, radius 5px); `.cp-pipes__views` (P:288-291: padding 2px, gap 2px, radius .5rem, bg rgb(255 255 255/.04), bouton 1.75rem .8125rem/500 radius .375rem, actif .075); `.cp-pipes__switch-view` (P:307-309: 1.5rem, .78rem/500, padding 0 .625rem, radius .3125rem); inspecteur `.cp-pipes__tabs` (P:381-383: 1.5rem, .75rem/500, radius 5px, actif .075); rail mode `.cp-header__mode` (F:294-297: padding 2px, radius .5rem, bg rgb(0 0 0/.25), boutons 2rem carrés radius 8px, actif bg --panel-selected + color text, inactif icône opacity .55; ligne F:371 le met à rgb(255 255 255/.04) dans le bloc flottant) |
| Onglets du panneau droit `.cp-work__tabs` | bouton height 1.75rem, padding 0 .5rem, radius 6px, .75rem/500, muted; hover bg .04 + text; actif bg .075 + text (F:565-571). **L'ancien soulignement accent (F:85-91) n'existe plus en focus** |
| Filtres automates `.cp-autos__tabs button` | height 1.75rem, padding 0 .5rem, radius 6px, .75rem; hover .04; actif .075 (A:203-206); badge `check` = pastille 0.9375rem permission 16% |
| `.cp-pipes__choices` (run) | non surchargé en focus: grid, padding 3px, boutons 1.625rem, .75rem/550, actif surface-raised + inset 1px border-strong (P:97-100) |

## 4. Interrupteur, kbd, badges, tags, compte
| Composant | Valeurs |
|---|---|
| `.cp-switch` (F:518-522) | 1.625rem × 1rem, border 0, radius .5rem, bg rgb(255 255 255/.12); thumb .75rem à 2px/2px, #c9cace. Checked: bg accent, thumb translateX(.625rem) #fff. Idem `.cp-tune__switch input` (F:559-562, translate .625rem) et modale (F:827-830). Base (hors focus) 2.5rem×1.5rem. Dans menus `.cp-detail__menu-switch`: scale(.85) (F:77, 522 transform none) ; autos row switch scale(.85) (A) |
| `.cp-kbd` (F:425) | min-width 1.125rem, height 1.125rem, padding 0 .3125rem, border 0, radius 4px, bg rgb(255 255 255/.04), shadow inset 0 0 0 1px .1 + inset 0 -1px 0 .07, color text-secondary, .6875rem/500. Dans `.cp-list__new`: variante ghost (F:312: border 1px --panel-divider→--panel-edge, bg none, shadow none, color muted, min-width 0). Touches question 1-9: `.cp-kbd.cp-question__key`, caché par défaut (F:430), `inline-flex` en focus; actif (option pressed) bg accent, shadow none, color accent-text (F:451) |
| `.cp-badge` | base C:306: 1.5rem haut, padding 0 .5rem, radius 999px, .75rem/700, bg `--badge-soft`, color `--badge-text`, point 0.5rem. **En focus desktop (F:835-848)**: bg none, padding 0, border 0, radius 0, gap .375rem, .75rem/500, **point seul 0.875rem × 0.875rem** (`::before` 6px), `.cp-badge__label` masqué (clip 1px). Dans titre carte (F:416-418): height auto, point 6px; `work`: pas d'animation, halo box-shadow 0 0 0 3px color-mix(currentColor 18%) |
| Tons `[data-tone]` (C:312-316) | permission #ffb866, reply #6fdc9b, work #8cc2ff, error #ff8f8a, idle #a0a5b3 (+ `--tone`) |
| `.cp-tag` (F:419) | height 1.125rem, padding 0 .375rem, gap .3125rem, radius 4px, .6875rem/550, bg/bord accent-soft (base) ; tag dans entête carte (F:381, 420): height 1.125rem (F:420 écrase 1.375rem F:381), padding 0 .25rem 0 .375rem, gap 0, radius 5px→4px, `.75rem`→.6875rem; croix: width 0 puis .875rem au hover/focus; tag vide: bg none, border 0, color muted, opacity .8 |
| Pastille de liste `.cp-list__tag` | height 1.125rem, padding 0 .375rem, radius 4px, .71875rem/500 (F:329) |
| `.cp-list__waiting` | min .9375rem carré, padding 0 .25rem, radius 5px, bg accent 16%, color accent, .625rem/600 (F:423) |
| `.cp-pipes__live` | height 1.125rem, padding 0 .375rem, radius 4px, .6875rem/550, point 5px; ton work (permission si asking, error si failed) bg color 16% (F:421, P:18-19, 205) |
| `.cp-header__room-count` | min-width .9375rem, height .9375rem, padding 0 .25rem, radius 5px, bg #2a2b30, color #d4d5d9, .625rem/600, ring 2px #0f1013 (actif #1d1e22); `[data-hot]`: bg accent color accent-text (F:412-414). Point `data-news`: 7px, ring 2px (F:415) |
| `.cp-account__badge` (C:3724) | 1.5rem rond, .75rem/700, bg tone-reply-soft #12301f / color #6fdc9b; `[data-main]` bg accent-soft color accent; `[data-inherit]` border 1.5px dashed. En focus: box-sizing border-box, padding-bottom 2px, line-height 1 ; chip composer: 1rem, font .5625rem (L:443); chip launcher 1.25rem; réglages ligne 2.25rem; translate 0 -1px dans tune chip / pick trigger (F:745-746) |
| Pastille d'état fichiers `.cp-change__status` | 1rem, radius 4px, .625rem/650, bg tone 12% |
| Pastilles PR `.cp-work__pr-fact` | height 1.125rem, padding 0 .375rem, radius 4px, 550, bg .05; checks success/failure bg tone 12% |
| Failed (action / sous-agent) | height 1.125rem, padding 0 .375rem, radius 4px, bg error 12%, .6875rem/550 |
| Chips entête (`.cp-branch-pill`, `.cp-changes-chip`, `.cp-pr--pill`, `.cp-plan > summary`) | F:688: height 1.5rem, padding 0 .4375rem, radius 6px, bg rgb(255 255 255/.05), inset 1px .07, color text-secondary, .71875rem/500, hover bg .08; nom branche mono .6875rem/500 |

## 5. Menus et popovers
Groupe (F:496): `.cp-detail__menu, .cp-pick__menu, .cp-tune__panel, .cp-composer__commands, .cp-person__panel, .cp-folder__panel`: border 1px rgb(255 255 255/.11), radius .625rem, bg #1f2024, box-shadow 0 16px 40px rgb(0 0 0/.55), 0 2px 6px rgb(0 0 0/.3).
| Élément | Valeurs |
|---|---|
| `.cp-detail__menu` (C:1031; F:497-502) | min-width 15rem, padding .25rem; item min-height 1.75rem, padding .25rem .5rem, radius 6px, .78125rem, hover/focus-visible bg .06, icône .875rem muted; séparateur hr / `.cp-detail__separator` height 1px, margin .25rem -.25rem, bg .07; danger: couleur #ff8f8a |
| `.cp-tune__panel` (L:14; F:503-516, 765-769) | width 21rem, padding 0; main padding .25rem gap 0; sections séparées par border-top .07, titre `.cp-tune__heading` .6875rem (padding .5rem .5rem .25rem); items (compte, modèle, row) min-height 1.75rem, padding .25rem .5rem, radius 6px, .78125rem; hover/aria-checked bg .06; slider effort: piste 2px rgb(255 255 255/.1), thumb .75rem #ececee; switches: min-height 1.75rem, padding 0 .5rem, radius 6px, hover .04 |
| `.cp-pick__menu` (L:118; F:515-516) | width 26rem (who 24rem), padding .5rem, gap .5rem; option min-height 1.75rem, radius 6px, `data-active` bg surface-raised (base); heading .6875rem |
| Listes `/` et `@` `.cp-composer__commands` (F:702-709) | padding .25rem; li min-height 1.75rem, padding .375rem .5rem, radius 6px, .78125rem; `data-active=true`: bg rgb(255 255 255/.07), color text, **box-shadow inset 2px 0 0 accent**; strong 600; description .71875rem muted; face 1.5rem radius 4px; icône chemin .875rem |
| `.cp-account__menu` / quota details | non surchargés en focus: base C (width 19rem, glass-strong); rail: left calc(100% + .5rem), bottom 0 (F:288) |
| Palette ⌘K (`dialog.cp-modal[data-look=palette]`) | largeur `min(42rem, 100vw-1.5rem)`, overflow hidden, padding 0 ; input: min-height 0, radius 0, bg none, shadow none (F:833) ; champ `.cp-find__field` padding .75rem 1rem border-bottom 1px; filtre actif bg --selected #eef1fa color #11142a (C:2258) ; **résultat actif palette base C:1385 = bg accent + accent-text** (non vérifié si surchargé ailleurs). Bouton recherche du rail: 2.25rem carré |
| Menu notes quota/mods/background | `.cp-background__panel` position fixed, width min(32rem, 100vw-1rem), bg --menu-solid (F:352) |

## 6. Champs
Base (C:276-282): padding .5rem .75rem, radius 8px, border 1px #2f343e, bg #0a0c10, color text; placeholder faint; hover border mix; focus-visible: outline 3px accent-soft + border accent. select: height 2rem, chevron à droite (C:4618).
Focus: **aucune règle globale**: seulement des contextes. Exclusion `:not([type=checkbox],[radio],[range],[color])` (color absent de la base C:276 qui n'exclut pas color, exclu seulement dans ces règles).
| Contexte | Valeurs | Réf |
|---|---|---|
| Réglages `.cp-prefs__row-control` | height 1.75rem, border 0, radius .4375rem, bg #1f2024, inset 1px rgb(255 255 255/.11), .78125rem; min-width 15rem (settings__main/pipes__detail) puis 11rem (`.cp-settings`, F:760 gagne) | F:542, 736, 760 |
| `.cp-teams__fields`, `.cp-mod-form` | min-height 1.75rem, height 2rem (input/select), textarea padding .625rem .75rem line-height 1.6, .78125rem | F:714-716 |
| Modales | min-height 2rem, radius .4375rem, .78125rem, bg #1f2024, inset .11 | F:825 |
| Inspecteur pipelines | min-height 2rem, idem | P:384 |
| Adresse navigateur | height 1.75rem, padding 0 .625rem, .75rem | F:615 |
| Réponse question "autre" | height 1.5rem, padding 0 .5rem, radius 5px, bg rgb(0 0 0/.18), inset .07, .75rem | F:454 |
| Gocard (pipelines) | min-height 2rem, radius 6px, bg rgb(0 0 0/.18), .78125rem | P:333 |
| **Focus (tous ces champs)** | outline none, box-shadow inset 0 0 0 1px color-mix(accent 60%, transparent), 0 0 0 3px color-mix(accent 14%, transparent) | F:543, 717, 826… |
| Search listes (`cp-resume__find`) | height 1.625rem, radius .375rem, bg rgb(255 255 255/.035), .78rem, sans bordure | L:412 |
| "Décrire" pipelines `.cp-teams__describe` | min-height 2.75rem, padding 0 .875rem, bg #1f2024, border 1px .11, radius .625rem; focus-within border .18 (panel: 2.5rem, padding 0 .75rem) | P:353-371 |
| Tag input tête | height 1.375rem, min-width 7rem, radius 5px, .75rem, bg text 4% (F:389) |
| range | base 14px thumb; focus tune: 2px piste, 0.75rem thumb |

## 7. Fil
| Élément | Valeurs | Réf |
|---|---|---|
| `.cp-feed` | padding .75rem 1rem (C:1055), item .8125rem | C |
| Message user | bg #1f2024, border 1px .07, radius `.625rem .625rem 4px .625rem` (queue bas-droite), max-width 90%, align end, padding .5rem .75rem (C:1157) | F:524 |
| Message assistant | base C:1158: bg rgb(255 255 255/.06), bord 1px #252a33, padding .5rem .75rem, radius 12/12/12/6; **non surchargé en focus** (valeur ambiguë: peut dépendre d'une règle C plus bas non lue) | C:1158 |
| `.cp-feed__who` | .6875rem/600, muted, line-height 1.4 | F:651 |
| Ligne d'action `.cp-act` | min-height 1.625rem, gap .5rem, .8125rem muted ; target mono .75rem; target focus weight 400 secondary; icône .9375rem, running color permission (spin), failed error | C:3893-3902, F:529-532 |
| Résumé action | result/added/removed .6875rem tabular | F:530 |
| Sous-agent | `.cp-feed__agent`: height 1.625rem, padding 0 .375rem 0 .25rem, gap .5rem, radius 6px, bg none, .8125rem, hover bg .05; nom 600 text; face radius 4px; échec = badge error 12% | F:640-645 |
| Peer | gap .375rem, padding .625rem .75rem, bord .07, radius `.625rem .625rem .625rem 4px`, bg #1b1c1f, **inset 2px 0 0 color-mix(--tone-peer 55%)**; nom .75rem/600, texte .8125rem | F:654-658 |
| Fichier `.cp-file` | min-height 3rem, padding .375rem .75rem .375rem .375rem, gap .625rem, radius 8px, bg #1b1c1f, inset .07 (hover .14); icône 2.25rem radius 6px (glyphe 1rem); nom .8125rem, meta .6875rem; missing: bg none inset .05 | F:660-666 |
| Artefact `.cp-artifact` | padding .375rem, radius 8px, bg #1b1c1f, inset .07; preview radius 5px; bar min-height 1.75rem; titre .8125rem | F:667-671 |
| Shell | commande .75rem, `$` muted/500, code 500; sortie bg #141518 radius 8px inset .07 .71875rem/1.7 | F:673-678 |
| Branch-card | gap .375rem, padding .75rem, bord .07, radius .625rem, bg #1b1c1f, **inset 2px 0 0 color-mix(--tone 60%)** (quiet: none); titre .8125rem/600 icône .875rem; texte .75rem/1.5 ; ton ready/done reply, moved permission, failed error | F:680-686, C:2655 |
| PR (panneau droit) | padding .75rem, border-top 1px .06, radius 0, bg none (F:726 écrase F:693); fact pills ci-dessus; titre .8125rem | F:693-700, 726-727 |
| Code inline / bloc | inline: padding .0625rem .3125rem, radius 4px, bg .06, .85em; bloc radius 8px bg #141518 inset .07 | F:525-528 |
| Diff | table .71875rem/1.7 ; add/remove bg tone 9%, **inset 2px 0 0 tone 65%** sur 1ère cellule ; hunk bg .03 | F:631-639 |
| Turn failed | flex, error, weight 550 (F:217) |
| `cp-pending` (plan/todo) dans composer | padding 0 .75rem, border-bottom .065, head min-height 2.125rem, titre .78rem/500 | F:397-400 |
| Attachments | item 3.5rem, radius 8px, bg #1b1c1f inset .08; remove 1.125rem radius 5px bg rgb(0 0 0/.6) | F:838-845 |
| Compact hint | min-height 2.125rem, padding 0 .25rem 0 .75rem, bg permission 7% (high: error 7%), border-bottom 1px color 18-20%, .78rem | L:426-433 |

## 8. Question / permission dans le champ
Sélecteur F:437: `.cp-detail :is(.cp-question,.cp-permission):has(+ .cp-composer)`.
- gap 0, margin 0 1rem, padding .75rem .75rem .625rem, border 1px rgb(255 255 255/.11), **border-bottom 0**, radius `.625rem .625rem 0 0`, bg `linear-gradient(rgb(227 178 90/.045), transparent 4rem), #1f2024`, box-shadow none.
- Composer qui suit (`+ .cp-composer`): border-top-color .07, radius haut 0 ; idem focus-within (F:438-439). Salon: `.cp-salon__requests:has(+ .cp-composer)` pareil (P:330-331).
- Question: head `.cp-ask__head` .75rem muted gap .5rem, face 1.125rem radius 4px, margin-bottom .5rem; texte .875rem/600 line-height 1.4; hint .6875rem; options gap 0; option/autre: min-height 2rem, padding .3125rem .5rem, gap .625rem, radius 6px, bg none, color text-secondary; hover bg .04; pressed / filled bg .06 + color text; label .8125rem/500; description .75rem muted (ellipsis); marque ronde masquée, remplacée par kbd 1-9 (accent si choisi); foot static, gap .5rem, margin .5rem 0 0, status .6875rem; tabs (F:458); check répondue bg accent, inset 2px #1f2024; recap radius 6px bg .04; `.cp-question:focus` outline none (F:553).
- Permission: `__what` flex gap .5rem .75rem muted (strong 600 text); `__reason` .8125rem margin-bottom .5rem; `__detail` min-height 2rem, padding .4375rem .625rem, radius 6px, bg #141518, inset .06, .75rem/1.5; diff radius 6px; actions justify flex-start gap .5rem margin-top .625rem ; always .6875rem.
- Hors bloc (non collé au composer): C:338 `.cp-permission` padding .75rem radius 12px, bg surface-raised, bord permission 45%, shadow-raised.

## 9. Liserés (`box-shadow: inset 2px 0 0 …`, focus)
| Où | Couleur | Marque |
|---|---|---|
| Item actif `/` `@` (F:704) | var(--color-accent) | sélection clavier |
| Diff add / remove 1ère cellule (F:634-635) | diff-add/remove 65% | ligne ajoutée/supprimée |
| Message peer (F:654) | --tone-peer 55% | message d'une autre session |
| Branch-card (F:680) | --tone 60% (quiet: aucun) | état branche |
| Ligne automate courante `aria-current` (A:214) | accent | sélection ; **2px en focus (base 3px A:66)** |
| Automate en pause (A:201, 233) | --tone-permission 60% (+ inset 0 1px 0 .04 en A:233) | file en pause |
| Row autoboard base (C:4220) | accent 2px | non focus |
Aucun liseré sur les cartes de session, les messages assistant ou les listes de sessions (marquage actif par bg).

## 10. Modales (`:root[data-mode=focus] dialog.cp-modal`, @media (min-width:701px), F:787-834)
| Zone | Valeurs |
|---|---|
| Boîte | border 1px .11, radius .75rem (12), bg #17181b, shadow 0 24px 64px rgb(0 0 0/.6), 0 2px 8px rgb(0 0 0/.35); backdrop rgb(0 0 0/.55) + blur 2px; largeur base `min(34rem, …)` / wide `min(46rem,…)` (C:1364-1365) |
| Titre (`:not([data-look])`) | margin 0 -1.25rem, padding 1rem 1.25rem, border-bottom .06, bg #1b1c20, radius .75rem .75rem 0 0; `.cp-modal__title` .9375rem/650 |
| Corps | gap 1rem, padding 0 1.25rem 1.25rem |
| Pied `.cp-form__actions:last-child` | margin .25rem -1.25rem -1.25rem, padding .75rem 1.25rem, border-top .06; gap .5rem |
| `.cp-choices` | margin -.5rem -.5rem 0, gap 2px |
| `.cp-choice` tuile | grid 2.25rem / 1fr / auto, column-gap .875rem row-gap .125rem, padding .75rem, radius 8px, border 0, bg none; hover/focus-visible bg .05; strong .8125rem/600; description .75rem/1.45 muted. Icône: 2.25rem carré padding .5625rem, radius 8px, bg #1b1c1f, inset .08, glyphe 1.125rem; monogramme 2.25rem radius 8px; claude color #d97757 |
| Chevron | `::after` .4375rem carré, border-top+right 1.5px muted, rotate 45deg, opacity .7 (hover 1) |
| Contrôles internes | boutons/segmenté/champs/switch/kbd = mêmes valeurs que ci-dessus (voir §2-6) ; icon-button radius 6px |
| Base modale (C:1368) | redéfinit --color-surface rgb(255 255 255/.05), --color-border rgb(255 255 255/.07), border-strong .13 |

## 11. Pages
**Pipelines** (P:278-401)
| Élément | Valeurs |
|---|---|
| `.cp-pipes` | grid 16.75rem / 1fr, gap .5rem, bg none (base 19rem, F écrase) |
| Côté `.cp-pipes__side` | bg #0f1013, bord .05, radius .625rem, padding 0, gap 0 |
| Principal `.cp-pipes__main` | bg #17181b, bord .08, radius .625rem, inset .04, overflow hidden |
| Rangée `.cp-pipes__row` | margin 0 .5rem, padding .5625rem .625rem, radius .375rem (puis 8px P:316, ordre: P:316 est après P:294 donc **8px gagne**), border 0, gap .1875rem; hover .04; courant .06; titre .8125rem/600 color #d4d5d9 (courant text); note .78rem/1.45 muted ; meta gap .5rem, small .75rem muted; têtes 1.125rem |
| Head `.cp-pipes__head` | min-height 3rem, padding 0 .5rem 0 1.125rem, gap .75rem, border-bottom .065, bg #1b1c20; h2 .9375rem/650; meta .8125rem muted |
| Canvas | bg #141518, points radial rgb(255 255 255/.07) 1px, maille 1.25rem; nœud: radius .5rem, bg #1b1c1f, inset 1px .11 (largeur 13rem P:173); sélectionné inset 1px accent 70% + halo 3px accent 12% |
| Zoom/live panel | padding .25rem, gap 2px, bord .11, radius .625rem, bg #1f2024, shadow 0 16px 40px .45…; boutons 1.75rem radius 6px |
| Statut nœud `.cp-flow__status` | top -.5625rem, height 1.125rem, padding 0 .375rem, radius 4px, bg color-mix(--status 14%, #1b1c1f), .6875rem/550 |
| Vue flow (`data-view=flow`) | grid `1fr 22.5rem`, column-gap .5rem; head radius `.625 .625 0 0`; canvas radius `0 0 .625 .625`, bg #141518; **inspecteur en carte détachée**: bord .08, radius .625rem, inset .04, header min-height 3rem bg #1b1c20; padding-body .75rem .875rem 1.5rem gap 1rem (P:392-399, 369) |
| Inspecteur (hors flow) | width 22.5rem, border-left .06, bg #17181b; header min-height 2.75rem padding .375rem .5rem gap .5rem; face 1.5rem radius 5px; titre .8125rem; `.cp-flow__back` 1.75rem carré radius 6px (P:368) ; labels .75rem/600 |
| Liste d'équipes/agents | `.cp-agents__row` margin 0 .5rem, padding .4375rem .5rem, radius 8px; courant .06 |
| Agents page | main: padding 1rem 1.125rem 1.125rem, bord .08, radius .625rem, bg #17181b; box: bord .08, radius .625rem, bg #1b1c1f (F:718) ou #17181b (P:350) **(deux sources, la dernière P gagne si chargé après)** |
| Contenu prefs pipelines (`.cp-prefs__content`) | padding 1.5rem 1.5rem 2rem, gap 1.75rem, centré largeur min(100%, 48rem) |

**Automates** (relevé du 18/12, **périmé**: la page a été refaite le 19/12, commit ab4c78a; les valeurs ci-dessous ne valent plus. Source de vérité: `redesign-automata.css`, classes `.cp-autos*`, et la section « Automates » de `DESIGN.md`)
- `.cp-autos` gap .5rem, bg none; side et main = cartes #17181b bord .08 radius .625rem inset .04 (P:283). Side width 25rem (22rem <70rem). Main `gap .5rem, padding 0, sans bord` (A:225); head/filtres = cartes #1b1c20, min-height 3rem, padding 0 .5rem 0 1.125rem (filtres padding-left .5rem); h2 .9375rem/650, p .75rem.
- Stats: grille 4 col, gap .5rem, carte bg #17181b bord .08 radius .625rem, label .6875rem muted, valeur 1.25rem/650, small .6875rem. Table: radius .625rem, bg #17181b, row border-top .05, .78125rem; head row .6875rem bg #1b1c20; hover bg .03; courant .05 + liseré; icône 1.75rem radius 6px bg .04 inset .08 (large 2.25rem radius 8px). Prompt bg #141518 radius 8px inset .07 .71875rem mono. Facts: carte radius .625rem bg #1b1c1f, rows min-height 2rem border-top .06 .75rem; dans side: sans carte, bords haut/bas .06. Détail head min-height 3rem padding .75rem 1.125rem bg #1b1c20; actions padding .75rem 1.125rem bg #1b1c20 border-bottom .06. Runs: li min-height 2rem .75rem.

**Dashboards** (D:174-197)
- Même structure que pipelines: side #0f1013, main sans carte, head carte #1b1c20 min-height 3rem padding 0 .5rem 0 1.125rem radius .625rem; titre .9375rem/650; badge tête 2rem radius 8px.
- Rangée: min-height 2rem, padding .25rem .5rem, gap .625rem, radius 6px, .8125rem; hover .04; courant `aria-current=true` .075; badge 1.5rem radius 6px bg .04 inset .08; heading .6875rem/500 muted; count `data-chip` 1.125rem radius 4px bg .06 /550; point news 6px accent.
- Tuile `.cp-dashboards__tile`: bord .08, radius .625rem, bg #17181b, inset .04, `data-lit`: border accent 60%; head height 2.75rem padding 0 .5rem 0 .75rem bg #1b1c20 border-bottom .06; titre .8125rem/600; meta .6875rem.

**Réglages** (F:536-543, 724-784; S: base)
- `.cp-settings` padding `.5rem .5rem .5rem .5rem` (F:773 padding-left gap), gap .5rem; grille base 16rem / 1fr (S:4) ; side bg #0f1013 bord .05 radius .625rem; main sans carte (F:748), page max-width none padding 0 gap .5rem.
- Nav (S:20-35): bouton min-height 2.25rem, padding 0 .75rem, radius 8px, gap .75rem, .8125rem, secondary; hover bg surface; `aria-current=page` bg surface-raised #1b1f26 + icône accent. Titre groupe nav .75rem/550 faint. (**pas de style focus spécifique**: c'est le style base, valeurs non flottantes)
- Head: carte min-height 3rem, padding .625rem 1.125rem, bg #1b1c20, bord .08, radius .625rem; h2 .9375rem (F:751 gagne sur 1.125rem F:734, ordre: 751 est après) ; p .78125rem.
- Contenu en colonnes `columns: 2 24rem; column-gap .5rem`, items margin-bottom .5rem, break-inside avoid (F:754-755).
- Groupe `.cp-prefs__group`: carte bg #17181b, bord .08, radius .625rem, inset .04; titre min-height 2.5rem padding 0 1rem bg #1b1c20 border-bottom .06 .75rem/600 text-secondary; `__card` border 0; row padding .75rem 1rem, séparateur row .06; row-title weight 600; icône row 1.5rem? (`prefs__row-icon` radius 6px bg .04 inset .07).
- Usage tiles/cards: bg #17181b bord .08 radius .625rem; bar min-height 3rem bg #1b1c20.
- Rail `aria-pressed` (onglet principal): `.cp-header__tab` 2.25rem carré, inactive color muted, hover bg --panel-selected (~rgb(35 37 42)) + text, `aria-pressed=true` bg --panel-selected + text (F:274-278). Réglages = `.cp-header__settings.cp-icon-button[aria-pressed=true]` bg panel-selected (F:772). **Le rail n'utilise pas rgb(255 255 255/.075) mais --panel-selected**.
- Séparateur rail `.cp-header__tabs::before`: 1.25rem × 1px, margin .5rem 0, bg --panel-edge.

## 12. En-tête de session sur 2 lignes (F:738-744, 849-853)
`.cp-detail__head`: align flex-start, padding-block .625rem.
`.cp-detail__title`: flex, flex-wrap wrap, row-gap .5rem, min-height 1.75rem, `flex 1 1 auto`, align-content center.
- Ligne 1: badge (point 0.875rem seul) + h2 nom + tags (`.cp-detail__tags` flex 0 1 auto, overflow hidden) + `.cp-detail__controls` **order 2, margin-left auto**.
- Saut de ligne: `.cp-detail__title:has(> .cp-detail__line > *, > .cp-tabs)::after { content:''; order:5; flex-basis:100%; height:0 }`.
- Ligne 2: `.cp-tabs` **order 6, margin-left 0**; `.cp-detail__line` **order 7, flex 1 1 0, min-width 0** (vide: display none). 
- Le `order: 10` + `flex 1 1 100%` de F:740 est écrasé par F:853 (order 7, flex 1 1 0).
- Point d'état: `.cp-badge` 0.875rem × 0.875rem, `.cp-badge__label` clip 1px (F:847-848); dans titre `::before` 6px.

### En onglets (`open-tabs.css`, relevé du 23/12)
| Élément | Valeurs |
|---|---|
| Barre `.cp-open-bar` | height 1.75rem, padding 0 .25rem 0 .5rem, gap --space-2; prend la ligne 1, le reste passe dessous (`[data-under]`) |
| Onglet `.cp-open-tab` | height 1.75rem, radius --radius-md, max 11.5rem, au moins `--tab-min` (88 px, moins si le nom est court, 160 px pendant un renommage); texte --text-sm/500 muted, survol --tint-1, ouvert --tint-3 + text; croix 1.25rem en absolu, visible au survol; provisoire en italique |
| Groupes `.cp-open-tabs__group`, `__tabs` | `display: contents`: tous les onglets rétrécissent dans la barre, aucun sous `--tab-min`; filet 1px × 1rem --tint-3, marge .375rem |
| Nom de section `.cp-open-tabs__section` | --text-xs/500 muted, 8.75rem au plus, cède après les onglets; replié: nombre --text-2xs et icône d'état |
| État `.cp-status-mark` | icône .875rem à `--status-tone` (permission, reply, error, work), muted en pause |
| « +N » et menus `.cp-open-tabs__list` | 18.75rem, 30rem ou 70vh de haut au plus; titres --text-2xs/500 muted (la section des onglets); dossier 7rem au plus, remplacé par la machine et depuis quand si elle est hors ligne |

## 13. États vides, toasts, skeletons
- Vide `.cp-empty` (F:549-552; base C:333 border 1px dashed border-strong, radius 8px, padding 1rem): border 0, justify-items center; icône 2.5rem carré radius 8px bg #1b1c1f inset .11 color text-secondary; titre .8125rem/600; p max-width 18rem .75rem/1.5. `.cp-empty-state` base: centré padding 2.5rem 1rem, gap .75rem.
- Notice/toast `.cp-notices .cp-notice` (F:545-548): inline-flex gap .5rem, min-height 2.5rem, padding 0 .875rem, border 1px .11, radius .625rem, bg #1f2024, shadow 0 16px 40px rgb(0 0 0/.55), .78125rem, texte à gauche; point 6px muted ; tone work / error: point #8cc2ff / #ff8f8a. Base C:323: width min(28rem…), radius 1.25rem, anim 180ms translateY(-.4rem). **Plus de fond teinté tone en focus** (bg #1f2024 écrase les gradients tone-soft).
- Skeleton: seulement `.cp-files__skeleton` / `.cp-files__loading` (C:911-917): hauteur `var(--files-row)`, shimmer rgb(255 255 255/.05→.11→.05) 1.4s. Pas de skeleton de liste ou carte.
- Autres: `.cp-save-note` fade .3s; `.cp-resume__status` .8125rem.

## Familles d'états (récap)
| État | Valeur dominante |
|---|---|
| Hover rangée / bouton quiet | bg rgb(255 255 255/.04) (rangées) ou .06 (boutons, menus) ; défaut bouton hover .09 |
| Sélectionné (rangée, segment, tab) | bg rgb(255 255 255/.075) ; rail et liste: --panel-selected (~rgb(35 37 42)) ; pipelines/agents courant .06 |
| Pressed/checked accent | texte ou point accent #9aa8ff, ou bg accent (switch, touche question, bouton primary) |
| Disabled | opacity .4 (boutons), primary disabled bg .06 color muted ; autres: .45 (rows), .6 (select) |
| Focus champ | inset 1px accent 60% + halo 3px accent 14% ; composer: border .18 ; focus-visible générique: outline 3px accent-soft (base C) |
| Danger | color #ff8f8a, bg error 12% (hover 18%) |
| Ton info/erreur | bg color-mix(tone 12-16%, transparent) + texte tone |

