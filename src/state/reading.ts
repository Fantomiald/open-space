import { previewOf } from './files.ts';

/** A text bigger than this is only offered for download: the viewer would choke on it. */
const MAX_READ_BYTES = 5_000_000;
/** Past these, a code is shown without its colours and a table as it is written. */
const MAX_COLOURED = 300_000;
const MAX_ROWS = 500;
const MAX_COLUMNS = 30;
// kept as in native/app/src/screens/shared/media/reading.rs
const CODE: ReadonlySet<string> = new Set('json yaml yml toml ts tsx js jsx mjs cjs css scss less vue svelte astro php py rb rs go java kt kts swift c h cpp hpp cc m mm cs sh bash zsh fish ps1 sql graphql gql xml ini conf diff patch lua r dart ex exs proto tf gradle'.split(' '));

const extensionOf = (name: string) => (name.includes('.') ? name.split('.').pop()!.toLowerCase() : '');

/** How a file of a conversation that is no picture, film nor sound opens in the viewer; null: it is only offered for download. */
export function readingOf(name: string, size: number): 'pdf' | 'page' | 'markdown' | 'table' | 'text' | 'code' | null {
  if (previewOf(name) === 'pdf') return 'pdf';
  if (size > MAX_READ_BYTES) return null;
  const extension = extensionOf(name);
  if (extension === 'html' || extension === 'htm') return 'page';
  if (extension === 'md' || extension === 'markdown') return 'markdown';
  if (extension === 'csv' || extension === 'tsv') return 'table';
  if (extension === 'txt' || extension === 'log') return 'text';
  return CODE.has(extension) ? 'code' : null;
}

/** The code of a file as a block of its language; null when it is too long to be coloured. */
export function codeBlock(name: string, text: string): string | null {
  if (text.length > MAX_COLOURED) return null;
  const fence = '`'.repeat(Math.max(2, ...(text.match(/`+/g) ?? []).map((run) => run.length)) + 1);
  return `${fence}${extensionOf(name)}\n${text}${text.endsWith('\n') ? '' : '\n'}${fence}`;
}

/** The rows of a CSV, whichever of "," ";" and a tab its first line uses most. */
function rowsOf(text: string): string[][] {
  const first = text.split('\n', 1)[0];
  const count = (mark: string) => first.split(mark).length;
  const between = [',', ';', '\t'].reduce((most, mark) => (count(mark) > count(most) ? mark : most));
  const rows: string[][] = [];
  let row: string[] = [], cell = '', quoted = false;
  for (let at = 0; at < text.length; at++) {
    const c = text[at];
    if (c === '"' && quoted && text[at + 1] === '"') { cell += '"'; at++; }
    else if (c === '"' && (quoted || !cell)) quoted = !quoted;
    else if (c === '\n' && !quoted) { rows.push([...row, cell]); row = []; cell = ''; }
    else if (c === '\r' && !quoted && text[at + 1] === '\n') continue;
    else if (c === between && !quoted) { row.push(cell); cell = ''; }
    else cell += c;
  }
  if (cell || row.length) rows.push([...row, cell]);
  return rows.filter((each) => each.some(Boolean));
}

const cellOf = (text = '') => text.trim().replace(/[\r\n]+/g, ' ').replace(/[!#$&()*+\-:;<=>?[\\\]^_`{|}~]/g, '\\$&');

/** A CSV as a Markdown table; null when it is no table, or one too large to be drawn whole. */
export function csvTable(text: string): string | null {
  if (text.length > MAX_COLOURED) return null;
  const rows = rowsOf(text);
  const columns = Math.max(0, ...rows.map((row) => row.length));
  if (columns < 2 || columns > MAX_COLUMNS || rows.length < 2 || rows.length > MAX_ROWS) return null;
  const line = (row: string[]) => `| ${Array.from({ length: columns }, (_, at) => cellOf(row[at])).join(' | ')} |\n`;
  return `${line(rows[0])}|${'---|'.repeat(columns)}\n${rows.slice(1).map(line).join('')}`;
}
