import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { foldQuery } from '../../shared/search.ts';
import { t } from '../i18n/index.ts';
import { folderName } from '../lib/format.ts';
import { useFiles } from '../state/files.ts';
import { useSessions, type ProjectSearchMode } from '../state/sessions.ts';
import { askText, byFile, useTextResults } from '../state/text-search.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { shownFolder } from '../state/worktrees.ts';
import { KindIcon } from './FilesView.tsx';
import { EnterIcon, SearchIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { Segmented } from './Segmented.tsx';
import { Snippet } from './Snippet.tsx';
import { usePathMentions } from './usePathMentions.ts';

const TYPING_PAUSE_MS = 180;
const MODES: readonly ProjectSearchMode[] = ['files', 'text'];
const NOTHING: never[] = [];

const nameOf = (path: string) => path.split('/').pop() ?? path;

export function ProjectSearch() {
  const mode = useSessions((s) => s.projectSearch);
  const session = useSessions((s) => (s.selectedId ? s.sessions[s.selectedId] : undefined));
  return mode && session ? <ProjectSearchContent key={session.id} mode={mode} session={session} /> : null;
}

function ProjectSearchContent({ mode, session }: { mode: ProjectSearchMode; session: SessionInfo }) {
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const openProjectSearch = useSessions((s) => s.openProjectSearch);
  const latest = useTextResults((s) => s.latest);
  const scope = useMemo(() => ({ sessionId: session.id }), [session.id]);
  const paths = usePathMentions(scope, mode === 'files' ? query : null, true);
  const words = t.search.project;
  const typed = query.trim();
  const long = foldQuery(typed).length >= 2;
  const found = mode === 'text' && long && latest?.sessionId === session.id ? latest : null;
  const searching = mode === 'text' && long && found?.query !== typed;

  useEffect(() => {
    if (mode !== 'text' || !long) return;
    const timer = window.setTimeout(() => askText(session.id, typed), TYPING_PAUSE_MS);
    return () => window.clearTimeout(timer);
  }, [mode, long, session.id, typed]);

  const matches = found?.matches ?? NOTHING;
  const groups = useMemo(() => byFile(matches), [matches]);
  const files = useMemo(() => (mode === 'files' ? paths.filter((entry) => !entry.folder).map((entry) => entry.path) : NOTHING), [mode, paths]);
  const count = mode === 'files' ? files.length : matches.length;
  const at = Math.min(active, count - 1);

  useEffect(() => { setActive(0); }, [query, mode]);
  useEffect(() => { list.current?.querySelector('[data-active="true"]')?.scrollIntoView({ block: 'nearest' }); }, [active, query, mode]);

  const close = () => openProjectSearch(null);
  const pick = (path: string, line?: number) => {
    const { show, showPanel, toast } = useSessions.getState();
    const { explorers, open, openAt } = useFiles.getState();
    const file = explorers[session.id]?.file;
    if (file && file.draft !== null && file.path !== path) { toast('error', t.session.simulator.app.unsavedFirst); return; }
    close();
    show(session.id);
    if (line === undefined) open(session.id, path); else openAt(session.id, path, line);
    showPanel('files');
  };
  const pickAt = (index: number) => {
    if (mode === 'files') { if (files[index]) pick(files[index]); return; }
    const place = matches[index];
    if (place) pick(place.path, place.line);
  };
  const switchTo = (next: ProjectSearchMode) => { openProjectSearch(next); field.current?.focus(); };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === 'ArrowDown') { event.preventDefault(); setActive(Math.min(at + 1, count - 1)); }
    else if (event.key === 'ArrowUp') { event.preventDefault(); setActive(Math.max(at - 1, 0)); }
    else if (event.key === 'Enter') { event.preventDefault(); pickAt(at); }
    else if (event.key === 'Tab') { event.preventDefault(); switchTo(mode === 'files' ? 'text' : 'files'); }
  };

  const row = (index: number) => ({
    id: `project-search-${index}`, role: 'option', 'aria-selected': index === at, 'data-active': index === at, className: 'cp-find__row',
    onMouseMove: () => { if (index !== at) setActive(index); }, onClick: () => pickAt(index),
  } as const);
  const folder = folderName(shownFolder(session));
  const empty = mode === 'files' ? (typed ? words.noFile(typed) : null) : !typed ? null : !long ? words.tooShort : words.noText(typed);
  let index = 0;
  return (
    <Modal title={words.title} onClose={close} look="palette">
      <div className="cp-find" onKeyDown={onKeyDown}>
        <div className="cp-find__field">
          <SearchIcon />
          <label className="cp-sr-only" htmlFor="project-search-query">{words.title}</label>
          <input
            ref={field} id="project-search-query" value={query} autoFocus autoComplete="off" spellCheck={false}
            placeholder={mode === 'files' ? words.filesPlaceholder(folder) : words.textPlaceholder(folder)} onChange={(event) => setQuery(event.target.value)}
            role="combobox" aria-expanded="true" aria-controls="project-search-list" aria-activedescendant={count > 0 ? `project-search-${at}` : undefined}
          />
        </div>
        <div className="cp-find__bar">
          <Segmented label={words.title} value={mode} onChange={switchTo} items={MODES.map((key) => ({ key, label: words.modes[key] }))} />
          {searching ? <span className="cp-find__busy" role="status">{words.searching}</span>
            : found && count > 0 && <span className="cp-find__busy" role="status">{words.count(count, groups.length, found.more)}</span>}
        </div>
        <div className="cp-find__list" id="project-search-list" role="listbox" aria-label={t.search.results} ref={list}>
          {mode === 'files' && files.map((path, each) => (
            <div key={path} {...row(each)} data-kind="file">
              <KindIcon name={nameOf(path)} />
              <span className="cp-find__name">{nameOf(path)}</span>
              <span className="cp-find__detail">{path.split('/').slice(0, -1).join('/')}</span>
            </div>
          ))}
          {mode === 'text' && groups.map((file) => (
            <section key={file.path} className="cp-find__group" aria-label={file.path}>
              <h3 className="cp-find__heading cp-find__file"><KindIcon name={nameOf(file.path)} /><span>{file.path}</span></h3>
              {file.places.map((place) => {
                const each = index++;
                return (
                  <div key={place.line} {...row(each)} role="option" data-kind="text" aria-label={`${file.path}, ${words.line(place.line)}: ${place.text}`}>
                    <span className="cp-find__number">{place.line}</span>
                    <code className="cp-find__code"><Snippet text={place.text} start={place.start} length={place.length} /></code>
                  </div>
                );
              })}
            </section>
          ))}
          {count === 0 && !searching && empty && (
            <div className="cp-find__empty">
              <p>{empty}</p>
              {typed && (mode === 'files' || long) && <p className="cp-muted">{words.ignored}</p>}
            </div>
          )}
        </div>
        <footer className="cp-find__keys">
          <span><kbd className="cp-kbd">↑</kbd><kbd className="cp-kbd">↓</kbd> {t.search.keys.navigate}</span>
          <span><kbd className="cp-kbd"><EnterIcon /></kbd> {t.search.keys.open}</span>
          <span><kbd className="cp-kbd">tab</kbd> {words.switchMode}</span>
          <span><kbd className="cp-kbd">esc</kbd> {t.search.keys.close}</span>
        </footer>
      </div>
    </Modal>
  );
}
