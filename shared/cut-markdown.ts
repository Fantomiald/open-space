const FENCE = /^ {0,3}(`{3,}|~{3,})/;
const ROOM_FOR_END = 20;

export function fenceAfter(open: string, line: string): string {
  const mark = FENCE.exec(line)?.[1] ?? '';
  if (!open) return mark;
  return mark.startsWith(open) && line.trim() === mark ? '' : open;
}

export function cutMarkdown(text: string, max: number): string {
  if (text.length <= max) return text;
  const room = text.slice(0, max - ROOM_FOR_END).replace(/[\ud800-\udbff]$/, '');
  const lineEnd = room.lastIndexOf('\n');
  const kept = (lineEnd > room.length / 2 ? room.slice(0, lineEnd) : room).trimEnd();
  const fence = kept.split('\n').reduce(fenceAfter, '');
  return `${kept}${fence ? `\n${fence}` : ''}\n\n…`;
}
