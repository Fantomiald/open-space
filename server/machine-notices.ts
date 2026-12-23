// Which sessions of a machine start to wait for the user, read from what its standing link hears (server/machine-relays.ts):
// a permission or a question, an end of turn, an error. A local session says so itself (server/session.ts); a machine's
// is read from its snapshots, so that what was told stays told when the link drops and comes back.
import { cut } from '../shared/activity.ts';
import type { AttentionKind, PermissionPrompt, SessionInfo } from '../shared/protocol.ts';
import type { FromMachine } from './machine-messages.ts';

/** the notifications one machine may raise in a minute: the rest only show in the list */
const MAX_PER_MINUTE = 20;

/** what was last seen of a session: the requests that waited, the turns ended, whether it had failed */
interface Seen { asked: ReadonlySet<string>; turns: number; state: SessionInfo['state']; stopped?: boolean }

/** no NUL, which a desktop notification cannot take, and never more than a notification shows */
const plain = (text: string, max: number) => cut(text.replaceAll('\0', ''), max);

/** A session of a machine as its notifications name it: the machine first in the title, its words bounded. */
export function asNotified(session: SessionInfo, machine: string): SessionInfo {
  const bounded = ({ detail, questions, ...prompt }: PermissionPrompt): PermissionPrompt => ({
    ...prompt, detail: plain(detail, 2000),
    ...(questions ? { questions: questions.map((each) => ({ ...each, question: plain(each.question, 500) })) } : {}),
  });
  return {
    ...session,
    title: cut(`${machine} · ${session.title || session.name}`.replace(/\p{Cc}+/gu, ' '), 100),
    lastMessage: plain(session.lastMessage, 2000),
    ...(session.error ? { error: plain(session.error, 500) } : {}),
    permissions: session.permissions.map(bounded),
  };
}

/** Why a session seen as `before` now waits for the user, if it just started to; `asked` when a request is new. */
function started(before: Seen, session: SessionInfo): AttentionKind | null {
  const asked = session.permissions.findLast((prompt) => !before.asked.has(prompt.requestId));
  if (asked) return asked.questions || asked.secrets ? 'question' : 'permission';
  if (session.state === 'error') return before.state === 'error' ? null : 'error';
  // a turn that goes on by itself (a queued message, a usage limit) or that the user stopped needs no telling
  const ended = (session.state === 'wait' || session.state === 'done') && session.turns > before.turns;
  return ended && !before.stopped && !session.queued?.length && !session.pausedUntil ? 'finished' : null;
}

export class MachineNotices {
  /** by machine, then by session; a machine not in it has said nothing yet since this computer started */
  private readonly machines = new Map<string, Map<string, Seen>>();
  private readonly tell: (machine: string, kind: AttentionKind, session: SessionInfo) => void;
  /** when each machine last raised one, over the last minute */
  private readonly told = new Map<string, number[]>();

  constructor(tell: (machine: string, kind: AttentionKind, session: SessionInfo) => void) {
    this.tell = tell;
  }

  /** What the standing link of `machine` hears. */
  hear(machine: string, message: FromMachine) {
    if (message.t === 'machine') {
      const before = this.machines.get(machine);
      const now = new Map<string, Seen>();
      this.machines.set(machine, now);
      for (const session of message.sessions) {
        // at the first snapshot, what ended or failed before is old news; what still asks is not
        const known = before ? before.get(session.id) : { asked: new Set<string>(), turns: session.turns, state: session.state };
        this.see(machine, now, session, known);
      }
      return;
    }
    const sessions = this.machines.get(machine);
    if (!sessions) return;
    if (message.t === 'session') this.see(machine, sessions, message.session, sessions.get(message.session.id));
    else if (message.t === 'forgotten') sessions.delete(message.sessionId);
    else if (message.t === 'ev' && message.ev.k === 'end') {
      const seen = sessions.get(message.sessionId);
      if (seen) seen.stopped = !!message.ev.stopped;
    }
  }

  forget(machine: string) {
    this.told.delete(machine);
    this.machines.delete(machine);
  }

  private see(machine: string, sessions: Map<string, Seen>, session: SessionInfo, before: Seen = { asked: new Set(), turns: 0, state: 'starting' }) {
    // the count of turns can be told before the session is at rest: it counts once it is
    const busy = session.state === 'starting' || session.state === 'work' || session.state === 'perm';
    const counted = !busy && session.turns > before.turns;
    sessions.set(session.id, {
      asked: new Set(session.permissions.map((prompt) => prompt.requestId)),
      turns: busy ? before.turns : session.turns,
      state: session.state,
      ...(before.stopped && !counted ? { stopped: true } : {}),
    });
    const kind = started(before, session);
    if (kind && this.mayTell(machine)) this.tell(machine, kind, session);
  }

  private mayTell(machine: string): boolean {
    const now = Date.now();
    const recent = (this.told.get(machine) ?? []).filter((at) => now - at < 60_000);
    const may = recent.length < MAX_PER_MINUTE;
    this.told.set(machine, may ? [...recent, now] : recent);
    return may;
  }
}
