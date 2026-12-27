---
name: checking-design-system
description: Use before opening or merging a Snowkite PR that touches the interface (src/command, src/design, src/i18n) or docs/DESIGN.md. Checks that the code follows the design system (tokens, families, tones, grid, icons, texts) and that DESIGN.md still tells the truth.
---

# Snowkite design system review

`docs/DESIGN.md` is the reference: read it whole before judging, then the tokens of `src/design/tokens.css`. Read the branch's diff (`git diff origin/main...HEAD -- src docs/DESIGN.md`).

## 1. What the machine checks

Run `npm run orphans`, which is part of `npm run check`. It reports three kinds of leftovers:

- an exported component rendered nowhere, typically a mount point lost in a merge;
- a text never read;
- a `cp-` class that nothing styles.

A leftover gets fixed: delete it, or wire it. An exception goes into `scripts/orphans-allow.json` only with its reason.

## 2. Tokens and tones

- No literal colour outside `src/design/`, no inline style in `src/command/`.
- State tones (`--tone-work`, `--tone-reply`, `--tone-permission`, `--tone-peer`, `--tone-error`…) only ever say a state. A brand, a provider or a category gets tokens of its own (like the `--brand-*` ones), or "Gemini" reads as "working".
- The amber of "waiting for you" is for what really waits for the user. A banner that only informs stays neutral.
- Spacing is a multiple of `.125rem`, and sizes, radii and shadows come from the tokens.

## 3. Families

Every element belongs to one family of DESIGN.md, and each family has one shape: tag, badge, account chip, banner, notice card, segmented control, menu, settings row…

- A new element joins an existing family as it is.
- Otherwise the PR declares a new family in DESIGN.md.
- A tag with a coloured background is no longer a tag.
- A segmented control holds 2 to 6 short options. Beyond that, or when a label can be long (a name the user chose), use a list. A cut label gets "…" and a `title`.

## 4. Icons and texts

- Icons go through `src/command/Icons.tsx`: Lucide, or `brand()` for a real logo, taken from a source whose licence is cited. No emoji, and no generic icon when the real logo exists.
- Every text exists in FR and EN, with no hard-coded text in a component (units included, such as "min"). Plurals go through `plural`.
- The repository's French typography: a space before « ; », « … » rather than "...", « Clé API ».
- One thing keeps one name everywhere: a default is not "Codex's own" in one place and "The agent's default" in another. One word does not name two things side by side ("Agents" for roles and for CLIs).

## 5. Accessibility

- An icon-only button has an `aria-label`, and the focus stays visible.
- Contrast is at least 4.5:1, a chip on its own tone included.
- Help never lives only in a `title`, which neither the keyboard nor a screen reader reaches.
- An unavailable option stays visible and greyed, with its reason: it does not vanish without a word.

## 6. DESIGN.md tells the truth

When the PR changes a behaviour DESIGN.md describes, it updates DESIGN.md in the same commit. Look for contradictions between DESIGN.md, the CSS comments and the tests that read the CSS (`src/design/*.test.ts`). When they disagree, the code and its test win: fix the text.

## 7. Look for real

Open every screen touched in your own browser, on a test copy, never in the running Snowkite:

- its own port (not 4848) and a temporary `OFFICE_DIR`;
- at 1440 × 900 and at 390 × 844;
- in each state: empty, loaded, long text, several accounts, no agent.

Look for overflow, elements that jump or vanish, cut titles.

## What you hand back

A list sorted by priority (high, medium, low). For each point, give:

- `file:line`;
- what DESIGN.md says, in a short quote;
- what the code does;
- the fix;
- the screenshot, if there is one.

A compliant area gets one line.
