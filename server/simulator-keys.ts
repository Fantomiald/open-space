import type { SimulatorKey } from '../shared/simulator.ts';

const SHIFT = 0xe1;
const OPTION = 0xe2;
const COMMAND = 0xe3;
const FIRST_KEY = 0x04;
const ENTER = 0x28;

interface Stroke { usage: number; held?: number }
export interface KeyLayout { plain: string; shifted: string; accents: Partial<Record<string, Stroke>> }

const ACUTE = '\u0301', GRAVE = '\u0300', CIRCUMFLEX = '\u0302', DIAERESIS = '\u0308', TILDE = '\u0303', CEDILLA = '\u0327';
const rows = (letters: string, digits: string, signs: string) => `${letters}${digits}\0\0\0\0${signs}`;

export const US: KeyLayout = {
  plain: rows('abcdefghijklmnopqrstuvwxyz', '1234567890', ' -=[]\\\0;\'`,./'),
  shifted: rows('ABCDEFGHIJKLMNOPQRSTUVWXYZ', '!@#$%^&*()', '\0_+{}|\0:"~<>?'),
  accents: { [ACUTE]: { usage: 0x08, held: OPTION }, [GRAVE]: { usage: 0x35, held: OPTION }, [CIRCUMFLEX]: { usage: 0x0c, held: OPTION }, [DIAERESIS]: { usage: 0x18, held: OPTION }, [TILDE]: { usage: 0x11, held: OPTION } },
};
const FRENCH: KeyLayout = {
  plain: rows('qbcdefghijkl,noparstuvzxyw', '&é"\'(§è!çà', ' )-\0$\0\0mù\0;:='),
  shifted: rows('QBCDEFGHIJKL?NOPARSTUVZXYW', '1234567890', '\0°_\0*\0\0M%\0./+'),
  accents: { [CIRCUMFLEX]: { usage: 0x2f }, [DIAERESIS]: { usage: 0x2f, held: SHIFT } },
};
const GERMAN: KeyLayout = {
  plain: rows('abcdefghijklmnopqrstuvwxzy', '1234567890', ' ß\0ü+\0\0öä\0,.-'),
  shifted: rows('ABCDEFGHIJKLMNOPQRSTUVWXZY', '!"§$%&/()=', '\0?\0Ü*\0\0ÖÄ\0;:_'),
  accents: { [ACUTE]: { usage: 0x2e }, [GRAVE]: { usage: 0x2e, held: SHIFT } },
};

export function layoutOf(keyboard: string): KeyLayout | null {
  if (!keyboard) return US;
  const hardware = /\bhw=([^;]+)/.exec(keyboard)?.[1] ?? 'Automatic', software = /\bsw=([^;]+)/.exec(keyboard)?.[1] ?? '';
  if (hardware === 'US') return US;
  if (hardware !== 'Automatic') return null;
  if (/^en_(?:US|AU|CA|NZ|IN)\b/.test(keyboard) && /^(?:QWERTY)?$/.test(software)) return US;
  if (/^fr_FR\b/.test(keyboard) && /^(?:AZERTY-French|AZERTY)?$/.test(software)) return FRENCH;
  if (/^de_(?:DE|AT)\b/.test(keyboard) && /^(?:QWERTZ-German|QWERTZ)?$/.test(software)) return GERMAN;
  return null;
}

const NAMED: Record<SimulatorKey, number> = {
  Enter: ENTER, Escape: 0x29, Backspace: 0x2a, Tab: 0x2b, Delete: 0x4c, ArrowRight: 0x4f, ArrowLeft: 0x50, ArrowDown: 0x51, ArrowUp: 0x52,
};

export interface KeyEvent { type: 'down' | 'up'; usage: number }

const press = (usage: number, held?: number): KeyEvent[] => [
  ...(held ? [{ type: 'down' as const, usage: held }] : []),
  { type: 'down', usage }, { type: 'up', usage },
  ...(held ? [{ type: 'up' as const, usage: held }] : []),
];

function strokeOf(char: string, { plain, shifted }: KeyLayout): Stroke | null {
  if (char === '\n') return { usage: ENTER };
  if (char === '\0') return null;
  const alone = plain.indexOf(char), above = shifted.indexOf(char);
  return alone >= 0 ? { usage: FIRST_KEY + alone } : above >= 0 ? { usage: FIRST_KEY + above, held: SHIFT } : null;
}

function strokesOf(char: string, layout: KeyLayout): Stroke[] | null {
  const direct = strokeOf(char, layout);
  if (direct) return [direct];
  const [base, mark, ...more] = [...char.normalize('NFD')];
  if (layout === US && mark === CEDILLA && base === 'c') return [{ usage: 0x06, held: OPTION }];
  const accent = mark && !more.length ? layout.accents[mark] : undefined, letter = strokeOf(base, layout);
  return accent && letter && /[aeiouyAEIOUY]/.test(base) ? [accent, letter] : null;
}

export function textEvents(text: string, layout: KeyLayout = US): KeyEvent[] | null {
  const typed = [...text.normalize('NFC')].map((char) => strokesOf(char, layout));
  return typed.includes(null) ? null : typed.flatMap((strokes) => strokes ?? []).flatMap(({ usage, held }) => press(usage, held));
}

export const namedEvents = (key: SimulatorKey): KeyEvent[] => press(NAMED[key]);

/** ⌘ and a letter: ⌘A, ⌘C, ⌘V. */
export const shortcutEvents = (letter: string, layout: KeyLayout = US): KeyEvent[] => press(strokeOf(letter, layout)?.usage ?? FIRST_KEY, COMMAND);
