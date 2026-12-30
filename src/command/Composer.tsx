import { memo, use, useEffect, useRef, useState } from 'react';
import type { Provider } from '../../shared/providers.ts';
import { MAIN_ACCOUNT, needsSignIn, providerCan, type SendWhen, type SessionInfo, type SlashCommand, type WorkerCli } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { heldMessages } from '../net/held.ts';
import { asideQuestion, nativeView, ownCommand, tuning } from '../state/commands.ts';
import { contextLevel, isRunning, pauseTime } from '../state/labels.ts';
import { displayName, isPaused } from '../state/queue.ts';
import { brief } from '../state/elements.ts';
import { closeCompact, compactClosed } from '../state/hints.ts';
import type { FeedItem } from '../state/feed.ts';
import { sentMessages } from '../state/recall.ts';
import { quotesOf, useQuotes, withQuotes } from '../state/quotes.ts';
import { useSessions } from '../state/sessions.ts';
import { Quotes } from './Quotes.tsx';
import { useNow } from '../lib/useNow.ts';
import { AttachmentStrip } from './Attachments.tsx';
import { ComposerTools, useDraftDictation } from './ComposerTools.tsx';
import { CacheBand } from './CacheBand.tsx';
import { ContextMeter } from './ClaudeViews.tsx';
import { CommandField, useMentionable } from './CommandField.tsx';
import { useNamedTools } from './useNamedTools.ts';
import { DictationNote } from './Dictation.tsx';
import { AlertIcon, CloseIcon, FileIcon, ImageIcon, PauseIcon, PencilIcon, SendUpIcon, SquareStopIcon } from './Icons.tsx';
import type { PlanItem } from '../../shared/protocol.ts';
import { PlanStrip } from './PlanStrip.tsx';
import { PendingStrip } from './PendingStrip.tsx';
import { UnsentStrip } from './UnsentStrip.tsx';
import { useCan } from './useCan.ts';
import { runOwnCommand } from './ownCommands.ts';
import { TuneMachine, TuneMenu } from './TuneMenu.tsx';
import type { Attachments } from './useAttachments.ts';
import { useDraft } from './useDraft.ts';
import { shortcutKeys, shortcutText } from './useShortcut.ts';
import { WindowCompactContext } from './useWindowDrag.ts';
import { usePhone } from '../lib/phone.ts';
import { agentName } from '../state/agent-name.ts';
import { homeOf } from '../state/machines.ts';
import { ProviderLogo } from './AgentBadge.tsx';
import { useRelays } from './useRelays.ts';
import { SignInButton } from './AccountAction.tsx';
import { accountName } from './Accounts.tsx';

const NO_COMMANDS: readonly SlashCommand[] = [];

const NO_PLAN: readonly PlanItem[] = [];
const NO_ITEMS: readonly FeedItem[] = [];
const CUT_KEYS = shortcutText(shortcutKeys('Mod+Shift+Enter'));

/**
 * The message field of a session. During a turn, what the user sends waits in a queue (kept by the server) shown above
 * the field: it leaves when the turn ends, or at once with "Envoyer maintenant", which interrupts the turn. Pictures
 * go with the message (`attachments`, kept by Detail so they can be dropped anywhere on the panel).
 */
