import { useEffect, useMemo, useState } from 'react';
import { WORK_LISTS, type WorkItem, type WorkList } from '../../shared/work.ts';
import { t } from '../i18n/index.ts';
import { formatAgo } from '../lib/format.ts';
import { useMedia, WIDE_LAYOUT } from '../lib/media.ts';
import { useNow } from '../lib/useNow.ts';
import { displayName } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { inList, matchingWork, readWork, reposOf, sessionsOn, useWork } from '../state/work.ts';
import { ChoiceMenu } from './GitParts.tsx';
import { AlertIcon, BackIcon, CheckIcon, ChevronDownIcon, CloseIcon, CopyIcon, ExternalLinkIcon, IssueIcon, PendingIcon, PullRequestDraftIcon, PullRequestIcon, RefreshIcon, SearchIcon, StartingIcon } from './Icons.tsx';
import { LineCounts } from './LineCounts.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { Prose } from './Prose.tsx';
import { Segmented } from './Segmented.tsx';
import { SessionPin } from './SessionFace.tsx';

const READ_EVERY_MS = 120_000;
const CHECK_ICONS = { success: CheckIcon, failure: CloseIcon, pending: PendingIcon } as const;
const NOTHING: readonly WorkItem[] = [];

function Kind({ item }: { item: WorkItem }) {
  const Icon = item.kind === 'issue' ? IssueIcon : item.state === 'draft' ? PullRequestDraftIcon : PullRequestIcon;
  return <span className="cp-pr__state" data-state={item.state}><Icon /></span>;
}

function Verdicts({ item }: { item: WorkItem }) {
  const words = t.work;
  const Icon = item.checks === 'none' ? null : CHECK_ICONS[item.checks];
  return (
    <span className="cp-work__verdicts">
      {Icon && item.checks !== 'none' && <span className="cp-pr__checks" data-checks={item.checks} role="img" aria-label={words.checks[item.checks]} title={words.checks[item.checks]}><Icon /></span>}
      {(item.review === 'approved' || item.review === 'changes_requested') && <span className="cp-work__verdict" data-review={item.review}>{words.review[item.review]}</span>}
      {item.conflicts && <span className="cp-work__verdict" data-review="conflicts">{words.conflicts}</span>}
    </span>
  );
}

const forgeName = (item: Pick<WorkItem, 'forge'>) => t.automata.forges.names[item.forge];

export function WorkPage() {
  const { items, forges, failed, reading } = useWork();
  const live = useSessions((s) => s.connection === 'live');
  const sessions = useSessions((s) => s.sessions);
  const openSettings = useSessions((s) => s.openSettings);
  const [chosenList, setList] = useState<WorkList | null>(null);
  const [repo, setRepo] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [chosen, setChosen] = useState<string | null>(null);
  const narrow = !useMedia(WIDE_LAYOUT);
  const now = useNow(30_000);
  const words = t.work;
  useEffect(() => {
    if (!live) return;
    readWork();
    const again = setInterval(() => { if (document.visibilityState === 'visible') readWork(); }, READ_EVERY_MS);
    return () => clearInterval(again);
  }, [live]);

  const all = items ?? NOTHING;
  const list = chosenList ?? WORK_LISTS.find((each) => inList(all, each).length > 0) ?? 'review';
  const listed = useMemo(() => inList(all, list), [all, list]);
  const repos = reposOf(listed);
  const rows = matchingWork(listed, query, repo !== null && repos.includes(repo) ? repo : null);
  const picked = rows.find((item) => item.url === chosen) ?? (narrow ? undefined : rows[0]);
  const everySession = useMemo(() => Object.values(sessions), [sessions]);
  const change = (next: WorkList) => { setList(next); setRepo(null); setChosen(null); };

  let empty = null;
  if (items && forges.length === 0) empty = <EmptyState halo="calm" icon={<PullRequestIcon />} title={words.off} text={words.offText}><button type="button" className="cp-button" data-variant="primary" onClick={() => openSettings(true, 'git')}>{words.openSettings}</button></EmptyState>;
  else if (!items) empty = <EmptyState halo="busy" icon={<PullRequestIcon />} title={words.reading} />;
  else if (listed.length === 0) empty = <EmptyState halo="calm" icon={<PullRequestIcon />} title={words.empty[list]} text={words.emptyText[list]} />;
  else if (rows.length === 0) empty = <EmptyState icon={<SearchIcon />} title={words.noMatch} text={words.noMatchText} />;

  return (
    <section className="cp-autos cp-work" aria-label={words.title} data-side={picked ? true : undefined}>
      <div className="cp-autos__main">
        <header className="cp-autos__top">
          <h2>{words.title}</h2>
          <span className="cp-autos__grow" />
          <button type="button" className="cp-icon-button" data-variant="outlined" aria-label={words.refresh} title={words.refresh} disabled={reading} onClick={readWork}>{reading ? <StartingIcon /> : <RefreshIcon />}</button>
        </header>
        {failed.map((failure) => (
          <p key={`${failure.forge}:${failure.host}`} className="cp-work__failed" role="status"><AlertIcon /><b>{words.failed(forgeName(failure))}</b><span>{failure.why}</span></p>
        ))}
        <div className="cp-autos__list">
          {forges.length > 0 && (
            <div className="cp-autos__filters">
              <Segmented className="cp-autos__segmented" label={words.listsLabel} value={list} onChange={change} items={WORK_LISTS.map((key) => ({ key, label: <>{words.lists[key]}<small>{inList(all, key).length}</small></> }))} />
              <span className="cp-autos__grow" />
              <label className="cp-work__search"><SearchIcon /><input type="search" value={query} placeholder={words.search} aria-label={words.search} autoComplete="off" spellCheck={false} onChange={(event) => setQuery(event.target.value)} /></label>
              {repos.length > 1 && (
                <ChoiceMenu className="cp-button" quiet label={words.repos} trigger={<><span>{repo ?? words.allRepos}</span><ChevronDownIcon /></>} choices={[
                  { key: '', label: words.allRepos, checked: repo === null, run: () => setRepo(null) },
                  ...repos.map((each) => ({ key: each, label: each, checked: repo === each, run: () => setRepo(each) })),
                ]} />
              )}
            </div>
          )}
          <div className="cp-autos__rows" role="list" aria-label={words.lists[list]}>
            {empty ?? rows.map((item) => {
              const [session] = sessionsOn(everySession, item.url);
              return (
                <div key={item.url} className="cp-autos__row cp-work__row" role="listitem" aria-current={picked?.url === item.url || undefined} onClick={() => setChosen(item.url)}>
                  <span className="cp-autos__tile"><Kind item={item} /></span>
                  <span className="cp-autos__name">
                    <button type="button" onClick={(event) => { event.stopPropagation(); setChosen(item.url); }}>{item.title}</button>
                    <small>{item.repo}<span className="cp-work__number">#{item.number}</span><i aria-hidden="true" />{item.author}{session && <><i aria-hidden="true" /><span className="cp-work__session">{displayName(session)}</span></>}</small>
                  </span>
                  <Verdicts item={item} />
                  <span className="cp-work__size">{item.added + item.removed > 0 && <LineCounts added={item.added} removed={item.removed} />}</span>
                  <span className="cp-work__when">{formatAgo(now - item.updatedAt)}</span>
                </div>
              );
            })}
          </div>
        </div>
      </div>
      {picked && <aside className="cp-autos__side"><WorkDetail key={picked.url} item={picked} list={list} now={now} narrow={narrow} onBack={() => setChosen(null)} /></aside>}
    </section>
  );
}

