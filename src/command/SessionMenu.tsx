import { useId, useState, type ReactNode } from 'react';
import { providerCan, type SessionInfo } from '../../shared/protocol.ts';
import { addSection, isPinned, NO_SECTIONS, pinSession, placementOf, placeRun, placeSession, type ListSections } from '../../shared/list-sections.ts';
import { t } from '../i18n/index.ts';
import { IS_MAC, IS_WINDOWS } from '../lib/platform.ts';
import { usePhone } from '../lib/phone.ts';
import { backgroundWork } from '../state/labels.ts';
import { canMarkUnread, displayName } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { openTerminal } from '../state/terminals.ts';
import { asksBeforeSwitchingOff } from '../state/worktrees.ts';
import { CheckIcon, CodeIcon, DuplicateIcon, FolderIcon, FolderOpenIcon, InboxIcon, LayersIcon, PencilIcon, PhoneIcon, PinIcon, PlusIcon, PowerIcon, RestIcon, TerminalIcon, UnpinIcon, UnreadIcon, WakeIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { Submenu } from './Submenu.tsx';
import { SwitchOffDialog } from './SwitchOffDialog.tsx';
import { useCan, useCanSet } from './useCan.ts';
import { agentName } from '../state/agent-name.ts';
import { homeOf } from '../state/machines.ts';

export type Leaving = 'rest' | 'off';

export const newSectionId = () => crypto.randomUUID().slice(0, 8);

export function fileSession(sections: ListSections, session: SessionInfo, section: string | null) {
  const { sessions, setPreferences, toast, preferences } = useSessions.getState();
  const runId = session.team?.runId;
  if (runId) {
    const members = Object.values(sessions).filter((each) => each.team?.runId === runId).map((each) => each.id);
    setPreferences({ listSections: placeRun(sections, runId, members, section) });
    return;
  }
  const next = placeSession(sections, session.id, section);
  setPreferences({ listSections: next });
  const holder = next.sections.find((each) => each.id === placementOf(next, session, preferences.sectionsByTag ?? true));
  if (holder && holder.id !== section) toast('info', t.session.list.heldByTag(holder.name));
}

/** `find`, `keys`, `view`: what only the session's own window offers. */
export function SessionMenuItems({ session, close, onRename, onLeave, inList = false, find, keys, view }: {
  session: SessionInfo; close: () => void; onRename?: () => void; onLeave?: (leaving: Leaving) => void; inList?: boolean; find?: ReactNode; keys?: ReactNode; view?: ReactNode;
}) {
  const send = useSessions((s) => s.send);
  const editors = useSessions((s) => s.editors);
  const sections = useSessions((s) => s.preferences.listSections ?? NO_SECTIONS);
  const byTag = useSessions((s) => s.preferences.sectionsByTag ?? true);
  const runTags = useSessions((s) => (session.team ? s.teams.runs.find((run) => run.id === session.team?.runId)?.tags : undefined));
  const phone = usePhone();
  const files = useCanSet('listSections');
  const rules = useCanSet('tagRules');
  // a session of a machine: its folder and its Remote Control are over there
  const here = !session.machine;
  const remotes = useCan('remoteControl') && here, remoteBlocked = !providerCan(session.provider, 'remote') && !session.remote;
  // a machine's terminal is the built-in one, never a window of this computer
  const terminal = useCan(here ? 'openTerminal' : 'terminalOpen', session), opens = useCan('openIn') && here;
  const marksUnread = useCan('unread', session) && inList;
  const readable = useSessions((s) => canMarkUnread(session, s.seen));
  const words = t.session.detail;
  const asleep = session.resting === true || session.state === 'closed';
  const pinned = isPinned(sections, session);
  const placement = placementOf(sections, session.team ? { ...session, tags: runTags ?? session.tags } : session, byTag);
  const shownIn = sections.sections.some((section) => section.id === placement) ? placement : null;
  const pick = (action: () => void) => () => { close(); action(); };
  const fileInNew = () => {
    const id = newSectionId();
    const next = addSection(sections, id, t.session.list.newSection);
    if (next === sections) return;
    fileSession(next, session, id);
    useSessions.setState({ namingSection: id });
    useSessions.getState().hideList(false);
  };
  const line = <hr className="cp-list__menu-line" />;
  return (
    <>
      {asleep && <button type="button" role="menuitem" title={words.wakeTitle} onClick={pick(() => send({ t: 'wake', sessionId: session.id }))}><WakeIcon />{words.wake}</button>}
      {marksUnread && readable && <button type="button" role="menuitem" onClick={pick(() => send({ t: 'unread', sessionId: session.id }))}><UnreadIcon />{words.markUnread}</button>}
      {!asleep && files && !session.trigger && (
        <>
          <button type="button" role="menuitem" onClick={pick(() => useSessions.getState().setPreferences({ listSections: pinSession(sections, session, !pinned) }))}>{pinned ? <UnpinIcon /> : <PinIcon />}{pinned ? words.unpin : words.pin}</button>
          <Submenu icon={<InboxIcon />} label={words.fileIn}>
            {[{ id: null, name: t.session.list.unsorted }, ...sections.sections].map((section) => (
              <button key={section.id ?? ''} type="button" role="menuitemradio" aria-checked={shownIn === section.id} onClick={pick(() => fileSession(sections, session, section.id))}>
                {section.name}{shownIn === section.id && <span className="cp-detail__menu-check"><CheckIcon /></span>}
              </button>
            ))}
            {!phone && line}
            {!phone && <button type="button" role="menuitem" onClick={pick(fileInNew)}><PlusIcon />{t.session.list.newSection}</button>}
          </Submenu>
          {rules && !session.team && <button type="button" role="menuitem" onClick={pick(() => useSessions.getState().makeRule(session))}><LayersIcon />{words.makeRule}</button>}
        </>
      )}
      {onRename && (asleep || (files && !session.trigger)) && line}
      {onRename && <button type="button" role="menuitem" onClick={pick(onRename)}><PencilIcon />{words.rename}</button>}
      {onRename && session.resumable && (providerCan(session.provider, 'duplicate')
        ? <button type="button" role="menuitem" title={words.duplicateTitle} onClick={pick(() => useSessions.getState().duplicateSession(session.id))}><DuplicateIcon />{words.duplicate}</button>
        : <BlockedItem icon={<DuplicateIcon />} label={words.duplicate} />)}
      {find}
      {view}
      {onRename && (remotes || keys || opens || terminal) && line}
      {onRename && remotes && remoteBlocked && <BlockedItem icon={<PhoneIcon />} label={t.focus.remoteOn} />}
      {onRename && remotes && !remoteBlocked && (
        <button type="button" role="menuitemcheckbox" aria-checked={!!session.remote} title={session.remote ? t.session.remote.on(t.session.remote.states[session.remote.state]) : t.session.remote.off} onClick={pick(() => send({ t: 'remoteControl', sessionId: session.id, enabled: !session.remote }))}>
          <PhoneIcon />{t.focus.remoteOn}<span className="cp-switch cp-detail__menu-switch" aria-hidden="true"><span className="cp-switch__thumb" /></span>
        </button>
      )}
      {keys}
      {onRename && (opens || terminal) && !phone && (
        <Submenu icon={<FolderOpenIcon />} label={words.openIn}>
          {opens && <button type="button" role="menuitem" onClick={pick(() => send({ t: 'openIn', sessionId: session.id, target: 'folder' }))}><FolderIcon />{IS_MAC ? 'Finder' : IS_WINDOWS ? words.explorer : words.files}</button>}
          {terminal && <button type="button" role="menuitem" onClick={pick(() => openTerminal(session.id))}><TerminalIcon />{words.terminal}</button>}
          {opens && editors.map((editor) => <button key={editor.id} type="button" role="menuitem" onClick={pick(() => send({ t: 'openIn', sessionId: session.id, target: editor.id }))}><CodeIcon />{editor.name}</button>)}
        </Submenu>
      )}
      {onLeave && line}
      {onLeave && !asleep && <button type="button" role="menuitem" title={words.restTitle} onClick={pick(() => onLeave('rest'))}><RestIcon />{words.rest}</button>}
      {onLeave && <button type="button" role="menuitem" data-variant="danger" title={words.switchOffTitle} onClick={pick(() => onLeave('off'))}><PowerIcon />{words.switchOff}</button>}
    </>
  );
}

/**
 * An action a session on another agent cannot take: it stays in the menu, greyed, with why under it, and is read with
 * it by a screen reader (it stays in the keyboard's path, doing nothing).
 */
function BlockedItem({ icon, label }: { icon: ReactNode; label: string }) {
  const note = useId();
  return (
    <button type="button" role="menuitem" aria-disabled="true" aria-describedby={note} className="cp-detail__menu-blocked">
      {icon}<span className="cp-detail__menu-text">{label}<span className="cp-detail__menu-note" id={note}>{t.composer.composer.claudeOnly}</span></span>
    </button>
  );
}

/** `leave` puts the session to rest or switches it off, after `dialog` asked when it would lose something. `onLeft`: its window goes. */
export function useLeaving(onLeft: (sessionId: string) => void) {
  const send = useSessions((s) => s.send);
  const [asked, setAsked] = useState<{ id: string; leaving: Leaving } | null>(null);
  const session = useSessions((s) => (asked ? s.sessions[asked.id] : undefined));
  const preferences = useSessions((s) => homeOf(s, session).preferences ?? s.preferences);
  const close = () => setAsked(null);
  const rest = (id: string) => { send({ t: 'rest', sessionId: id }); onLeft(id); };
  const leave = (target: SessionInfo, leaving: Leaving) => {
    if (leaving === 'rest' && !backgroundWork(target).length) rest(target.id);
    else setAsked({ id: target.id, leaving });
  };
  const words = t.session.detail;
  if (!asked || !session) return { leave, dialog: null };
  if (asked.leaving === 'off' && asksBeforeSwitchingOff(session)) return { leave, dialog: <SwitchOffDialog session={session} onClose={close} /> };
  const work = backgroundWork(session);
  const off = asked.leaving === 'off';
  const confirm = () => {
    close();
    if (!off) { rest(session.id); return; }
    send({ t: 'forget', sessionId: session.id });
    onLeft(session.id);
  };
  return {
    leave,
    dialog: (
      <Modal title={(off ? words.switchOffQuestion : words.restQuestion)(displayName(session))} onClose={close}>
        {off && <p className="cp-muted">{!session.provider ? words.switchOffText : session.resumable ? words.switchOffAgent(agentName(session.provider, preferences)) : words.switchOffAgentOnly(agentName(session.provider, preferences))}</p>}
        {work.length > 0 && <p className="cp-muted">{words.stopsWith(work.join(', '))}</p>}
        {off && session.worktree?.borrowed && <p className="cp-muted">{t.branches.switchOff.desktop}</p>}
        <div className="cp-form__actions">
          <button type="button" className="cp-button" onClick={close}>{words.cancel}</button>
          <button type="button" className="cp-button" data-variant="danger" data-autofocus onClick={confirm}>{off ? words.switchOff : words.rest}</button>
        </div>
      </Modal>
    ),
  };
}
