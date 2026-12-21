export const ACCOUNT_COLORS = ['orange', 'green', 'violet', 'pink', 'teal', 'sand'] as const;
export type AccountColor = (typeof ACCOUNT_COLORS)[number];

export const isAccountColor = (value: unknown): value is AccountColor => ACCOUNT_COLORS.includes(value as AccountColor);

/** Each account's colour: the one it has, else the first no other wears, starting over once all are taken. */
export function colorAccounts(ids: readonly string[], known: Readonly<Record<string, AccountColor>>): Record<string, AccountColor> {
  const colors: Record<string, AccountColor> = Object.fromEntries(ids.flatMap((id) => (known[id] ? [[id, known[id]]] : [])));
  ids.forEach((id, index) => {
    if (colors[id]) return;
    const worn = Object.values(colors);
    colors[id] = ACCOUNT_COLORS.find((color) => !worn.includes(color)) ?? ACCOUNT_COLORS[index % ACCOUNT_COLORS.length]!;
  });
  return colors;
}