export const Composer = memo(function Composer({ session, plan = NO_PLAN, items = NO_ITEMS, attachments }: { session: SessionInfo; plan?: readonly PlanItem[]; items?: readonly FeedItem[]; attachments: Attachments }) {
  // kept per session while it is not sent (App keys the composer by session)
  const fieldId = `composer-field-${session.id}`;
  const draft = useDraft(session.id, fieldId);
  const { text, setText } = draft;
  const returned = useSessions((s) => s.returned[session.id]);
  const takeBack = useSessions((s) => s.takeBack);
  useEffect(() => {
    if (!returned) return;
    takeBack(session.id);
    setText((current) => (current.trim() ? `${returned}\n${current}` : returned));
  }, [returned, session.id, takeBack, setText]);
  const quotes = useQuotes(quotesOf(session.id));
  const sendText = useSessions((s) => s.sendText);
  const send = useSessions((s) => s.send);
  const openPalette = useSessions((s) => s.openPalette);
  const showPanel = useSessions((s) => s.showPanel);
  // a small window (several open, this one not zoomed): icons beside a one-line field
  const stacked = use(WindowCompactContext);
  const phone = usePhone();
  const agents = useSessions((s) => homeOf(s, session).preferences?.agents);
  const agent = agentName(session.provider ?? 'claude', { agents });
  const people = useMentionable(session.id);
  const namedTools = useNamedTools(session.account ?? MAIN_ACCOUNT, session.provider ?? null, session.machine);
  const suggesting = useSessions((s) => s.preferences.promptSuggestions) && providerCan(session.provider, 'suggestions');
  const stopped = session.state === 'closed' || session.state === 'done' || session.state === 'error';
  const busy = session.state === 'starting' || session.state === 'work' || session.state === 'perm';
  const interruptible = isRunning(session);
  const queued = (session.queued ?? []).filter((message) => !message.quiet);
  const paused = isPaused(session);
  const own = attachments.items.length ? null : ownCommand(text, session.provider);
  // during a turn a message waits for its end in the queue, unless it is one of Snowkite's own commands (Session.send)
  const waits = busy && !own;
  /** a word from a command (/copy) shown in the emptied field for a moment */
  const [note, setNote] = useState<string | null>(null);
  const say = (word: string) => { setNote(word); window.setTimeout(() => setNote(null), 2000); };

  // "!command": run in the session's folder at once, without Claude, like Claude Code's bash mode
  // a linked phone has no shell of the computer's (server/src/devices/linked/device_scope.rs): "!" is then only text
  const shells = useCan('shell', session);
  const inspects = useCan('inspect', session);
  const shellCommand = shells && text.startsWith('!') ? text.slice(1).trim() : null;
  const ready = shellCommand !== null ? shellCommand !== '' : (text.trim() !== '' || quotes.length > 0 || attachments.items.length > 0) && !attachments.preparing;
  const deliver = (when?: SendWhen) => {
    if (!ready) return;
    if (shellCommand !== null) {
      if (send({ t: 'shell', sessionId: session.id, command: shellCommand })) setText('');
      return;
    }
    // "/btw <question>": asked aside at once, even during a turn, without waiting in the queue (see AsidePanel)
    const question = providerCan(session.provider, 'aside') ? asideQuestion(text) : null;
    if (question !== null) {
      if (question && send({ t: 'aside', sessionId: session.id, question })) setText('');
      return;
    }
    // "/mcp", "/context", "/usage": Snowkite's own view of it, in the panel, instead of Claude Code's line of text
    const view = attachments.items.length ? null : nativeView(text, session.provider);
    if (view) { showPanel(view); setText(''); return; }
    // "/tag front", "/focus", "/copy"…: done by Snowkite at once (ownCommands.ts)
    if (own) { if (runOwnCommand(own.name, own.argument, session, say)) setText(''); return; }
    // "/model sonnet", "/effort high": the same as the buttons below the field, so the session keeps it
    if (!providerCan(session.provider, 'effort') && /^\/effort(\s|$)/.test(text.trim())) { say(words.claudeOnly); return; }
    const tune = attachments.items.length ? null : tuning(text, session.provider);
    if (tune) { if (send({ t: 'tune', sessionId: session.id, ...tune })) setText(''); return; }
    // the text and the pictures stay when they could not leave (too long, not connected), so nothing is lost
    if (sendText(session.id, withQuotes(text.trim(), quotes, attachments.pictures), attachments.uploads, attachments.files, when)) { heldMessages.attach(session.id, attachments.items); setText(''); useQuotes.getState().clear(session.id); attachments.clear(); }
  };

  const submit = () => deliver(waits ? 'steer' : undefined);
  const cut = () => deliver('cut');

  const unqueue = (queueId: string) => send({ t: 'unqueue', sessionId: session.id, queueId });
  /** Back in the field, before what is being typed there. */
  const beforeTyped = (message: string) => setText((current) => (current.trim() ? `${message}\n${current}` : message));
  const edit = (queueId: string, message: string) => { if (unqueue(queueId)) beforeTyped(message); };

  const words = t.composer.composer;
  const placeholder = note ?? (shellCommand !== null ? words.placeholderShell : stopped ? words.placeholderStopped
    : session.state === 'perm' ? words.placeholderPermission
      : busy ? (session.steers ? words.placeholderBusy : words.placeholderQueue(agent))
        : stacked || phone ? words.placeholderShort : words.placeholder);

  const aside = providerCan(session.provider, 'aside') && asideQuestion(text) !== null;
  const chooses = interruptible && session.state !== 'starting' && ready && waits && shellCommand === null && !aside;
  const steers = !!session.steers && !text.trimStart().startsWith('/');
  const sendLabel = shellCommand !== null ? words.run : aside ? words.askAside : stopped ? words.resumeAndSend : waits ? words.queue : words.send;
  const field = (
    <CommandField
      id={fieldId} label={words.fieldLabel(displayName(session))} value={text} onChange={setText} onSubmit={submit} onCut={chooses ? cut : undefined} sent={() => sentMessages(items)} placeholder={placeholder}
      onPaste={attachments.onPaste} shell={shells} cwd={session.cwd} agentCommands={session.provider ? session.commands ?? NO_COMMANDS : undefined} own provider={session.provider ?? 'claude'} people={people} tools={namedTools} paths={{ sessionId: session.id }}
      suggestion={suggesting && !busy && !stopped && !note && !attachments.items.length ? session.suggestion : undefined}
    />
  );
  const [folded, setFolded] = useState(true);
  const pressed = useRef(false);
  useEffect(() => {
    const down = () => { pressed.current = true; }, up = () => { setTimeout(() => { pressed.current = false; }, 150); };
    window.addEventListener('pointerdown', down, true);
    window.addEventListener('pointerup', up, true);
    return () => { window.removeEventListener('pointerdown', down, true); window.removeEventListener('pointerup', up, true); };
  }, []);
  const foldOnceReleased = (form: HTMLFormElement) => { if (pressed.current) setTimeout(() => foldOnceReleased(form), 60); else if (!form.contains(document.activeElement)) setFolded(true); };
  const dictation = useDraftDictation(draft, session.id, fieldId);
  const tools = (
    <ComposerTools attachments={attachments} draft={draft} dictation={dictation} onCommands={() => openPalette(true, '/')}>
      <TuneMachine value={session.machine}>
        <TuneMenu tuning={session.provider ? { ...session, model: session.providerModels?.[session.provider] ?? '', chosen: session.providerOptions?.[session.provider] } : session} cwd={session.cwd} onChange={(change) => send({ t: 'tune', sessionId: session.id, ...change })} title={displayName(session)} account={session.machine ? undefined : { id: session.account ?? MAIN_ACCOUNT, onChange: (account) => send({ t: 'sessionAccount', sessionId: session.id, account }), started: session.resumable }} provider={{ value: session.provider ?? 'claude', onChange: (to) => send({ t: 'switchProvider', sessionId: session.id, to }), started: true, ...(session.untrusted ? { blocked: t.composer.tune.providerUntrusted } : {}) }} />
      </TuneMachine>
      {inspects && session.context?.max ? <ContextMeter sessionId={session.id} context={session.context} /> : null}
    </ComposerTools>
  );
  return (
    <form className="cp-composer" data-compact={stacked} data-folded={(folded && !text && !attachments.items.length) || undefined} onFocus={() => setFolded(false)} onBlur={(e) => foldOnceReleased(e.currentTarget)} onSubmit={(e) => { e.preventDefault(); submit(); }}>
      {queued.length > 0 && (
        <section className="cp-queue" aria-label={words.queueLabel}>
          <div className="cp-queue__head">
            <span>{words.queued(queued.length)}{paused ? words.leaveAtResume(queued.length) : queued.some((message) => message.held) ? words.onHold : queued.every((message) => message.steering) ? words.readNext(queued.length) : busy ? words.leaveAtTurnEnd(queued.length) : ''}</span>
            {!paused && (
              <button
                type="button" className="cp-button" data-variant="primary" onClick={() => send({ t: 'sendNow', sessionId: session.id })}
                title={busy ? words.sendNowTitle : undefined}
              >
                {busy ? words.sendNow : words.send}
              </button>
            )}
          </div>
          <ol className="cp-queue__list">
            {queued.map((message) => (
              <li key={message.id} className="cp-queue__item">
                <span className="cp-queue__text">{message.sender ? `${message.sender.name}: ${message.text}` : brief(message.text)}</span>
                {message.images ? <span className="cp-queue__images" title={words.images(message.images)}><ImageIcon />{message.images}</span> : null}
                {message.files ? <span className="cp-queue__images" title={words.files(message.files)}><FileIcon />{message.files}</span> : null}
                <Tooltip text={words.edit}>
                  <button type="button" className="cp-icon-button" aria-label={words.editLabel} onClick={() => edit(message.id, message.text)}><PencilIcon /></button>
                </Tooltip>
                <Tooltip text={words.remove}>
                  <button type="button" className="cp-icon-button" aria-label={words.removeLabel} onClick={() => unqueue(message.id)}><CloseIcon /></button>
                </Tooltip>
              </li>
            ))}
          </ol>
        </section>
      )}
      <UnsentStrip sessionId={session.id} onEdit={beforeTyped} />
      <PendingStrip session={session} />
      {(busy || !session.pending?.length) && <PlanStrip plan={plan} />}
      {paused && <PauseBanner session={session} until={session.pausedUntil!} />}
      {session.signedOut && !busy && <SignedOutBanner session={session} />}
      {session.limitOrigin && !paused && !session.pendingSwitch && <OriginBanner session={session} origin={session.limitOrigin} />}
      {session.pendingSwitch && <PendingSwitchBanner session={session} to={session.pendingSwitch.to} />}
      {!dictation.note && providerCan(session.provider, 'compact') && <CompactHint session={session} />}
      {!dictation.note && providerCan(session.provider, 'cacheTimer') && <CacheBand session={session} />}
      <DictationNote dictation={dictation} />
      <Quotes field={session.id} attachments={attachments} />
      <AttachmentStrip attachments={attachments} apart={quotes} />
      {field}
      <div className="cp-composer__actions" data-dictating={dictation.phase !== 'idle' || undefined}>
        {tools}
        {/* while it works and nothing is written, the button stops it (Escape too); a message written joins the turn */}
        {interruptible && !ready ? (
          <Tooltip text={t.session.detail.interruptTitle}>
            <button
              type="button" className="cp-composer__send" data-stop aria-label={t.session.detail.interrupt}
              disabled={session.state === 'starting'} onClick={() => send({ t: 'interrupt', sessionId: session.id })}
            ><SquareStopIcon /></button>
          </Tooltip>
        ) : chooses ? (
          <div className="cp-composer__choices">
            <Tooltip text={words.cutAndSend(CUT_KEYS)}>
              <button type="button" className="cp-button" onClick={cut}>{words.sendNow}</button>
            </Tooltip>
            <Tooltip text={steers ? words.sendAlongTitle : words.queueTitle(agent)}>
              <button type="submit" className="cp-button" data-variant="primary">{steers ? words.sendAlong : words.queue}</button>
            </Tooltip>
          </div>
        ) : (
          <Tooltip text={sendLabel}>
            <button type="submit" className="cp-composer__send" aria-label={sendLabel} disabled={!ready}><SendUpIcon /></button>
          </Tooltip>
        )}
      </div>
    </form>
  );
});

