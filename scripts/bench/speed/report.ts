// The comparison as words: Markdown for the job summary of a pull request, plain text for a terminal.
import type { Refused } from './accept.ts';
import { FIGURES, type FigureName, type Figures } from './figures.ts';
import { median, type Row } from './judge.ts';

export type Report =
  | { rows: Row[]; rounds: number; accepted: Map<FigureName, string>; refused: Refused[] }
  // the base could not be measured
  | { branch: Figures[]; baseError: string };

const LOCAL = 'npm run speed';

const figureOf = (name: FigureName) => FIGURES.find((figure) => figure.name === name)!;
const round = (value: number) => Number(value.toFixed(1));
const suffix = (name: FigureName) => {
  const { unit } = figureOf(name);
  return unit === 'count' ? '' : ` ${unit}`;
};
const amount = (name: FigureName, value: number) => `${round(value)}${suffix(name)}`;

function change({ name, before, difference }: Row) {
  const sign = round(difference) > 0 ? '+' : '';
  const percent = before === 0 ? '' : ` (${sign}${Math.round((difference / before) * 100)}%)`;
  return `${sign}${amount(name, difference)}${percent}`;
}

// what comes from the description or from an error: one line, no control character, cut short
const oneLine = (value: string) => value.replace(/[\s\p{Cc}]+/gu, ' ').trim().slice(0, 200);
// and in Markdown nothing of it is read as a cell, a tag, code or a link
const inert = (value: string) => oneLine(value).replace(/[\\|<>`[\]]/g, String.raw`\$&`);

function content(report: Report, safe: (value: string) => string) {
  if ('baseError' in report) {
    return {
      first: `The base could not be measured: ${safe(report.baseError)}`,
      table: [['Figure', 'Branch'], ...FIGURES.filter(({ name }) => report.branch.every((figures) => Number.isFinite(figures[name])))
        .map(({ name, label }) => [label, amount(name, median(report.branch.map((figures) => figures[name])))])],
      refused: [],
      toAccept: [],
    };
  }
  const { rows, rounds, accepted } = report;
  const slower = rows.filter((row) => row.verdict === 'slower');
  const unwanted = slower.filter((row) => !accepted.has(row.name));
  const said = (list: Row[]) => list.map((row) => `${figureOf(row.name).label}, ${round(row.before)} to ${amount(row.name, row.after)}, limit ${amount(row.name, row.limit!)}, in ${row.slowerRounds} rounds of ${rounds}`).join('; ');
  let first = 'No clear slowdown';
  if (unwanted.length) first = `Slower: ${said(unwanted)}`;
  else if (slower.length) first = `Slower on purpose: ${said(slower)}`;
  const result = (row: Row) => {
    if (row.verdict === 'shown') return 'shown only';
    const reason = row.verdict === 'slower' ? accepted.get(row.name) : undefined;
    return reason === undefined ? row.verdict : `accepted: ${safe(reason)}`;
  };
  return {
    first,
    table: [['Figure', 'Before', 'After', 'Difference', 'Result'], ...rows.map((row) => [figureOf(row.name).label, amount(row.name, row.before), amount(row.name, row.after), change(row), result(row)])],
    refused: report.refused.map(({ line, why }) => `Not accepted: ${safe(line)} (${why})`),
    toAccept: unwanted.map((row) => `Slower on purpose: ${row.name}, your reason here`),
  };
}

const HOW_TO_ACCEPT = "If it is wanted, add to the pull request's description, then run the job again:";

/** For the job summary. */
export function markdown(report: Report) {
  const { first, table, refused, toAccept } = content(report, inert);
  const [head, ...body] = table.map((cells) => `| ${cells.join(' | ')} |`);
  const parts = [first, [head, `|${' --- |'.repeat(table[0]!.length)}`, ...body].join('\n')];
  if (refused.length) parts.push(refused.map((line) => `- ${line}`).join('\n'));
  parts.push(`To see it on your machine: \`${LOCAL}\``);
  if (toAccept.length) parts.push(`${HOW_TO_ACCEPT}\n\n\`\`\`\n${toAccept.join('\n')}\n\`\`\``);
  return `${parts.join('\n\n')}\n`;
}

/** The same for a terminal. */
export function text(report: Report) {
  const { first, table, refused, toAccept } = content(report, oneLine);
  const widths = table[0]!.map((_, column) => Math.max(...table.map((cells) => cells[column]!.length)));
  const rows = table.map((cells) => cells.map((cell, column) => cell.padEnd(widths[column]!)).join('  ').trimEnd());
  const parts = [first, rows.join('\n')];
  if (refused.length) parts.push(refused.join('\n'));
  parts.push(`To see it on your machine: ${LOCAL}`);
  if (toAccept.length) parts.push([HOW_TO_ACCEPT, ...toAccept].join('\n'));
  return `${parts.join('\n\n')}\n`;
}
