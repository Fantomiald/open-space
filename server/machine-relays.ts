// What passes between the pages of this computer and the machines it drives (server/machine-link.ts): one standing link
// to each machine, for its state and the last sessions known, and one of its own for each open page, so that what is per
// page on a server stays per page (the terminal attached, the search of conversations). A message of a page that names a
// machine goes there or nowhere: it is never handled here.
import { randomUUID } from 'node:crypto';
import { namedMachine, QUIET, type MachineInfo, type MachineKnown, type MachineLinking } from '../shared/machines.ts';
import type { AttentionKind, ClientMessage, ServerMessage, SessionInfo, SessionOptions } from '../shared/protocol.ts';
import { deviceMaySwitch, deviceSession } from './device-scope.ts';
import { st } from './i18n/index.ts';
import { MachineLink, type LinkOptions } from './machine-link.ts';
import type { FromMachine } from './machine-messages.ts';
import { asNotified, MachineNotices } from './machine-notices.ts';
import type { Dial, Machine, Machines } from './machines.ts';
import { refusal, typedIn } from './messages.ts';

export interface RelayOptions {
  machines: Machines;
  /** the version of Atrium here */
  version: string;
  /** the name this computer gives itself to a machine it links */
  as: string;
  /** the list of machines, or the link being made, changed: `message()` again to the pages */
  onChange: () => void;
  /** a session of a machine starts to wait for the user, told once whatever the link does (server/machine-notices.ts) */
  onAttention?: (kind: AttentionKind, session: SessionInfo) => void;
  dial?: Dial;
  timing?: NonNullable<LinkOptions['timing']>;
  pollMs?: number;
}

export interface PageRelay {
  /** Passes on what a page sent about a machine (`phone`: a phone without full access); false for what is this computer's. */
  route: (message: ClientMessage & { machine?: string }, phone: boolean) => boolean;
  close: () => void;
}

/** what the standing link knows of a machine */
interface Standing { link: MachineLink; sessions: Map<string, SessionInfo>; claude: boolean; starting: Map<string, Starting> }
/** a session asked of a machine by start(), until it says it started or why not */
interface Starting { done: (session: SessionInfo) => void; failed: (why: string) => void }
/** how long a machine has to start a session */
const START_MS = 60_000;

/** A message as a phone's scope lets it go to a machine, held to what it may start or move here (device-scope.ts); null when it may not. */
function ofPhone(message: ClientMessage, { sessions, claude }: Standing): ClientMessage | null {
  if (message.t === 'create') {
    // no account of the machine: the phone does not know which one is paid per use
    const options = deviceSession(message.options, () => true, claude);
    return options ? { ...message, options } : null;
  }
  if (message.t === 'switchProvider' && !deviceMaySwitch(message.to, sessions.get(message.sessionId))) return null;
  return message;
}

/** Closes and forgets the links of the machines no longer `known`. */
function drop<T>(kept: Map<string, T>, known: ReadonlySet<string>, linkOf: (value: T) => MachineLink) {
  for (const [id, value] of kept) if (!known.has(id)) {
    linkOf(value).close();
    kept.delete(id);
  }
}

export class MachineRelays {
  private readonly options: RelayOptions;
  private readonly standing = new Map<string, Standing>();
  /** the open pages: what each is sent, and its link to each machine */
  private readonly pages = new Map<(message: ServerMessage) => void, Map<string, MachineLink>>();
  private pairing: AbortController | undefined;
  private linking: MachineLinking | null = null;
  private readonly notices = new MachineNotices((id, kind, session) => this.options.onAttention?.(kind, this.named(id, session)));

  constructor(options: RelayOptions) {
    this.options = options;
    for (const id of this.linked()) this.standing.set(id, this.follow(id));
  }

  /** The machines, each with the last sessions known of it (hello.machines). */
  list(): MachineKnown[] {
    return this.options.machines.list().map((machine) => ({ ...this.info(machine), sessions: [...this.standing.get(machine.id)?.sessions.values() ?? []] }));
  }

