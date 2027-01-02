// Settings > Memory: the notes the agents of a project share (server/src/sessions/store/shared_memory.rs), the latest
// first, each with who wrote it. One opens in place, to be read, corrected or deleted.
import { useEffect, useMemo, useState } from 'react';
import type { MemoryNote } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { folderName, formatDay, homeRelative } from '../lib/format.ts';
import { agentName } from '../state/agent-name.ts';
import { matchingNotes } from '../state/memory.ts';
import { useSessions } from '../state/sessions.ts';
import { AgentBadge } from './AgentBadge.tsx';
import { Group, GroupAction } from './Group.tsx';
import { ClaudeIcon, MemoryIcon, PencilIcon } from './Icons.tsx';
import { EmptyCard } from './PrefsRow.tsx';
import { Prose } from './Prose.tsx';
import { SearchField } from './SearchField.tsx';
import { SureButton } from './Sure.tsx';

const SHOWN = 40;

export function MemoryPanel() {
  const { projects, project, notes } = useSessions((s) => s.memory);
  const send = useSessions((s) => s.send);
  const [query, setQuery] = useState('');
  const [all, setAll] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const words = t.settings.memory;
  const found = useMemo(() => matchingNotes(notes, query), [notes, query]);

  // asked again on a reconnection: `send` changes
  useEffect(() => { send({ t: 'memory' }); }, [send]);
  if (!project) return <Group title={words.title} holds="plain"><EmptyCard icon={<MemoryIcon />} title={words.emptyTitle} text={words.empty} /></Group>;
  const shown = all || query ? found : found.slice(0, SHOWN);
  return (
    <Group title={words.title} count={notes.length} holds="plain">
      <GroupAction>
        <select aria-label={words.project} value={project} onChange={(event) => { setOpen(null); setAll(false); send({ t: 'memory', project: event.target.value }); }}>
          {projects.map((each) => <option key={each} value={each} title={homeRelative(each)}>{folderName(each)}</option>)}
        </select>
      </GroupAction>
      <SearchField label={words.search} value={query} onChange={setQuery} />
      {shown.length ? (
        <ul className="cp-block cp-memory">
          {shown.map((note) => <NoteRow key={note.name} project={project} note={note} open={note.name === open} toggle={() => setOpen(note.name === open ? null : note.name)} />)}
        </ul>
      ) : <p className="cp-memory__none" role="status">{words.none}</p>}
      {shown.length < found.length && <button type="button" className="cp-button" onClick={() => setAll(true)}>{words.more(found.length - shown.length)}</button>}
    </Group>
  );
}

function NoteRow({ project, note, open, toggle }: { project: string; note: MemoryNote; open: boolean; toggle: () => void }) {
  const preferences = useSessions((s) => s.preferences);
  const known = useSessions((s) => s.memoryNote);
  const send = useSessions((s) => s.send);
  const [draft, setDraft] = useState<string | null>(null);
  const words = t.settings.memory;
  const text = known?.project === project && known.name === note.name ? known.text : null;
  const who = note.agent === 'claude' ? 'Claude' : agentName(note.agent, preferences);

  useEffect(() => {
    if (open) send({ t: 'memoryNote', project, name: note.name });
    else setDraft(null);
  }, [open, send, project, note.name, note.at]);
  const save = () => {
    if (draft?.trim() && send({ t: 'saveMemoryNote', project, name: note.name, text: draft })) setDraft(null);
  };
  return (
    <li className="cp-row cp-memory__note" data-open={open || undefined}>
      <span className="cp-row__mark">{note.agent === 'claude' ? <span className="cp-account__badge" data-color="orange" aria-hidden="true"><ClaudeIcon /></span> : <AgentBadge cli={note.agent} missing={false} />}</span>
      <button type="button" className="cp-row__text cp-memory__open" aria-expanded={open} onClick={toggle}>
        <span className="cp-row__title">{note.title}</span>
        <span className="cp-row__hint">{open ? words.by(who, formatDay(note.at)) : note.description}</span>
      </button>
      <div className="cp-row__control">
        {open ? (
          <>
            <button type="button" className="cp-icon-button" data-size="small" aria-label={words.edit} title={words.edit} aria-pressed={draft !== null} disabled={text === null} onClick={() => setDraft(draft === null ? text : null)}><PencilIcon /></button>
            <SureButton bare small label={words.remove} ask={{ title: t.common.sure.delete(note.title), said: words.removeAsk, yes: t.common.sure.deleteYes, act: () => { send({ t: 'deleteMemoryNote', project, name: note.name }); } }} />
          </>
        ) : <time className="cp-memory__day" dateTime={new Date(note.at).toISOString()}>{formatDay(note.at)}</time>}
      </div>
      {open && draft === null && text !== null && <Prose className="cp-prose cp-memory__said" text={text} mentions={[]} />}
      {open && draft !== null && (
        <form className="cp-memory__edit" onSubmit={(event) => { event.preventDefault(); save(); }}>
          <textarea aria-label={note.title} value={draft} rows={12} spellCheck={false} onChange={(event) => setDraft(event.target.value)} />
          <div className="cp-form__actions">
            <button type="button" className="cp-button" onClick={() => setDraft(null)}>{t.common.sure.cancel}</button>
            <button type="submit" className="cp-button" data-variant="primary" disabled={!draft.trim() || draft === text}>{words.save}</button>
          </div>
        </form>
      )}
    </li>
  );
}
