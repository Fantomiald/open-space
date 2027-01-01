const LINK_FIRST = /^https?:\/\/(?:www\.)?([^/\s?#]+)\S*\s*([\s\S]*)$/;

export interface ResumeHeading { title: string; site: string | null }

export function resumeHeading({ name, title }: { name?: string; title: string }): ResumeHeading {
  const own = name && title.startsWith(`${name} · `) ? title.slice(name.length + 3) : title;
  const link = own.match(LINK_FIRST);
  if (!link) return { title: own, site: null };
  const words = link[2].trim();
  return words ? { title: words, site: link[1] } : { title: link[1], site: null };
}
