import { Fragment, useEffect, useState, type ComponentType } from 'react';
import { t } from '../i18n/index.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { dashboardsShown } from '../state/dashboards-shown.ts';
import { useSessions } from '../state/sessions.ts';
import { captureOf, type MinorNotes, parseChangelog, releaseToShow, type Release } from '../state/whats-new.ts';
import { BackIcon, ChevronRightIcon, CloseIcon, ExternalLinkIcon, MacAppsIcon, NotesIcon, PaletteIcon, ColumnsIcon, PipelineIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { REPOSITORY } from './SettingsDialog.tsx';

/** The last version the news were closed on, in this browser: the next start shows only what came after. */
export const SEEN_KEY = 'whats-new';
export const markNewsSeen = () => writePreference(SEEN_KEY, __APP_VERSION__);

type Action = 'automata' | 'tools' | 'mods' | 'settings' | 'dashboards' | 'keys' | 'accounts' | 'devices' | 'shortcuts' | 'look' | 'pipelines' | 'connections' | 'liveSessions' | 'sessionTabs' | 'notch' | 'memory';
interface Item { id: string; icon: ComponentType; action?: Action }

const LOOKS: Record<Release, { items: readonly Item[] }> = {
  '3.4': {
    items: [
      { id: 'notch', icon: MacAppsIcon, action: 'notch' },
      { id: 'memory', icon: NotesIcon, action: 'memory' },
      { id: 'recruit', icon: PipelineIcon, action: 'pipelines' },
      { id: 'icon', icon: PaletteIcon },
      { id: 'blocks', icon: ColumnsIcon },
    ],
  },
};

function act(action: Action) {
  const store = useSessions.getState();
  store.openSettings(false);
  if (action === 'automata') store.openAutomata(true);
  else if (action === 'mods' || action === 'tools') store.openAddons(action);
  else if (action === 'dashboards') { if (dashboardsShown(store)) store.setView('dashboards'); else store.openAddons('mods'); }
  else if (action === 'keys') store.openSettings(true, 'keys');
  else if (action === 'accounts') store.openSettings(true, 'accounts');
  else if (action === 'devices') store.openSettings(true, 'devices');
  else if (action === 'shortcuts') store.openSettings(true, 'shortcuts');
  else if (action === 'look') store.openSettings(true, 'office', 'windowStyle');
  else if (action === 'pipelines') store.openTeams(true);
  else if (action === 'connections') store.openSettings(true, 'connections');
  else if (action === 'sessionTabs') store.openSettings(true, 'office', 'sessionLayout');
  else if (action === 'notch') store.openSettings(true, 'general', 'notch');
  else if (action === 'memory') store.openSettings(true, 'memory');
  else if (action === 'liveSessions') store.openSettings(true, 'sessions', 'maxLive');
  else store.openSettings(true, 'tags', 'tagRules');
}

function Inline({ text }: { text: string }) {
  let offset = 0;
  const parts = text.replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').split('`').map((part, at) => {
    const start = offset;
    offset += part.length + 1;
    return { start, part, code: at % 2 === 1 };
  });
  return <>{parts.map(({ start, part, code }) => (code ? <code key={start}>{part}</code> : <Fragment key={start}>{part}</Fragment>))}</>;
}

function ReleaseNews({ release, fresh, onAction }: { release: Release; fresh: boolean; onAction: (action: Action) => void }) {
  const words = t.showcase.whatsNew;
  const news = words.releases[release];
  const items = news.items as Record<string, { title: string; text: string }>;
  // the people to thank, when a release came from their pull requests
  const thanks = (news as { thanks?: string }).thanks;
  const [lead, ...rest] = LOOKS[release].items;
  return (
    <article className="cp-news__scroll" aria-labelledby={`news-${release}`}>
      <figure className="cp-news__shot"><img src={captureOf(release)} alt={items[lead.id].title} /></figure>
      <header className="cp-news__head">
        <p className="cp-news__kicker">{fresh && <span className="cp-news__fresh">{words.fresh}</span>}{words.kicker(release)}</p>
        <h2 id={`news-${release}`}>{news.title}</h2>
        <p>{items[lead.id].text}</p>
        {lead.action && <button type="button" className="cp-button" data-size="small" onClick={() => onAction(lead.action!)}>{words.actions[lead.action]}</button>}
      </header>
      <ul className="cp-news__items">
        {rest.map(({ id, icon: Icon, action }) => (
          <li key={id}>
            <span className="cp-news__icon"><Icon /></span>
            <div>
              <strong>{items[id].title}</strong>
              <p>{items[id].text}</p>
              {action && <button type="button" className="cp-news__action" onClick={() => onAction(action)}>{words.actions[action]}<ChevronRightIcon /></button>}
            </div>
          </li>
        ))}
      </ul>
      {thanks && <p className="cp-news__thanks">{thanks}</p>}
    </article>
  );
}

function History({ release }: { release: Release }) {
  const words = t.showcase.whatsNew;
  const [minors, setMinors] = useState<MinorNotes[] | null>(null);
  useEffect(() => {
    let live = true;
    void import('../../CHANGELOG.md?raw').then(({ default: text }) => { if (live) setMinors(parseChangelog(text, __APP_VERSION__)); });
    return () => { live = false; };
  }, []);
  return (
    <div className="cp-news__scroll" data-history="true">
      {minors?.map(({ minor, patches }, at) => (
        <details key={minor} className="cp-news__version" open={at === 0}>
          <summary>
            <ChevronRightIcon />
            <b>{minor}</b>
            {minor === release && <span>{words.releases[release].title}</span>}
          </summary>
          {patches.map(({ version, items }) => (
            <section key={version}>
              {patches.length > 1 && <h3>{version}</h3>}
              <ul>{items.map((item) => <li key={item}><Inline text={item} /></li>)}</ul>
            </section>
          ))}
        </details>
      ))}
    </div>
  );
}

function NewsDialog({ release, fresh, onClose }: { release: Release; fresh: boolean; onClose: () => void }) {
  const words = t.showcase.whatsNew;
  const [history, setHistory] = useState(false);
  return (
    <Modal title={words.title} onClose={onClose} look="showcase">
      <div className="cp-news">
        {history && (
          <header className="cp-news__bar">
            <button type="button" className="cp-icon-button" aria-label={words.back} title={words.back} onClick={() => setHistory(false)}><BackIcon /></button>
            <h2>{words.history}</h2>
          </header>
        )}
        <button type="button" className="cp-icon-button cp-news__close cp-own-close" aria-label={words.close} title={words.close} onClick={onClose}><CloseIcon /></button>
        {history ? <History release={release} /> : <ReleaseNews release={release} fresh={fresh} onAction={(action) => { onClose(); act(action); }} />}
        <footer className="cp-news__foot">
          {history
            ? <a className="cp-button" data-variant="quiet" href={`${REPOSITORY}/releases`} target="_blank" rel="noreferrer">{words.onGitHub}<ExternalLinkIcon /></a>
            : <button type="button" className="cp-button" data-variant="quiet" onClick={() => setHistory(true)}>{words.history}</button>}
          <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={onClose}>{words.close}</button>
        </footer>
      </div>
    </Modal>
  );
}

export function WhatsNew() {
  const showcase = useSessions((s) => s.showcase);
  const openShowcase = useSessions((s) => s.openShowcase);
  const [unseen, setUnseen] = useState(() => releaseToShow(__APP_VERSION__, readPreference<string | null>(SEEN_KEY, null)) as Release | null);
  const latest = releaseToShow(__APP_VERSION__, null) as Release | null;
  const close = () => { markNewsSeen(); setUnseen(null); openShowcase(null); };
  const release = showcase === 'whatsNew' ? latest : unseen;
  return release ? <NewsDialog release={release} fresh={showcase !== 'whatsNew'} onClose={close} /> : null;
}
