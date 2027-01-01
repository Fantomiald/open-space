import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { create } from 'zustand';
import { MAX_SCRIPT } from '../../shared/app-preferences.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { folderName } from '../lib/format.ts';
import { useDevServers } from '../state/dev-servers.ts';
import { useSessions } from '../state/sessions.ts';
import { StartingIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { useCan, useCanSet } from './useCan.ts';

/** How long the command just saved has to come back with the session's branch before the dialog says it did not. */
const SEEN_MS = 8000;

/** The session whose project is asked for its check command. */
const useAsked = create<{ asked: string | null }>(() => ({ asked: null }));

const close = () => useAsked.setState({ asked: null });

/** Takes a place in the queue, or first asks for the project's check when it has none; true when the place was asked. */
export function queueBranch({ id, worktree }: SessionInfo): boolean {
  if (worktree?.canCheck) return useSessions.getState().send({ t: 'branch', sessionId: id, action: 'queue' });
  useAsked.setState({ asked: id });
  return false;
}

/** Commands that never end check nothing. */
const ends = ({ name }: { name: string }) => !/^(dev|start|serve)(:|$)/.test(name);

/** Asks for the check command of a session's project, where its settings can be written, then takes the place in the queue. */
export function MergeQueueDialog({ sessionId }: { sessionId: string }) {
  const asked = useAsked((s) => s.asked === sessionId);
  const session = useSessions((s) => s.sessions[sessionId]);
  const writes = useCanSet('projectScripts');
  if (!asked || !session?.worktree) return null;
  const words = t.branches.card.queue.ask;
  return createPortal(
    <Modal title={words.title} look="question" onClose={close}>
      <p className="cp-muted">{words.text(folderName(session.worktree.home))}</p>
      {writes && !session.machine ? <CheckForm session={session} root={session.worktree.mainRoot} /> : (
        <>
          <p className="cp-muted">{words.elsewhere}</p>
          <div className="cp-form__actions"><button type="button" className="cp-button" data-autofocus onClick={close}>{words.close}</button></div>
        </>
      )}
    </Modal>,
    document.body,
  );
}

function CheckForm({ session, root }: { session: SessionInfo; root: string }) {
  const send = useSessions((s) => s.send);
  const live = useSessions((s) => s.connection === 'live');
  const runs = useCan('projectCommands', session);
  const commands = useDevServers((s) => s.commands[session.id])?.filter(ends) ?? [];
  const [command, setCommand] = useState(() => useSessions.getState().preferences.projectScripts?.[root]?.check ?? '');
  const [step, setStep] = useState<'typing' | 'saving' | 'late'>('typing');
  const words = t.branches.card.queue.ask;
  const ready = !!session.worktree?.canCheck;
  useEffect(() => { if (runs) send({ t: 'projectCommands', sessionId: session.id }); }, [runs, send, session.id]);
  useEffect(() => {
    if (step !== 'saving') return;
    if (ready && send({ t: 'branch', sessionId: session.id, action: 'queue' })) { close(); return; }
    const late = setTimeout(() => setStep('late'), live ? SEEN_MS : 0);
    return () => clearTimeout(late);
  }, [step, ready, live, send, session.id]);
  const save = () => {
    const { preferences, setPreferences } = useSessions.getState();
    const all = preferences.projectScripts ?? {};
    if (!setPreferences({ projectScripts: { ...all, [root]: { ...(all[root] ?? { setup: '', archive: '' }), check: command.trim() } } })) return;
    send({ t: 'branch', sessionId: session.id, action: 'refresh' });
    setStep('saving');
  };
  const saving = step === 'saving';
  return (
    <form className="cp-form cp-check-form" onSubmit={(event) => { event.preventDefault(); if (command.trim() && !saving) save(); }}>
      <label>
        <span>{words.field}</span>
        <input data-autofocus value={command} maxLength={MAX_SCRIPT} placeholder={t.settings.prefs.rows.projectScripts.placeholders.check} spellCheck={false} autoCapitalize="none" autoComplete="off" disabled={saving} onChange={(event) => setCommand(event.target.value)} />
        <small>{t.settings.prefs.rows.projectScripts.checkHint}</small>
      </label>
      {commands.length > 0 && (
        <fieldset className="cp-check-form__found" disabled={saving}>
          <legend>{words.found}</legend>
          {commands.map((each) => <button key={each.name} type="button" className="cp-button" data-size="small" onClick={() => setCommand(each.command)}><code>{each.command}</code></button>)}
        </fieldset>
      )}
      <p className="cp-check-form__late" role="status">{step === 'late' && words.late}</p>
      <div className="cp-form__actions">
        <button type="button" className="cp-button" onClick={close}>{t.branches.card.cancel}</button>
        <button type="submit" className="cp-button" data-variant="primary" disabled={!command.trim() || saving} aria-busy={saving || undefined}>{saving && <StartingIcon />}{saving ? words.saving : words.save}</button>
      </div>
    </form>
  );
}
