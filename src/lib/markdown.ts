// Markdown displayed safely (every message): raw HTML is escaped, only http(s)/mailto links (opened in a new tab),
// remote images are replaced by their alt text. Code blocks get a copy button (copyCodeOnClick copies them), and those
// of a shell a Run button too where a terminal can take them (runCodeOnClick); a copied selection keeps its links'
// addresses (copyWithLinks).
import { Marked } from 'marked';
import { findPathMentions } from '../../shared/file-mentions.ts';
import { findMentions } from '../../shared/mentions.ts';
import { t } from '../i18n/index.ts';
import { SAFE_URL } from './links.ts';
import { isShellLanguage } from './shell-code.ts';
import { toolMarkHtml, toolTint } from './tool-mark.ts';

export const escapeHtml = (s: string) => s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);
const COLOR = /^#(?:[\da-f]{3}|[\da-f]{6}|[\da-f]{8})$/i;
const SECTION = /^ {0,3}<details>\s*<summary>((?:(?!\n\s*\n)[\s\S])*?)<\/summary>/i;
const SECTION_MARKS = /^[ \t]*(`{3,}|~{3,})(.*)$|`[^`\n]+`|<details>|<\/details>/gim;
const MAX_SECTION_DEPTH = 8;
const CLOSED_FENCE = /\n[ \t]*(?:`{3,}|~{3,})\s*$/;
const CALLOUT = /^\[!(note|tip|important|warning|caution)\]$/i;
type CalloutKind = 'note' | 'tip' | 'important' | 'warning' | 'caution';

const CALLOUT_SHAPES: Record<CalloutKind, string> = {
  note: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
  tip: '<path d="M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5"/><path d="M9 18h6"/><path d="M10 22h4"/>',
  important: '<path d="M22 17a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.71.71 0 0 1 2 21.286V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2z"/><path d="M12 15h.01"/><path d="M12 7v4"/>',
  warning: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
  caution: '<path d="M12 16h.01"/><path d="M12 8v4"/><path d="M15.312 2a2 2 0 0 1 1.414.586l4.688 4.688A2 2 0 0 1 22 8.688v6.624a2 2 0 0 1-.586 1.414l-4.688 4.688a2 2 0 0 1-1.414.586H8.688a2 2 0 0 1-1.414-.586l-4.688-4.688A2 2 0 0 1 2 15.312V8.688a2 2 0 0 1 .586-1.414l4.688-4.688A2 2 0 0 1 8.688 2z"/>',
};
const icon = (shapes: string) => `<svg class="cp-icon" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${shapes}</svg>`;
const CHEVRON = icon('<path d="m9 18 6-6-6-6"/>');

function sectionBody(text: string): { body: string; length: number } {
  let depth = 1;
  let fence = '';
  for (const mark of text.matchAll(SECTION_MARKS)) {
    const [found, ticks, after = ''] = mark;
    if (ticks) {
      if (!fence) fence = ticks[0] === '`' && after.includes('`') ? '' : ticks;
      else if (ticks.startsWith(fence) && !after.trim()) fence = '';
    } else if (!fence && found.startsWith('<')) {
      depth += found.startsWith('</') ? -1 : 1;
      if (depth === 0) return { body: text.slice(0, mark.index), length: mark.index + found.length };
    }
  }
  return { body: text, length: text.length };
}

/** A clipboard, then a tick once copied (components.css swaps them). */
const copyButton = () => `<button type="button" class="cp-code__copy" data-copy aria-label="${escapeHtml(t.common.code.copy)}" title="${escapeHtml(t.common.code.copyTitle)}">`
  + '<svg class="cp-icon" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
  + '<g class="cp-code__clipboard"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></g>'
  + '<path class="cp-code__done" d="M20 6 9 17l-5-5"/></svg></button>';

/** Pastes the block into the session's terminal (Shift: and runs it); `icon`: its markup, from Icons.tsx. */
const runButton = (icon: string) => `<button type="button" class="cp-code__run" data-run aria-label="${escapeHtml(t.common.code.run)}" title="${escapeHtml(t.common.code.runTitle)}">${icon}</button>`;

// the session names "@" can name, and the Run button's icon (null: no Run button), for the text being parsed (marked
// has no per-call option an extension or a renderer can read)
let names: readonly string[] = [];
let runIcon: string | null = null;
let named: Named = {};
const WORD_BEFORE = /[\p{L}\p{N}._-]$/u;

/** What "@" can name in a text besides the sessions: the tools, by their name in lowercase, each with its logo (public/tools), and the files. */
export interface Named { tools?: ReadonlyMap<string, string>; paths?: boolean }

const firstMention = (src: string): { start: number; end: number; folder?: boolean } | undefined => {
  const found = [...findMentions(src, names).slice(0, 1), ...(named.paths ? findPathMentions(src).slice(0, 1) : [])];
  return found.sort((a, b) => a.start - b.start)[0];
};
const markedAs = (kind: 'tool' | 'file', logo: string, name: string) => `<span class="cp-mention" data-is="${kind}" style="--mention: ${toolTint(logo)}"><span class="cp-at">${toolMarkHtml(logo)}@</span>${escapeHtml(name)}</span>`;
let sectionDepth = 0;

const marked = new Marked({ breaks: true, gfm: true });
marked.use({
  extensions: [{
    name: 'mention',
    level: 'inline',
    start: (src) => firstMention(src)?.start,
    tokenizer(src, tokens) {
      const mention = src.startsWith('@') && !WORD_BEFORE.test(tokens.at(-1)?.raw ?? '') ? firstMention(src) : undefined;
      if (mention?.start === 0) return { type: 'mention', raw: src.slice(0, mention.end), folder: mention.folder };
    },
    renderer: ({ raw, folder }) => folder !== undefined ? markedAs('file', folder ? 'folder' : 'file', raw.slice(1).replace(/^"|"$/g, ''))
      : named.tools?.has(raw.slice(1).toLowerCase()) ? markedAs('tool', named.tools.get(raw.slice(1).toLowerCase())!, raw.slice(1)) : `<span class="cp-mention"><span class="cp-at">@</span>${escapeHtml(raw.slice(1))}</span>`,
  }, {
    name: 'section',
    level: 'block',
    start: (src) => { const at = src.search(/\n {0,3}<details>/i); return at < 0 ? undefined : at + 1; },
    tokenizer(src) {
      const opening = sectionDepth < MAX_SECTION_DEPTH ? SECTION.exec(src) : null;
      if (!opening) return;
      const { body, length } = sectionBody(src.slice(opening[0].length));
      sectionDepth += 1;
      try {
        return { type: 'section', raw: src.slice(0, opening[0].length + length), title: this.lexer.inlineTokens(opening[1]!.trim()), tokens: this.lexer.blockTokens(body.trim()) };
      } finally { sectionDepth -= 1; }
    },
    renderer({ title, tokens }) { return `<details><summary>${CHEVRON}<span>${this.parser.parseInline(title)}</span></summary><div class="cp-section">${this.parser.parse(tokens ?? [])}</div></details>\n`; },
  }],
  renderer: {
    html: ({ text }) => escapeHtml(text ?? ''),
    link({ href, tokens }) {
      const text = this.parser.parseInline(tokens);
      if (!SAFE_URL.test(href ?? '')) return text;
      return `<a href="${escapeHtml(href)}" target="_blank" rel="noopener noreferrer">${text}</a>`;
    },
    image({ text }) { return escapeHtml(text ?? ''); },
    codespan({ text }) {
      return COLOR.test(text) && `<code class="cp-color"><svg viewBox="0 0 10 10" aria-hidden="true"><rect width="10" height="10" fill="${text}"/></svg>${text}</code>`;
    },
    blockquote({ tokens }) {
      const first = tokens[0];
      const [marker, lineBreak, ...rest] = first?.type === 'paragraph' ? first.tokens ?? [] : [];
      const kind = CALLOUT.exec(marker?.raw.trim() ?? '')?.[1]?.toLowerCase() as CalloutKind | undefined;
      if (!kind || (lineBreak && lineBreak.type !== 'br')) return false;
      const lead = rest.length ? `<p>${this.parser.parseInline(rest)}</p>\n` : '';
      return `<div class="cp-callout" data-kind="${kind}" role="note">${icon(CALLOUT_SHAPES[kind])}<div class="cp-callout__body"><p class="cp-callout__title">${escapeHtml(t.common.callouts[kind])}</p>${lead}${this.parser.parse(tokens.slice(1))}</div></div>\n`;
    },
    code({ text, lang, escaped, raw }) {
      const language = /^[\w+-]+$/.test(lang ?? '') ? ` class="language-${lang}"` : '';
      const body = `${text.replace(/\n$/, '')}\n`;
      const run = runIcon !== null && isShellLanguage(lang) ? runButton(runIcon) : '';
      const diagram = lang?.toLowerCase() === 'mermaid' && CLOSED_FENCE.test(raw);
      return `<div class="cp-code"${run ? ' data-runs' : ''}${diagram ? ' data-diagram' : ''}><pre><code${language}>${escaped ? body : escapeHtml(body)}</code></pre>${copyButton()}${run}</div>\n`;
    },
  },
});

/**
 * `mentions`: the session names an "@" in the text can name, shown as in the field. `run`: the shell blocks get a Run
 * button with this icon (the text is in a session's conversation and its terminal can take them). `also`: the tools and
 * files an "@" can name too, shown with their logo.
 */
export function mdToHtml(text: string, mentions: readonly string[] = [], run?: { icon: string }, also: Named = {}): string {
  names = also.tools?.size ? [...mentions, ...also.tools.keys()] : mentions;
  named = also;
  runIcon = run?.icon ?? null;
  return marked.parse(text, { async: false }) as string;
}
