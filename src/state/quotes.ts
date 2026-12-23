import { create } from 'zustand';
import { t } from '../i18n/index.ts';

export interface Quote { id: number; text: string; from?: string }

interface QuotesState {
  quotes: Readonly<Record<string, readonly Quote[]>>;
  quote: (field: string, quote: Omit<Quote, 'id'>) => void;
  unquote: (field: string, id: number) => void;
  clear: (field: string) => void;
}

const NONE: readonly Quote[] = [];
let lastId = 0;

export const useQuotes = create<QuotesState>((set) => ({
  quotes: {},
  quote: (field, quote) => set((s) => ({ quotes: { ...s.quotes, [field]: [...(s.quotes[field] ?? []), { ...quote, id: ++lastId }] } })),
  unquote: (field, id) => set((s) => ({ quotes: { ...s.quotes, [field]: (s.quotes[field] ?? NONE).filter((each) => each.id !== id) } })),
  clear: (field) => set(({ quotes: { [field]: _sent, ...quotes } }) => ({ quotes })),
}));

export const quotesOf = (field: string) => (state: QuotesState) => state.quotes[field] ?? NONE;

const block = ({ text, from }: Quote) => {
  const lines = text.trim().split('\n').map((line) => (line ? `> ${line}` : '>')).join('\n');
  return from ? `${t.session.message.quotedFrom(from)}\n\n${lines}` : lines;
};

export function withQuotes(text: string, quotes: readonly Quote[], textFirst = false): string {
  const quoted = quotes.map(block).join('\n\n');
  if (!quoted) return text;
  return (textFirst || text.startsWith('/') ? [text, quoted] : [quoted, text]).filter(Boolean).join('\n\n');
}
