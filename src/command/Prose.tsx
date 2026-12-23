import { use, useEffect, useLayoutEffect, useMemo, useRef } from 'react';
import { mentionNames, writtenNames } from '../../shared/mentions.ts';
import { mdToHtml } from '../lib/markdown.ts';
import { useSessions } from '../state/sessions.ts';
import { useTerminals } from '../state/terminals.ts';
import { machineOf } from '../state/machines.ts';
import { CodeRunContext, runCodeOnClick } from './copyCode.ts';
import { drawDiagrams } from './diagrams.ts';
import { RUN_ICON_HTML } from './Icons.tsx';
import { useOpenSections } from './useOpenSections.ts';

const RUN = { icon: RUN_ICON_HTML };

let namedFrom: object | null = null;
let namedKey = '';
let named: readonly string[] = [];
/** The names "@" can name among the sessions: the same array while none of them changed. */
const sessionNames = (sessions: Record<string, { name: string; title?: string; tags?: readonly string[] }>) => {
  if (sessions !== namedFrom) {
    namedFrom = sessions;
    const now = mentionNames(Object.values(sessions));
    const key = now.join('\n');
    if (key !== namedKey) { namedKey = key; named = now; }
  }
  return named;
};
const NONE: readonly string[] = [];

const LANGUAGE_CLASS = 'language-';

/**
 * Colours the code blocks that name their language, once the highlighter and that language have loaded. A block
 * replaced in the meantime (the message still streaming) is left alone: the next render colours its successor.
 */
function highlightBlocks(root: HTMLElement) {
  const blocks = [...root.querySelectorAll<HTMLElement>(`pre > code[class^="${LANGUAGE_CLASS}"]`)];
  if (blocks.length === 0) return;
  void import('../lib/highlight.ts').then(({ highlighted }) => {
    for (const block of blocks) {
      const code = block.textContent ?? '';
      void highlighted(code, block.className.slice(LANGUAGE_CLASS.length)).then((html) => {
        if (html !== null && block.isConnected && block.textContent === code) block.innerHTML = html;
      });
    }
  });
}

/**
 * A message or a report in Markdown, rendered. The one place HTML is set by hand: mdToHtml escapes any raw HTML in the
 * text and keeps only http(s) and mailto links, so what Claude writes cannot inject markup; the code blocks coloured
 * afterwards get the same escaped text, split into spans. The sessions named with "@" show in color, as in the field.
 * In a session's conversation (CodeRunContext), its shell code blocks can be pasted into the session's terminal.
 */
export function Prose({ text, className, mentions }: { text: string; className: string; mentions?: readonly string[] }) {
  // a message without "@" names no one: a rename or a session opened elsewhere does not concern it
  const names = useSessions((s) => (text.includes('@') ? sessionNames(s.sessions) : NONE));
  const own = mentions?.join('\n') ?? '';
  // what the parse depends on: only the names written in this text, compared by content
  const written = useMemo(() => [...new Set([...writtenNames(text, names), ...writtenNames(text, own.split('\n'))])].join('\n'), [text, names, own]);
  const runIn = use(CodeRunContext);
  const runs = useTerminals((s) => runIn !== null && (s.available || machineOf(runIn) !== null));
  const html = useMemo(() => mdToHtml(text, written.split('\n'), runs ? RUN : undefined), [text, written, runs]);
  const root = useRef<HTMLDivElement>(null);
  useOpenSections(root, text, html);
  useLayoutEffect(() => { if (root.current) drawDiagrams(root.current); }, [html]);
  useEffect(() => { if (root.current) highlightBlocks(root.current); }, [html]);
  // biome-ignore lint/security/noDangerouslySetInnerHtml: mdToHtml escapes raw HTML (see src/lib/markdown.ts)
  return <div ref={root} className={`${className} cp-prose`} onClick={runs && runIn ? (e) => runCodeOnClick(e, runIn) : undefined} dangerouslySetInnerHTML={{ __html: html }} />;
}
