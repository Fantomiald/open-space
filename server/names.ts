export function pickSessionName(taken: ReadonlySet<string>): string {
  for (let number = 1; ; number++) if (!taken.has(`Session ${number}`)) return `Session ${number}`;
}

const DRAFT_MAX = 30;

export function draftTitle(prompt: string): string {
  const line = prompt.split('\n').map((part) => part.replace(/\s+/g, ' ').trim()).find(Boolean) ?? '';
  if (!line) return '';
  const cut = line.length <= DRAFT_MAX ? line : `${line.slice(0, line.lastIndexOf(' ', DRAFT_MAX) > DRAFT_MAX / 2 ? line.lastIndexOf(' ', DRAFT_MAX) : DRAFT_MAX).replace(/[\s,.;:!?-]+$/, '')}…`;
  return cut.charAt(0).toLocaleUpperCase() + cut.slice(1);
}