/** A usage limit paused the session: whose, until when, and the ways not to wait: the first agent that can take over, or trying again. */
function PauseBanner({ session, until }: { session: SessionInfo; until: number }) {
  const send = useSessions((s) => s.send);
  const preferences = useSessions((s) => homeOf(s, session).preferences ?? s.preferences);
  const words = t.composer.composer;
  const now = useNow(60_000);
  const [relay] = useRelays([session]);
  return (
    <div className="cp-compact-hint" data-level="paused" role="status">
      <PauseIcon />
      <span>{words.atLimit(agentName(session.provider ?? 'claude', preferences), pauseTime(until, new Date(now)))}</span>
      {relay && (
        <button type="button" className="cp-button" data-size="small" title={words.goOnWithTitle(agentName(relay, preferences))} onClick={() => send({ t: 'switchProvider', sessionId: session.id, to: relay })}>
          {words.goOnWith(agentName(relay, preferences))}
        </button>
      )}
      <button type="button" className="cp-button" data-size="small" title={words.tryAgainTitle} onClick={() => send({ t: 'resumeNow', sessionId: session.id })}>
        {words.tryAgain}
      </button>
    </div>
  );
}

function SignedOutBanner({ session }: { session: SessionInfo }) {
  const account = useSessions((s) => (session.machine ? undefined : s.accounts.find((each) => each.id === (session.account ?? MAIN_ACCOUNT))));
  const machine = useSessions((s) => (session.machine ? (s.machines[session.machine]?.name ?? session.machine) : null));
  const words = t.composer.composer;
  const elsewhere = machine === null ? words.signedOutElsewhere : words.signedOutThere(machine);
  return (
    <div className="cp-compact-hint" data-level="paused" role="status">
      <AlertIcon />
      <span>{account ? words.signedOut(accountName(account)) : elsewhere}</span>
      {account && needsSignIn(account) && <SignInButton account={account} small />}
    </div>
  );
}

