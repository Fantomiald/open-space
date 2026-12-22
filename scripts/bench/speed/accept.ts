// A slowdown wanted on purpose is accepted by one line per figure in the pull request's description.
import { FIGURES, type FigureName } from './figures.ts';

export type Refused = { line: string; why: string };

export function accepted(description: string) {
  const figures = new Map<FigureName, string>();
  const refused: Refused[] = [];
  // what a reviewer does not see accepts nothing: comments go first, one never closed included.
  // Written as code, `<!--` opens nothing: it is read on the page like the rest.
  for (const line of description.replace(/(```[\s\S]*?```|`[^`\n]*`)|<!--[\s\S]*?(?:-->|$)/g, '$1').split(/\r?\n/)) {
    const said = /^\s*(?:- )?slower on purpose:(.*)$/i.exec(line)?.[1];
    if (said === undefined) continue;
    const [name, ...rest] = said.split(',');
    const figure = FIGURES.find((each) => each.name === name!.trim().toLowerCase())?.name;
    const reason = rest.join(',').trim();
    if (!figure) refused.push({ line: line.trim(), why: `unknown figure, use one of: ${FIGURES.map((each) => each.name).join(', ')}` });
    else if (reason) figures.set(figure, reason);
    else refused.push({ line: line.trim(), why: 'no reason given' });
  }
  return { accepted: figures, refused };
}
