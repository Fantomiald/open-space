// Text and keys as a USB keyboard sends them to an iOS simulator, which reads a US keyboard whatever the Mac's.
import type { SimulatorKey } from '../shared/simulator.ts';

const SHIFT = 0xe1;
const COMMAND = 0xe3;
const KEY_A = 0x04;
const ENTER = 0x28;
/** the keys after Enter, Escape, Backspace and Tab, as on a US keyboard: alone, then with Shift */
const PLAIN = ' -=[]\\\0;\'`,./';
const SHIFTED = '\0_+{}|\0:"~<>?';
const FIRST_SIGN = 0x2c;
const DIGITS = '1234567890';
const SHIFTED_DIGITS = '!@#$%^&*()';
const FIRST_DIGIT = 0x1e;

const NAMED: Record<SimulatorKey, number> = {
  Enter: ENTER, Escape: 0x29, Backspace: 0x2a, Tab: 0x2b, Delete: 0x4c, ArrowRight: 0x4f, ArrowLeft: 0x50, ArrowDown: 0x51, ArrowUp: 0x52,
};

export interface KeyEvent { type: 'down' | 'up'; usage: number }

const press = (usage: number, held?: number): KeyEvent[] => [
  ...(held ? [{ type: 'down' as const, usage: held }] : []),
  { type: 'down', usage }, { type: 'up', usage },
  ...(held ? [{ type: 'up' as const, usage: held }] : []),
];

function charEvents(char: string): KeyEvent[] | null {
  if (char === '\n') return press(ENTER);
  if (/^[a-z]$/.test(char)) return press(KEY_A + char.charCodeAt(0) - 97);
  if (/^[A-Z]$/.test(char)) return press(KEY_A + char.charCodeAt(0) - 65, SHIFT);
  for (const [signs, first, held] of [[DIGITS, FIRST_DIGIT], [SHIFTED_DIGITS, FIRST_DIGIT, SHIFT], [PLAIN, FIRST_SIGN], [SHIFTED, FIRST_SIGN, SHIFT]] as const) {
    const at = char === '\0' ? -1 : signs.indexOf(char);
    if (at >= 0) return press(first + at, held);
  }
  return null;
}

/** The keys that type a text, or null when it holds a character a US keyboard has not (an accent, an emoji): it is pasted then. */
export function textEvents(text: string): KeyEvent[] | null {
  const typed = [...text].map(charEvents);
  return typed.includes(null) ? null : typed.flatMap((events) => events ?? []);
}

export const namedEvents = (key: SimulatorKey): KeyEvent[] => press(NAMED[key]);

/** ⌘ and a letter: ⌘A, ⌘C, ⌘V. */
export const shortcutEvents = (letter: string): KeyEvent[] => press(KEY_A + letter.charCodeAt(0) - 97, COMMAND);