function WorkDetail({ item, list, now, narrow, onBack }: { item: WorkItem; list: WorkList; now: number; narrow: boolean; onBack: () => void }) {
  const words = t.work;
  const sessions = useSessions((s) => s.sessions);
  const linked = sessionsOn(Object.values(sessions), item.url);
  const start = () => useSessions.getState().openNewSession({ command: words.ask[list](item.number, item.title, item.url), ...(item.folder ? { folder: item.folder } : {}), ...(item.kind === 'issue' ? { ticket: { key: `#${item.number}`, title: item.title, url: item.url } } : {}) });
  const show = (id: string) => { const { openAddons, show: showSession } = useSessions.getState(); openAddons(null); showSession(id); };
  return (
    <div className="cp-autos__inspector">
      <header className="cp-autos__head">
        <div className="cp-autos__title">
          {narrow && <button type="button" className="cp-icon-button" aria-label={words.back} title={words.back} onClick={onBack}><BackIcon /></button>}
          <span className="cp-autos__tile" data-size="large"><Kind item={item} /></span>
          <div><h3 title={item.title}>{item.title}</h3><p>{item.repo} #{item.number}</p></div>
        </div>
        <div className="cp-autos__actions">
          <button type="button" className="cp-button" data-variant={linked.length ? undefined : 'primary'} onClick={start}>{words.start[list]}</button>
          <span className="cp-autos__grow" />
          <button type="button" className="cp-icon-button" data-variant="outlined" aria-label={words.copy} title={words.copy} onClick={() => void navigator.clipboard.writeText(item.url)}><CopyIcon /></button>
          <a className="cp-icon-button" data-variant="outlined" href={item.url} target="_blank" rel="noreferrer" aria-label={words.see(forgeName(item))} title={words.see(forgeName(item))}><ExternalLinkIcon /></a>
        </div>
      </header>
      <div className="cp-autos__body">
        {linked.length > 0 && (
          <section className="cp-autos__block"><h4>{words.sessions}</h4>
            {linked.map((session) => <button key={session.id} type="button" className="cp-work__linked" onClick={() => show(session.id)}><SessionPin session={session} resting={session.resting === true} /><span>{displayName(session)}</span></button>)}
          </section>
        )}
        <section className="cp-autos__block">
          {item.body ? <Prose text={item.body} className="cp-work__text" /> : <p className="cp-autos__note">{words.noText}</p>}
        </section>
        <dl className="cp-autos__facts">
          {item.kind === 'pull' && item.branch && <div><dt>{words.facts.branch}</dt><dd className="cp-autos__mono" title={`${item.branch} → ${item.base ?? ''}`}>{item.branch}{item.base && ` → ${item.base}`}</dd></div>}
          <div><dt>{words.facts.author}</dt><dd>{item.author}</dd></div>
          {item.files > 0 && <div><dt>{words.facts.files}</dt><dd>{words.files(item.files)} <LineCounts added={item.added} removed={item.removed} /></dd></div>}
          <div><dt>{words.facts.updated}</dt><dd>{formatAgo(now - item.updatedAt)}{item.comments > 0 && ` · ${words.comments(item.comments)}`}</dd></div>
          {item.labels.length > 0 && <div><dt>{words.facts.labels}</dt><dd>{item.labels.map((label) => label.name).join(', ')}</dd></div>}
        </dl>
        {!item.folder && <p className="cp-autos__note">{words.notHere}</p>}
      </div>
    </div>
  );
}
