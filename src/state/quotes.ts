import { create } from 'zustand';
import { t } from '../i18n/index.ts';
import { withPicture } from './elements.ts';
import { takeBackFile } from './waiting-files.ts';

/** `element`: the name of an element of a web page shown to the agent, whose `text` is already written for it; `picture`: the number of its picture among the files of the message. */
export interface Quote { id: number; text: string; from?: string; element?: string; picture?: number }

interface QuotesState {
  quotes: Readonly<Record<string, readonly Quote[]>>;
  quote: (field: string, quote: Omit<Quote, 'id'>) => void;
  unquote: (field: string, id: number) => void;
  clear: (field: string) => void;
}

const NONE: readonly Quote[] = [];
let lastId = 0;

export const useQuotes = create<QuotesState>((set, get) => ({
  quotes: {},
  quote: (field, quote) => set((s) => ({ quotes: { ...s.quotes, [field]: [...(s.quotes[field] ?? []), { ...quote, id: ++lastId }] } })),
  unquote: (field, id) => {
    const picture = get().quotes[field]?.find((each) => each.id === id)?.picture;
    if (picture !== undefined) takeBackFile(field, picture);
    set((s) => ({ quotes: { ...s.quotes, [field]: (s.quotes[field] ?? NONE).filter((each) => each.id !== id) } }));
  },
  clear: (field) => set(({ quotes: { [field]: _sent, ...quotes } }) => ({ quotes })),
}));

export const quotesOf = (field: string) => (state: QuotesState) => state.quotes[field] ?? NONE;

const block = ({ text, from, element, picture }: Quote, pictures: readonly number[]) => {
  if (element) {
    const place = picture === undefined ? -1 : pictures.indexOf(picture);
    return place < 0 ? text : withPicture(text, place + 1);
  }
  const lines = text.trim().split('\n').map((line) => (line ? `> ${line}` : '>')).join('\n');
  return from ? `${t.session.message.quotedFrom(from)}\n\n${lines}` : lines;
};

/** `pictures`: the numbers of those that go with it, in their order. */
export function withQuotes(text: string, quotes: readonly Quote[], pictures: readonly number[], textFirst = false): string {
  const quoted = quotes.map((quote) => block(quote, pictures)).join('\n\n');
  if (!quoted) return text;
  return (textFirst || text.startsWith('/') ? [text, quoted] : [quoted, text]).filter(Boolean).join('\n\n');
}
