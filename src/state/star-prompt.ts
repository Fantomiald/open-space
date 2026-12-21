export const DAYS_NEEDED = 3;
export const FINISHED_NEEDED = 10;
export const LATER_DAYS = 14;
export const MOST_POSTPONED = 3;
const DAY = 24 * 60 * 60 * 1000;

export interface StarPrompt { days: string[]; finished: string[]; later: number; postponed: number; over: boolean }

export const FRESH: StarPrompt = { days: [], finished: [], later: 0, postponed: 0, over: false };

export function dayOf(now: number): string {
  const date = new Date(now);
  return `${date.getFullYear()}-${date.getMonth() + 1}-${date.getDate()}`;
}

export function withDay(prompt: StarPrompt, now: number): StarPrompt {
  const day = dayOf(now);
  if (prompt.days.includes(day) || prompt.days.length >= DAYS_NEEDED) return prompt;
  return { ...prompt, days: [...prompt.days, day] };
}

export function withFinished(prompt: StarPrompt, sessionId: string): StarPrompt {
  if (prompt.finished.includes(sessionId) || prompt.finished.length >= FINISHED_NEEDED) return prompt;
  return { ...prompt, finished: [...prompt.finished, sessionId] };
}

export const starDue = (prompt: StarPrompt, now: number) => !prompt.over && prompt.postponed < MOST_POSTPONED
  && prompt.days.length >= DAYS_NEEDED && prompt.finished.length >= FINISHED_NEEDED && now >= prompt.later;

export const postponed = (prompt: StarPrompt, now: number): StarPrompt => ({ ...prompt, postponed: prompt.postponed + 1, later: now + LATER_DAYS * DAY });

export const ended = (prompt: StarPrompt): StarPrompt => ({ ...prompt, over: true });

export function parsePrompt(raw: unknown): StarPrompt {
  if (!raw || typeof raw !== 'object') return FRESH;
  const value = raw as Partial<StarPrompt>;
  const strings = (list: unknown) => (Array.isArray(list) ? list.filter((item): item is string => typeof item === 'string') : []);
  return {
    days: strings(value.days), finished: strings(value.finished),
    later: typeof value.later === 'number' ? value.later : 0,
    postponed: typeof value.postponed === 'number' ? value.postponed : 0,
    over: value.over === true,
  };
}
