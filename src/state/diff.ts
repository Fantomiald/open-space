/** A line of a file's diff as shown: a hunk's start (where it starts), or a line kept, added or removed with its numbers before and after. */
export type DiffRow =
  | { kind: 'hunk'; before: number; after: number; text: string }
  | { kind: 'context' | 'add' | 'remove'; before: number | null; after: number | null; text: string };

/** The rows of a unified diff from its first hunk on ("@@ -1,3 +1,4 @@" headers, then " ", "+" and "-" lines). */
export function diffRows(patch: string): DiffRow[] {
  const rows: DiffRow[] = [];
  let before = 0, after = 0;
  for (const line of patch.split('\n')) {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@ ?(.*)$/.exec(line);
    if (hunk) {
      before = Number(hunk[1]);
      after = Number(hunk[2]);
      rows.push({ kind: 'hunk', before, after, text: hunk[3] });
    } else if (line.startsWith('+')) rows.push({ kind: 'add', before: null, after: after++, text: line.slice(1) });
    else if (line.startsWith('-')) rows.push({ kind: 'remove', before: before++, after: null, text: line.slice(1) });
    else if (line.startsWith(' ')) rows.push({ kind: 'context', before: before++, after: after++, text: line.slice(1) });
    // "\ No newline at end of file" and the empty end say nothing worth a row
  }
  return rows;
}

const blank = (text: string) => text.replace(/\s/g, '');

/** The most lines compared one with another, as removed times added: past it, only those in the same place are. */
const MOST_COMPARED = 250_000;

/** The pairs of lines, in order, that are the same once their spaces are left out: a longest common subsequence. */
function sameLines(removed: readonly DiffRow[], added: readonly DiffRow[]): [number, number][] {
  const before = removed.map((row) => blank(row.text)), after = added.map((row) => blank(row.text));
  if (before.length * after.length > MOST_COMPARED) return before.flatMap((text, at): [number, number][] => (text === after[at] ? [[at, at]] : []));
  const width = after.length + 1;
  const longest = new Uint32Array((before.length + 1) * width);
  for (let i = before.length - 1; i >= 0; i--) for (let j = after.length - 1; j >= 0; j--) {
    longest[i * width + j] = before[i] === after[j] ? longest[(i + 1) * width + j + 1] + 1 : Math.max(longest[(i + 1) * width + j], longest[i * width + j + 1]);
  }
  const pairs: [number, number][] = [];
  for (let i = 0, j = 0; i < before.length && j < after.length;) {
    if (before[i] === after[j]) pairs.push([i++, j++]);
    else if (longest[(i + 1) * width + j] >= longest[i * width + j + 1]) i++;
    else j++;
  }
  return pairs;
}

/** The next run of changed lines from `at`: those removed, those added, and where it ends. */
function changedRun(rows: readonly DiffRow[], at: number) {
  let end = at;
  while (rows[end]?.kind === 'remove') end++;
  const added = end;
  while (rows[end]?.kind === 'add') end++;
  return { removed: rows.slice(at, added), added: rows.slice(added, end), end };
}

/** The rows without the changes of spaces alone: a line that only moved them counts as kept, and a hunk with nothing left goes. */
export function withoutBlanks(rows: readonly DiffRow[]): DiffRow[] {
  const kept: DiffRow[] = [];
  for (let at = 0; at < rows.length;) {
    if (rows[at].kind !== 'remove') { kept.push(rows[at++]); continue; }
    const { removed, added, end } = changedRun(rows, at);
    let from = 0, to = 0;
    for (const [i, j] of [...sameLines(removed, added), [removed.length, added.length] as [number, number]]) {
      kept.push(...removed.slice(from, i), ...added.slice(to, j));
      if (i < removed.length) kept.push({ kind: 'context', before: removed[i].before, after: added[j].after, text: added[j].text });
      [from, to] = [i + 1, j + 1];
    }
    at = end;
  }
  const left: DiffRow[] = [];
  for (let at = 0; at < kept.length;) {
    let end = at + 1;
    while (end < kept.length && kept[end].kind !== 'hunk') end++;
    const hunk = kept.slice(at, end);
    if (hunk.some((row) => row.kind === 'add' || row.kind === 'remove')) left.push(...hunk);
    at = end;
  }
  return left;
}

/** A line of the two columns: what was on the left, what is on the right, as places in the rows; the same one for a hunk or a line kept. */
export interface SplitRow { left: number | null; right: number | null }

export function splitRows(rows: readonly DiffRow[]): SplitRow[] {
  const split: SplitRow[] = [];
  for (let at = 0; at < rows.length;) {
    const { kind } = rows[at];
    if (kind === 'hunk' || kind === 'context') { split.push({ left: at, right: at }); at++; continue; }
    const { removed, added, end } = changedRun(rows, at);
    for (let line = 0; line < Math.max(removed.length, added.length); line++) {
      split.push({ left: line < removed.length ? at + line : null, right: line < added.length ? at + removed.length + line : null });
    }
    at = end;
  }
  return split;
}
