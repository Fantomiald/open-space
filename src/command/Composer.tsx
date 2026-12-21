import { use, useState } from 'react';
import { MAIN_ACCOUNT, providerCan, type SessionInfo, type SlashCommand, type WorkerCli } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { asideQuestion, nativeView, ownCommand, tuning } from '../state/commands.ts';
import { withDictated } from '../state/dictation.ts';
import { readDraft, writeDraft } from '../state/drafts.ts';
import { contextLevel, isRunning, pauseLabel } from '../state/labels.ts';
import { claudeCanResume, displayName, isPaused, preferredAgent } from '../state/queue.ts';
import { closeCompact, compactClosed } from '../state/hints.ts';
import { useSessions } from '../state/sessions.ts';
import { useNow } from '../lib/useNow.ts';
import { AddMenu, AttachmentStrip } from './Attachments.tsx';
import { CacheBand } from './CacheBand.tsx';
import { ContextMeter } from './ClaudeViews.tsx';
import { CommandField, useMentionable } from './CommandField.tsx';
import { Dictation, DictationNote, useDictation } from './Dictation.tsx';
import { AlertIcon, ClaudeIcon, CloseIcon, FileIcon, ImageIcon, PauseIcon, PencilIcon, SendUpIcon, SquareStopIcon } from './Icons.tsx';
import { PendingStrip } from './PendingStrip.tsx';
import { useCan } from './useCan.ts';
import { runOwnCommand } from './ownCommands.ts';
import { TuneMenu } from './TuneMenu.tsx';
import type { Attachments } from './useAttachments.ts';
import { WindowCompactContext } from './useWindowDrag.ts';
import { usePhone } from '../lib/phone.ts';
import { agentName } from '../state/agent-name.ts';
import { AgentLogo } from './ProviderChip.tsx';

const NO_COMMANDS: readonly SlashCommand[] = [];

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
  const suggesting = useSessions((s) => s.preferences.promptSuggestions) && providerCan(session.provider, 'suggestions');
  const stopped = session.state === 'closed' || session.state === 'done' || session.state === 'error';
  const busy = session.state === 'starting' || session.state === 'work' || session.state === 'perm';
  const interruptible = isRunning(session);
  const queued = (session.queued ?? []).filter((message) => !message.quiet);
  const paused = isPaused(session);
  const own = attachments.items.length ? null : ownCommand(text, session.provider);
  // during a turn a message waits for its end in the queue, unless it is one of Open Space's own commands (Session.send)
  const waits = busy && !own;
  /** a word from a command (/copy) shown in the emptied field for a moment */
  const [note, setNote] = useState<string | null>(null);
  const say = (word: string) => { setNote(word); window.setTimeout(() => setNote(null), 2000); };

  // "!command": run in the session's folder at once, without Claude, like Claude Code's bash mode
  // a linked phone has no shell of the computer's (server/device-scope.ts): "!" is then only text
  const shells = useCan('shell');
  const inspects = useCan('inspect');
  const shellCommand = shells && text.startsWith('!') ? text.slice(1).trim() : null;
  const ready = shellCommand !== null ? shellCommand !== '' : (text.trim() !== '' || attachments.items.length > 0) && !attachments.preparing;
  const submit = () => {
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
    // "/mcp", "/context", "/usage": Open Space's own view of it, in the panel, instead of Claude Code's line of text
    const view = attachments.items.length ? null : nativeView(text, session.provider);
    if (view) { showPanel(view); setText(''); return; }
    // "/tag front", "/focus", "/copy"…: done by Open Space at once (ownCommands.ts)
    if (own) { if (runOwnCommand(own.name, own.argument, session, say)) setText(''); return; }
    // "/model sonnet", "/effort high": the same as the buttons below the field, so the session keeps it
    if (!providerCan(session.provider, 'effort') && /^\/effort(\s|$)/.test(text.trim())) { say(words.claudeOnly); return; }
    const tune = attachments.items.length ? null : tuning(text, session.provider);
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
      : busy ? words.placeholderBusy
        : stacked || phone ? words.placeholderShort : words.placeholder);

  const sendLabel = shellCommand !== null ? words.run : providerCan(session.provider, 'aside') && asideQuestion(text) !== null ? words.askAside : stopped ? words.resumeAndSend : waits ? words.queue : words.send;
  const fieldId = `composer-field-${session.id}`;
  const field = (
    <CommandField
      id={fieldId} label={words.fieldLabel(displayName(session))} value={text} onChange={setText} onSubmit={submit} placeholder={placeholder}
      onPaste={attachments.onPaste} shell={shells} cwd={session.cwd} agentCommands={session.provider ? session.commands ?? NO_COMMANDS : undefined} own provider={session.provider ?? 'claude'} people={people} paths={{ sessionId: session.id }}
      suggestion={suggesting && !busy && !stopped && !note && !attachments.items.length ? session.suggestion : undefined}
    />
  );
  const mention = () => {
    setText((current) => (current === '' || /\s$/.test(current) ? `${current}@` : `${current} @`));
    requestAnimationFrame(() => document.getElementById(fieldId)?.focus());
  };
  const dictated = (heard: string) => {
    setText((current) => withDictated(current, heard));
    requestAnimationFrame(() => document.getElementById(fieldId)?.focus());
  };
  const dictation = useDictation(dictated);
  const tools = (
    <div className="cp-composer__tools">
      <AddMenu attachments={attachments} onCommands={() => openPalette(true, '/')} onMention={mention} />
      <Dictation dictation={dictation} />
      <TuneMenu tuning={session.provider ? { ...session, model: session.providerModels?.[session.provider] ?? '' } : session} cwd={session.cwd} onChange={(change) => send({ t: 'tune', sessionId: session.id, ...change })} title={displayName(session)} account={{ id: session.account ?? MAIN_ACCOUNT, onChange: (account) => send({ t: 'sessionAccount', sessionId: session.id, account }), started: session.resumable }} provider={{ value: session.provider ?? 'claude', onChange: (to) => send({ t: 'switchProvider', sessionId: session.id, to }), started: true, ...(session.untrusted ? { blocked: t.composer.tune.providerUntrusted } : {}) }} />
      {inspects && session.context?.max ? <ContextMeter sessionId={session.id} context={session.context} /> : null}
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
      {session.provider && session.limitHandoff && !paused && <ProviderBanner session={session} provider={session.provider} />}
      {session.pendingSwitch && <PendingSwitchBanner session={session} to={session.pendingSwitch.to} />}
      {providerCan(session.provider, 'compact') && <CompactHint session={session} />}
      {providerCan(session.provider, 'cacheTimer') && <CacheBand session={session} />}
      <DictationNote dictation={dictation} />
      <AttachmentStrip attachments={attachments} />
      {field}
      <div className="cp-composer__actions">
        {tools}
        {/* while it works and nothing is written, the button stops it (Escape too); a message written joins the turn */}
        {interruptible && !ready ? (
          <Tooltip text={t.session.detail.interruptTitle}>
            <button
              type="button" className="cp-composer__send" data-stop aria-label={t.session.detail.interrupt}
              disabled={session.state === 'starting'} onClick={() => send({ t: 'interrupt', sessionId: session.id })}
            ><SquareStopIcon /></button>
          </Tooltip>
        ) : (
          <Tooltip text={sendLabel}>
            <button type="submit" className="cp-composer__send" aria-label={sendLabel} disabled={!ready}><SendUpIcon /></button>
          </Tooltip>
        )}
      </div>
    </form>
  );
}