  /** A session of a machine as its notifications name it; undefined when no machine has it. */
  session(sessionId: string): SessionInfo | undefined {
    for (const [id, { sessions }] of this.standing) {
      const session = sessions.get(sessionId);
      if (session) return this.named(id, session);
    }
    return undefined;
  }

  /** Starts a session on a machine for an agent of this computer; throws why not. */
  start(id: string, options: Omit<SessionOptions, 'ref' | 'account' | 'background' | 'trust'>, waitMs = START_MS): Promise<SessionInfo> {
    const name = this.options.machines.get(id)?.name ?? '';
    const standing = this.standing.get(id);
    if (standing?.link.state !== 'online') return Promise.reject(new Error(st.machines.offline(name)));
    const ref = randomUUID();
    return new Promise<SessionInfo>((resolve, reject) => {
      const late = setTimeout(() => reject(new Error(st.machines.startUnknown(name))), waitMs);
      standing.starting.set(ref, { done: (session) => { clearTimeout(late); resolve(session); }, failed: (why) => { clearTimeout(late); reject(new Error(why)); } });
      if (!standing.link.send({ t: 'create', options: { ...options, ref } })) standing.starting.get(ref)?.failed(st.machines.notThere(name));
    }).finally(() => standing.starting.delete(ref));
  }

  message(): ServerMessage {
    return { t: 'machines', machines: this.options.machines.list().map((machine) => this.info(machine)), linking: this.linking };
  }

  /** Links the machine that printed `address`, saying the digits to compare, or why not (`linking` of `message()`). */
  async link(address: string): Promise<void> {
    this.pairing?.abort();
    const pairing = new AbortController();
    this.pairing = pairing;
    const tell = (linking: MachineLinking | null) => {
      if (pairing.signal.aborted) return;
      this.linking = linking;
      this.options.onChange();
    };
    tell({});
    const { machines, as, dial, pollMs } = this.options;
    try {
      await machines.pair({ link: address, as, signal: pairing.signal, onCode: (code) => tell({ code }), ...(dial ? { dial } : {}), ...(pollMs ? { pollMs } : {}) });
      tell(null);
      this.sync();
    } catch (error) {
      tell({ error: error instanceof Error ? error.message : String(error) });
    }
  }

  cancel() {
    this.pairing?.abort();
    this.linking = null;
    this.options.onChange();
  }

  rename(id: string, name: string) {
    if (this.options.machines.rename(id, name)) this.options.onChange();
  }

  /** The machine forgets this computer while it is still there to be told, then its key goes and every link closes. */
  remove(id: string) {
    this.standing.get(id)?.link.unlink();
    if (this.options.machines.remove(id)) this.sync();
  }

  retry(id: string) {
    this.standing.get(id)?.link.retry();
    for (const links of this.pages.values()) links.get(id)?.retry();
  }

  /** A page just opened: its own link to each machine, what they say sent with `send`. */
  page(send: (message: ServerMessage) => void): PageRelay {
    const links = new Map<string, MachineLink>();
    this.pages.set(send, links);
    for (const id of this.linked()) links.set(id, this.openFor(send, id));
    return {
      route: (message, phone) => this.route(links, send, message, phone),
      close: () => {
        // what this page sent and the machine has not taken yet still goes, with the page closed or reloaded
        for (const [id, link] of links) {
          this.standing.get(id)?.link.adopt(link);
          link.close();
        }
        this.pages.delete(send);
      },
    };
  }

  close() {
    this.pairing?.abort();
    for (const { link } of this.standing.values()) link.close();
    for (const links of this.pages.values()) for (const link of links.values()) link.close();
    this.standing.clear();
    this.pages.clear();
  }

  private named(id: string, session: SessionInfo): SessionInfo {
    return asNotified(session, this.options.machines.get(id)?.name ?? '');
  }