/** A switch of agent asked during a turn waits for its end: says so, and lets the user keep the current agent instead. */
function PendingSwitchBanner({ session, to }: { session: SessionInfo; to: WorkerCli | 'claude' }) {
  const send = useSessions((s) => s.send);
  const agents = useSessions((s) => homeOf(s, session).preferences?.agents);
  const words = t.composer.composer;
  return (
    <div className="cp-compact-hint" data-level="provider" role="status">
      <ProviderLogo provider={to} />
      <span>{words.pendingSwitch(agentName(to, { agents }))}</span>
      <button type="button" className="cp-button" data-size="small" title={words.cancelSwitchTitle} onClick={() => send({ t: 'switchProvider', sessionId: session.id, to: session.provider ?? 'claude' })}>
        {words.cancelSwitch}
      </button>
    </div>
  );
}

/** A usage limit made the session leave its agent: says until when, then offers to go back or stay. */
function OriginBanner({ session, origin }: { session: SessionInfo; origin: NonNullable<SessionInfo['limitOrigin']> }) {
  const send = useSessions((s) => s.send);
  const preferences = useSessions((s) => homeOf(s, session).preferences ?? s.preferences);
  const words = t.composer.composer;
  const now = useNow(60_000);
  const here = session.provider ?? 'claude';
  const [home, running] = [agentName(origin.agent, preferences), agentName(here, preferences)];
  const waiting = origin.backAt !== undefined && origin.backAt > now;
  const move = (to: Provider) => send({ t: 'switchProvider', sessionId: session.id, to });
  return (
    <div className="cp-compact-hint" data-level="provider" data-provider={session.provider} role="status">
      <ProviderLogo provider={here} />
      <span>{waiting ? words.meanwhile(running, home, pauseTime(origin.backAt!, new Date(now))) : words.isBack(home)}</span>
      {!waiting && <button type="button" className="cp-button" data-size="small" title={words.backToTitle(home)} onClick={() => move(origin.agent)}>{words.backTo(home)}</button>}
      {!waiting && <button type="button" className="cp-button" data-size="small" onClick={() => move(here)}>{words.stayOn(running)}</button>}
    </div>
  );
}