/** Whether Claude could take the session back now: installed, past its reset, and the session's account not full. */
function useClaudeCanResume(session: SessionInfo, now: number): boolean {
  const found = useSessions((s) => s.claude?.found !== false);
  const quota = useSessions((s) => s.accounts.find((account) => account.id === (session.account ?? MAIN_ACCOUNT))?.quota ?? s.quota);
  return claudeCanResume(found, quota, session.claudeBackAt, now);
}

/**
 * A usage limit paused the session: until when, what happens then, and the ways not to wait. On an agent, its limit:
 * another agent is offered (never the one that hit it), and Claude when it can take the session back.
 */
function PauseBanner({ session, until }: { session: SessionInfo; until: number }) {
  const send = useSessions((s) => s.send);
  const workerStatus = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const words = t.composer.composer;
  const now = useNow(60_000);
  const claudeBack = useClaudeCanResume(session, now);
  const agent = session.untrusted ? null : preferredAgent(preferences.providerFallbackOrder, workerStatus, preferences, session.provider);
  const switchTo = (to: WorkerCli | 'claude') => send({ t: 'switchProvider', sessionId: session.id, to });
  return (
    <div className="cp-compact-hint" data-level="paused" role="status">
      <PauseIcon />
      <span>{pauseLabel(until, new Date(now), 'sentence')}</span>
      {session.provider && claudeBack && (
        <button type="button" className="cp-button" data-size="small" title={words.backToClaudeTitle} onClick={() => switchTo('claude')}>
          {words.backToClaude}
        </button>
      )}
      {agent && (
        <button type="button" className="cp-button" data-size="small" title={words.goOnWithTitle(agentName(agent, preferences))} onClick={() => switchTo(agent)}>
          {words.goOnWith(agentName(agent, preferences))}
        </button>
      )}
      <button type="button" className="cp-button" data-size="small" title={words.resumeNowTitle} onClick={() => send({ t: 'resumeNow', sessionId: session.id })}>
        {words.resumeNow}
      </button>
    </div>
  );
}

/** A switch of agent asked during a turn waits for its end: says so, and lets the user keep the current agent instead. */
function PendingSwitchBanner({ session, to }: { session: SessionInfo; to: WorkerCli | 'claude' }) {
  const send = useSessions((s) => s.send);
  const customName = useSessions((s) => s.preferences.customName);
  const words = t.composer.composer;
  return (
    <div className="cp-compact-hint" data-level="provider" role="status">
      {to === 'claude' ? <ClaudeIcon /> : <AgentLogo cli={to} />}
      <span>{words.pendingSwitch(agentName(to, { customName }))}</span>
      <button type="button" className="cp-button" data-size="small" title={words.cancelSwitchTitle} onClick={() => send({ t: 'switchProvider', sessionId: session.id, to: session.provider ?? 'claude' })}>
        {words.cancelSwitch}
      </button>
    </div>
  );
}

/** Claude's limit sent the session to another agent: says so, and offers to go back. */
function ProviderBanner({ session, provider }: { session: SessionInfo; provider: WorkerCli }) {
  const send = useSessions((s) => s.send);
  const customName = useSessions((s) => s.preferences.customName);
  const words = t.composer.composer;
  return (
    <div className="cp-compact-hint" data-level="provider" data-provider={provider} role="status">
      <AgentLogo cli={provider} />
      <span>{words.onProviderLimit(agentName(provider, { customName }))}</span>
      <button type="button" className="cp-button" data-size="small" title={words.backToClaudeTitle} onClick={() => send({ t: 'switchProvider', sessionId: session.id, to: 'claude' })}>
        {words.backToClaude}
      </button>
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