  private route(links: Map<string, MachineLink>, send: (message: ServerMessage) => void, message: ClientMessage & { machine?: string }, phone: boolean): boolean {
    const id = namedMachine(message);
    if (id === null) return false;
    const typed = typedIn(message);
    const refuse = (text: string) => send({ ...refusal(message, text), ...(typed ? { back: [typed] } : {}) });
    const machine = this.options.machines.get(id), standing = this.standing.get(id), link = links.get(id);
    if (!machine) {
      refuse(st.machines.gone);
      return true;
    }
    if (!standing || link?.state !== 'online') {
      const text = st.machines.offline(machine.name);
      // the page waits for this answer to show why no tab opened
      if (message.t === 'terminalOpen') send({ t: 'terminalOpened', requestId: message.requestId, error: text, machine: id });
      else if (!QUIET.has(message.t)) refuse(text);
      return true;
    }
    const sent = phone ? ofPhone(message, standing) : message;
    if (!sent) refuse(st.devices.forbidden);
    else if (!link.send(sent)) refuse(st.machines.notThere(machine.name));
    return true;
  }

  /** the machines that still know this computer */
  private linked(): string[] {
    return this.options.machines.list().flatMap((machine) => (machine.cookie ? [machine.id] : []));
  }

  private info({ id, name, address, cookie }: Machine): MachineInfo {
    const link = this.standing.get(id)?.link;
    const { version, seenAt } = link ?? {};
    const state = cookie ? link?.state ?? 'connecting' : 'revoked';
    return { id, name, address, state, ...(version ? { version } : {}), ...(seenAt ? { seenAt } : {}) };
  }

  private open(id: string, onMessage: (message: FromMachine) => void, onState?: LinkOptions['onState']): MachineLink {
    const { machines, version, dial, timing } = this.options;
    return new MachineLink({ machines, id, version, onMessage, ...(onState ? { onState } : {}), ...(dial ? { dial } : {}), ...(timing ? { timing } : {}) });
  }

  /** The link of a page, which is told when it drops: the state in `message()` is the standing link's. */
  private openFor(send: (message: ServerMessage) => void, id: string): MachineLink {
    return this.open(id, (message) => send(message as ServerMessage), (state) => { if (state !== 'online') send({ t: 'machineCut', id }); });
  }

  private follow(id: string): Standing {
    const sessions = new Map<string, SessionInfo>();
    const started = (session: SessionInfo) => { if (session.ref) standing.starting.get(session.ref)?.done(session); };
    const standing: Standing = {
      sessions, claude: false, starting: new Map(),
      link: this.open(id, (message) => {
        if (message.t === 'machine') {
          sessions.clear();
          for (const session of message.sessions) {
            sessions.set(session.id, session);
            started(session);
          }
          standing.claude = message.hello.claude.found;
        } else if (message.t === 'session') {
          sessions.set(message.session.id, message.session);
          started(message.session);
        } else if (message.t === 'toast' && message.ref) standing.starting.get(message.ref)?.failed(message.text);
        else if (message.t === 'trustNeeded') for (const each of standing.starting.values()) each.failed(st.machines.trustThere(message.cwd));
        else if (message.t === 'forgotten') sessions.delete(message.sessionId);
        else if (message.t === 'claude') standing.claude = message.claude.found;
        this.notices.hear(id, message);
      }, (state) => {
        // a machine that cannot be worked with shows no session
        if (state === 'older' || state === 'newer' || state === 'revoked') sessions.clear();
        this.options.onChange();
      }),
    };
    return standing;
  }

  /** Opens the links of a machine just linked, closes every one of a machine that is gone. */
  private sync() {
    const linked = this.linked();
    const known = new Set(this.options.machines.list().map((machine) => machine.id));
    for (const id of this.standing.keys()) if (!known.has(id)) this.notices.forget(id);
    drop(this.standing, known, ({ link }) => link);
    for (const id of linked) if (!this.standing.has(id)) this.standing.set(id, this.follow(id));
    for (const [send, links] of this.pages) {
      drop(links, known, (link) => link);
      for (const id of linked) if (!links.has(id)) links.set(id, this.openFor(send, id));
    }
    this.options.onChange();
  }
}
