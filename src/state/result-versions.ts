export interface ResultVersion { version: number; replaced?: true }

/** Numbers the result cards of the same title from the same agent: the last one stays open, those before it are replaced. */
export function resultVersions<Card>(cards: readonly Card[], subjectOf: (card: Card) => string): Map<Card, ResultVersion> {
  const versions = new Map<Card, ResultVersion>();
  const last = new Map<string, Card>();
  for (const card of cards) {
    const subject = subjectOf(card).toLowerCase();
    const before = last.get(subject);
    const previous = before === undefined ? undefined : versions.get(before);
    if (previous) previous.replaced = true;
    versions.set(card, { version: (previous?.version ?? 0) + 1 });
    last.set(subject, card);
  }
  return versions;
}
