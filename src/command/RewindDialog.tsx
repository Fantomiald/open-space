import { useEffect } from 'react';
import { t } from '../i18n/index.ts';
import { useCan } from './useCan.ts';
import { machineOf } from '../state/machines.ts';
import { type OwnMessage, useSessions } from '../state/sessions.ts';
import { agentName } from '../state/agent-name.ts';
import { ForkIcon, MessageIcon, UndoIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';

const NAMED = 3;

function filesLine(files: readonly string[]): string {
  const words = t.session.message.rewind;
  if (!files.length) return words.noChange;
  const names = files.slice(0, NAMED).map((file) => file.split('/').at(-1) ?? file);
  return words.filesBack(names, files.length - names.length);
}

export function RewindDialog({ sessionId, before, message, onClose }: { sessionId: string; before: number; message: OwnMessage | null; onClose: () => void }) {
  const send = useSessions((s) => s.send);
  const rewind = useSessions((s) => s.rewind);
  const preview = useSessions((s) => (s.rewindPreview?.sessionId === sessionId && s.rewindPreview.before === before ? s.rewindPreview : null));
  const allowed = useCan('rewind');
  const provider = useSessions((s) => s.sessions[sessionId]?.provider);
  const preferences = useSessions((s) => s.preferences);
  const own = message !== null;
  const words = t.session.message.rewind;
  useEffect(() => { send({ t: 'previewRewind', sessionId, before }); }, [send, sessionId, before]);
  const go = (files: boolean) => { rewind(sessionId, before, files, message); onClose(); };
  const title = own ? words.titleOwn : words.title;
  if (preview?.exchanges === 0) return <Modal title={title} onClose={onClose}><p className="cp-rewind__what">{preview.why}</p></Modal>;
  return (
    <Modal title={title} onClose={onClose}>
      <p className="cp-rewind__what">{preview ? words.what(preview.exchanges, own) : words.reading}</p>
      {provider && <p className="cp-muted cp-rewind__retold">{words.retold(agentName(provider, preferences))}</p>}
      <div className="cp-choices">
        <button type="button" className="cp-choice" data-autofocus={preview?.files ? '' : undefined} disabled={!allowed || !preview?.files} onClick={() => go(true)}>
          <span><UndoIcon /></span>
          <strong>{words.both}</strong>
          <small title={preview?.files?.join('\n')}>{!preview ? words.reading : preview.files ? filesLine(preview.files) : preview.why}</small>
        </button>
        <button type="button" className="cp-choice" disabled={!allowed || !preview} onClick={() => go(false)}>
          <span><MessageIcon /></span>
          <strong>{words.talkOnly}</strong>
          <small>{words.filesStay}</small>
        </button>
      </div>
    </Modal>
  );
}

export function RewoundLine({ sessionId, id, exchanges, files }: { sessionId: string; id: number; exchanges: number; files?: number }) {
  const undoable = useSessions((s) => s.sessions[sessionId]?.rewound?.cut === id);
  const undoRewind = useSessions((s) => s.undoRewind);
  const allowed = useCan('undoRewind');
  const words = t.session.message.rewind;
  if (!undoable) return null;
  return (
    <li className="cp-feed__item cp-thread-line" data-kind="rewound">
      <UndoIcon /><span>{words.done(exchanges, files)}</span>
      {allowed && <button type="button" onClick={() => undoRewind(sessionId)}>{words.undo}</button>}
    </li>
  );
}

export function ForkedLine({ sessionId, from, name }: { sessionId: string; from: string; name: string }) {
  const machine = machineOf(sessionId);
  const source = machine ? `${machine}_${from}` : from;
  const known = useSessions((s) => !!s.sessions[source]);
  const words = t.session.message;
  return (
    <li className="cp-feed__item cp-thread-line" data-kind="forked">
      <ForkIcon /><span>{words.forkedFrom(name)}</span>
      {known && <button type="button" onClick={() => useSessions.getState().show(source)}>{words.open}</button>}
    </li>
  );
}