/**
 * Says, right where the user types, when a long conversation is worth compacting (every message reads it all again,
 * which wears down the usage limits), with the button that does it, told what to keep to go on (compactCommand).
 */
function CompactHint({ session }: { session: SessionInfo }) {
  const sendText = useSessions((s) => s.sendText);
  const [, refresh] = useState(0);
  const level = contextLevel(session.context);
  const key = `${session.conversationId ?? session.id}:${level}`;
  if ((level !== 'rising' && level !== 'high') || compactClosed(key)) return null;
  const words = t.session.context;
  const percent = Math.min(100, Math.round((session.context!.used / session.context!.max) * 100));
  return (
    <div className="cp-compact-hint" data-level={level} role="note">
      <AlertIcon />
      <span>{words.level(t.common.percent(percent))}</span>
      <button type="button" className="cp-button" data-size="small" onClick={() => sendText(session.id, words.compactCommand)}>
        {words.compact}
      </button>
      <Tooltip text={words.hide}>
        <button type="button" className="cp-icon-button" aria-label={words.hide} onClick={() => { closeCompact(key); refresh((count) => count + 1); }}>
          <CloseIcon />
        </button>
      </Tooltip>
    </div>
  );
}

/** Remote Control: the phone, with a dot that says whether it is on; what it does and where it is at in its tooltip. */
