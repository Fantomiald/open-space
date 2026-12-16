import { use, useState } from 'react';
import { MAIN_ACCOUNT, PROVIDER_NAMES, type SessionInfo } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { asideQuestion, nativeView, ownCommand, tuning } from '../state/commands.ts';
import { readDraft, writeDraft } from '../state/drafts.ts';
import { contextLevel, isRunning, pauseLabel } from '../state/labels.ts';
import { isPaused, preferredAgent } from '../state/queue.ts';
import { closeCompact, compactClosed } from '../state/hints.ts';
import { useSessions } from '../state/sessions.ts';
import { useNow } from '../lib/useNow.ts';
import { AttachButton, AttachmentStrip } from './Attachments.tsx';
import { BackgroundTasks } from './BackgroundTasks.tsx';
import { CacheBand } from './CacheBand.tsx';
import { CommandField, useMentionable } from './CommandField.tsx';
import { AlertIcon, CloseIcon, CommandIcon, FileIcon, ImageIcon, PauseIcon, PencilIcon, PhoneIcon } from './Icons.tsx';
import { PendingStrip } from './PendingStrip.tsx';
import { useCan } from './useCan.ts';
import { runOwnCommand } from './ownCommands.ts';
import { TuneMenu } from './TuneMenu.tsx';
import type { Attachments } from './useAttachments.ts';
import { WindowCompactContext } from './useWindowDrag.ts';
import { usePhone } from '../lib/phone.ts';

/**
 * The message field of a session. During a turn, what the user sends waits in a queue (kept by the server) shown above
 * the field: it leaves when the turn ends, or at once with "Envoyer maintenant", which interrupts the turn. Pictures
 * go with the message (`attachments`, kept by Detail so they can be dropped anywhere on the panel).
 */
