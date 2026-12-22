import { randomUUID } from 'node:crypto';
import { ACCOUNT_ID, isWorkerCli, type LimitChoice, type LimitQuestion, type WorkerCli } from '../shared/protocol.ts';
import { agentLabel } from './workers/registry.ts';
import { st } from './i18n/index.ts';
import { asArray, asNumber, asString, isJson } from './json.ts';

const CHOICES: readonly string[] = ['claude', 'wait', 'stay'];
export const isLimitChoice = (value: unknown): value is LimitChoice =>
  isWorkerCli(value) || CHOICES.includes(value as string) || (typeof value === 'string' && value.startsWith('account:') && ACCOUNT_ID.test(value.slice('account:'.length)));

/** `relays`: who may take over; `running`: who the sessions run on meanwhile; `name`: the session's, when it is alone. */
export interface LimitDetails { relays: string[]; running: string[]; name?: string }

/** What a limit question says, for the messengers and the phones: who is at its limit or back, then what is asked. */
export function limitQuestionText(question: LimitQuestion, { relays, running, name }: LimitDetails): { title: string; body: string } {
  const words = st.messengers;
  const agent = agentLabel(question.agent ?? 'claude');
  const alone = question.sessions.length === 1 ? name : undefined;
  if (question.direction === 'back') return { title: words.limitBackTitle(agent), body: words.limitBack(agent, running, question.sessions.length, alone) };
  return { title: words.limitTitle(agent), body: words.limitAway(relays, question.sessions.length, alone) };
}

/** The API-key account a choice names ('account:<id>'), or null. */
export const choiceAccount = (choice: LimitChoice | undefined): string | null => (choice?.startsWith('account:') ? choice.slice('account:'.length) : null);

/**
 * The questions the usage limit asks, one per account and direction: the sessions it stopped join the open one, and
 * once it is answered a session stopped later by the same limit follows that answer (`answered`) until it is forgotten.
 * An answer for some of the sessions only holds for them: a later one asks again (`forget`).
 */
export class LimitQuestions {
  private questions: LimitQuestion[];
  private readonly newId: () => string;

  constructor(newId: () => string = randomUUID, questions: LimitQuestion[] = []) {
    this.newId = newId;
    this.questions = questions;
  }

  static from(raw: unknown, newId?: () => string): LimitQuestions {
    const questions = asArray(raw).flatMap((item): LimitQuestion[] => {
      if (!isJson(item) || !asString(item.id) || typeof item.account !== 'string' || (item.direction !== 'away' && item.direction !== 'back')) return [];
      const sessions = asArray(item.sessions).filter((id): id is string => typeof id === 'string' && /^[\w-]{1,100}$/.test(id));
      if (!sessions.length) return [];
      return [{ id: asString(item.id), account: asString(item.account), direction: item.direction, resetsAt: asNumber(item.resetsAt) || null, sessions, ...(isLimitChoice(item.answer) ? { answer: item.answer } : {}), ...(isWorkerCli(item.agent) ? { agent: item.agent } : {}) }];
    });
    return new LimitQuestions(newId, questions);
  }

  add(account: string, direction: LimitQuestion['direction'], sessionId: string, resetsAt: number | null, agent?: WorkerCli): LimitQuestion {
    this.questions = this.questions.filter((each) => !(each.account === account && each.direction === direction && each.answer));
    let question = this.questions.find((each) => each.account === account && each.direction === direction && !each.answer);
    if (!question) {
      question = { id: this.newId(), account, direction, resetsAt, sessions: [], ...(agent ? { agent } : {}) };
      this.questions.push(question);
    }
    if (!question.sessions.includes(sessionId)) question.sessions.push(sessionId);
    return question;
  }

  answer(id: string, choice: LimitChoice): LimitQuestion | null {
    const question = this.questions.find((each) => each.id === id && !each.answer);
    if (!question) return null;
    question.answer = choice;
    return question;
  }

  /** The answer still holding for this limit: none once the limit it was given for has reset (`now` past its resetsAt). */
  answered(account: string, direction: LimitQuestion['direction'], now: number): LimitQuestion | undefined {
    return this.questions.find((each) => each.account === account && each.direction === direction && each.answer && (each.resetsAt === null || now <= each.resetsAt));
  }

  /** The limit reset or hit again later: its answer no longer holds. */
  forget(account: string, direction: LimitQuestion['direction']) {
    this.questions = this.questions.filter((each) => !(each.account === account && each.direction === direction));
  }

  drop(sessionId: string) {
    for (const question of this.questions) question.sessions = question.sessions.filter((id) => id !== sessionId);
    this.questions = this.questions.filter((question) => question.sessions.length);
  }

  open(): LimitQuestion[] { return this.questions.filter((question) => !question.answer).map((question) => ({ ...question, sessions: [...question.sessions] })); }

  toJSON(): LimitQuestion[] { return this.questions.map((question) => ({ ...question, sessions: [...question.sessions] })); }
}
