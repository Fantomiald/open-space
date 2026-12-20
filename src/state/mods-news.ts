export const modsNews = (s: { mods: readonly { id: string; unread: boolean }[] | null; openMods: readonly string[] }) =>
  !!s.mods?.some((mod) => mod.unread && !s.openMods.includes(mod.id));