export function Composer({ session, attachments }: { session: SessionInfo; attachments: Attachments }) {
  // kept per session while it is not sent (App keys the composer by session)
  const [text, setTyped] = useState(() => readDraft(session.id));
  const setText = (next: string | ((current: string) => string)) => setTyped((current) => {
    const value = typeof next === 'function' ? next(current) : next;
    writeDraft(session.id, value);
    return value;
  });
  const sendText = useSessions((s) => s.sendText);
  const send = useSessions((s) => s.send);
  const openPalette = useSessions((s) => s.openPalette);
  const showPanel = useSessions((s) => s.showPanel);
  // a small window (several open, this one not zoomed): icons beside a one-line field
  const stacked = use(WindowCompactContext);
  const phone = usePhone();
  const people = useMentionable(session.id);
  const suggesting = useSessions((s) => s.preferences.promptSuggestions);
  const stopped = session.state === 'closed' || session.state === 'done' || session.state === 'error';
  const busy = session.state === 'starting' || session.state === 'work' || session.state === 'perm';
  const interruptible = isRunning(session);
  const queued = session.queued ?? [];
  const paused = isPaused(session);
  const own = attachments.items.length ? null : ownCommand(text);
  // during a turn a message waits for its end in the queue, unless it is one of Open Space's own commands (Session.send)
  const waits = busy && !own;
  /** a word from a command (/copy) shown in the emptied field for a moment */
  const [note, setNote] = useState<string | null>(null);
  const say = (word: string) => { setNote(word); window.setTimeout(() => setNote(null), 2000); };

  // "!command": run in the session's folder at once, without Claude, like Claude Code's bash mode
  // a linked phone has no shell of the computer's (server/device-scope.ts): "!" is then only text
  const shells = useCan('shell');
  const shellCommand = shells && text.startsWith('!') ? text.slice(1).trim() : null;
  const ready = shellCommand !== null ? shellCommand !== '' : (text.trim() !== '' || attachments.items.length > 0) && !attachments.preparing;
  const submit = () => {
    if (!ready) return;
    if (shellCommand !== null) {
      if (send({ t: 'shell', sessionId: session.id, command: shellCommand })) setText('');
      return;
    }
    // "/btw <question>": asked aside at once, even during a turn, without waiting in the queue (see AsidePanel)
    const question = asideQuestion(text);
    if (question !== null) {
      if (question && send({ t: 'aside', sessionId: session.id, question })) setText('');
      return;
    }
    // "/mcp", "/context", "/usage": Open Space's own view of it, in the panel, instead of Claude Code's line of text
    const view = attachments.items.length ? null : nativeView(text);
    if (view) { showPanel(view); setText(''); return; }
    // "/tag front", "/focus", "/copy"…: done by Open Space at once (ownCommands.ts)
    if (own) { if (runOwnCommand(own.name, own.argument, session, say)) setText(''); return; }
    // "/model sonnet", "/effort high": the same as the buttons below the field, so the session keeps it
    const tune = attachments.items.length ? null : tuning(text);
    if (tune) { if (send({ t: 'tune', sessionId: session.id, ...tune })) setText(''); return; }
    // the text and the pictures stay when they could not leave (too long, not connected), so nothing is lost
    if (sendText(session.id, text.trim(), attachments.uploads, attachments.files)) { setText(''); attachments.clear(); }
  };

  const unqueue = (queueId: string) => send({ t: 'unqueue', sessionId: session.id, queueId });
  /** Back in the field, before what is being typed there. */
  const edit = (queueId: string, message: string) => {
    if (!unqueue(queueId)) return;
    setText((current) => (current.trim() ? `${message}\n${current}` : message));
  };

  const words = t.composer.composer;
  const placeholder = note ?? (shellCommand !== null ? words.placeholderShell : stopped ? words.placeholderStopped
    : session.state === 'perm' ? words.placeholderPermission
      : busy ? words.placeholderBusy(session.name)
        : stacked || phone ? words.placeholderShort : words.placeholder);

  const sendLabel = shellCommand !== null ? words.run : asideQuestion(text) !== null ? words.askAside : stopped ? words.resumeAndSend : waits ? words.queue : words.send;
  const field = (
    <CommandField
      id={`composer-field-${session.id}`} label={words.fieldLabel(session.name)} value={text} onChange={setText} onSubmit={submit} placeholder={placeholder}
      onPaste={attachments.onPaste} shell={shells} cwd={session.cwd} own people={people} paths={{ sessionId: session.id }}
      suggestion={suggesting && !busy && !stopped && !note && !attachments.items.length ? session.suggestion : undefined}
    />
  );
  const tools = (
    <div className="cp-composer__tools">
      <Tooltip text={words.commands}>
        <button type="button" className="cp-icon-button" data-variant="outlined" aria-label={words.commands} onClick={() => openPalette(true, '/')}><CommandIcon /></button>
      </Tooltip>
      <TuneMenu tuning={session} cwd={session.cwd} onChange={(change) => send({ t: 'tune', sessionId: session.id, ...change })} compact={stacked} account={{ id: session.account ?? MAIN_ACCOUNT, onChange: (account) => send({ t: 'sessionAccount', sessionId: session.id, account }), started: session.resumable }} provider={session.untrusted ? undefined : { value: session.provider ?? 'claude', onChange: (to) => send({ t: 'switchProvider', sessionId: session.id, to }), started: true }} />
      <AttachButton attachments={attachments} />
      {session.background && <BackgroundTasks sessionId={session.id} tasks={session.background} compact={stacked} />}
    </div>
  );
  return (
    <form className="cp-composer" data-compact={stacked} onSubmit={(e) => { e.preventDefault(); submit(); }}>
      {queued.length > 0 && (
        <section className="cp-queue" aria-label={words.queueLabel}>
          <div className="cp-queue__head">
            <span>{words.queued(queued.length)}{paused ? words.leaveAtResume(queued.length) : busy ? words.leaveAtTurnEnd : ''}</span>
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
                <span className="cp-queue__text">{message.text}</span>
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
      <PendingStrip session={session} />
      {paused && <PauseBanner session={session} until={session.pausedUntil!} />}
      {session.provider && <ProviderBanner session={session} />}
      <CompactHint session={session} />
      <CacheBand session={session} />
      <AttachmentStrip attachments={attachments} />
      {field}
      <div className="cp-composer__actions">
        {tools}
        {/* while it works and nothing is written, the button stops it (Escape too); a message written joins the turn */}
        {interruptible && !ready ? (
          <Tooltip text={t.session.detail.interruptTitle}>
            <button
              type="button" className={stacked ? 'cp-icon-button' : 'cp-button'} data-variant="outlined" aria-label={t.session.detail.interrupt}
              disabled={session.state === 'starting'} onClick={() => send({ t: 'interrupt', sessionId: session.id })}
            ><PauseIcon />{!stacked && t.session.detail.interrupt}</button>
          </Tooltip>
        ) : !stacked && <button type="submit" className="cp-button" data-variant="primary" disabled={!ready}>{sendLabel}</button>}
      </div>
    </form>
  );
}

/** The usage limit paused the session: until when, what happens then, and a way not to wait. */
function PauseBanner({ session, until }: { session: SessionInfo; until: number }) {
  const send = useSessions((s) => s.send);
  const workerStatus = useSessions((s) => s.workerStatus);
  const order = useSessions((s) => s.preferences.providerFallbackOrder);
  const words = t.composer.composer;
  const now = useNow(60_000);
  const agent = session.untrusted ? null : preferredAgent(order, workerStatus);
  return (
    <div className="cp-compact-hint" data-level="paused" role="status">
      <PauseIcon />
      <span>{pauseLabel(until, new Date(now), 'sentence')}</span>
      {agent && (
        <button type="button" className="cp-button" data-size="small" title={words.goOnWithTitle(PROVIDER_NAMES[agent])} onClick={() => send({ t: 'switchProvider', sessionId: session.id, to: agent })}>
          {words.goOnWith(PROVIDER_NAMES[agent])}
        </button>
      )}
      <button type="button" className="cp-button" data-size="small" title={words.resumeNowTitle} onClick={() => send({ t: 'resumeNow', sessionId: session.id })}>
        {words.resumeNow}
      </button>
    </div>
  );
}

/** The session runs on Codex or Gemini: says so, and, when Claude's limit sent it there, offers to go back. */
function ProviderBanner({ session }: { session: SessionInfo }) {
  const send = useSessions((s) => s.send);
  const words = t.composer.composer;
  if (!session.provider) return null;
  return (
    <div className="cp-compact-hint" data-level="provider" role="status">
      <span>{session.limitHandoff ? words.onProviderLimit(PROVIDER_NAMES[session.provider]) : words.onProvider(PROVIDER_NAMES[session.provider])}</span>
      {session.limitHandoff && (
        <button type="button" className="cp-button" data-size="small" title={words.backToClaudeTitle} onClick={() => send({ t: 'switchProvider', sessionId: session.id, to: 'claude' })}>
          {words.backToClaude}
        </button>
      )}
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
      <button type="button" className="cp-button" data-size="small" title={words.compactTitle} onClick={() => sendText(session.id, words.compactCommand)}>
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
export function RemoteButton({ session }: { session: SessionInfo }) {
  const send = useSessions((s) => s.send);
  const words = t.session.remote;
  const state = session.remote?.state ?? 'off';
  return (
    <Tooltip text={session.remote ? words.on(words.states[session.remote.state]) : words.off}>
      <button
        type="button" className="cp-icon-button cp-remote-button" data-variant="outlined" data-state={state} aria-label="Remote Control" aria-pressed={!!session.remote}
        onClick={() => send({ t: 'remoteControl', sessionId: session.id, enabled: !session.remote })}
      >
        <PhoneIcon /><span className="cp-remote-button__dot" aria-hidden="true" />
      </button>
    </Tooltip>
  );
}
