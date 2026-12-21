export const displayName = (session: { name: string; title?: string }) => session.title || session.name;

export const isNumberedName = (name: string) => /^Session \d+$/.test(name);
