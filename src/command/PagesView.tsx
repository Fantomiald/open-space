import { createElement, type ReactNode, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { AccountInfo, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { claudePageLinks, type PublishedPage } from '../state/feed.ts';
import { useSessions } from '../state/sessions.ts';
import { AccountBadge, accountName } from './Accounts.tsx';
import { ChevronDownIcon, CloseIcon, ExternalLinkIcon, PagesIcon, PlusIcon, RefreshIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';

/** `away`: on a sign-in page; `home`: elsewhere on claude.ai (where a sign-in may end); `unknown`: never told, shown as it is */
type PageState = 'loading' | 'shown' | 'away' | 'home' | 'signedOut' | 'denied' | 'otherAccount' | 'unknown';

interface WebviewElement extends HTMLElement {
  executeJavaScript: (code: string) => Promise<unknown>;
  loadURL: (url: string) => Promise<void>;
}

const MAX_LINKS = 12;
const PROBE_MS = 500;
const PROBES_BEFORE_UNKNOWN = 20;

const PROBE = `(() => {
  const org = (document.cookie.match(/(?:^|; )lastActiveOrg=([^;]*)/) || [])[1] || '';
  const state = (() => {
    if (location.hostname !== 'claude.ai') return 'away';
    if (!location.pathname.includes('artifact')) return ['/login', '/magic-link', '/sso', '/oauth'].some((start) => location.pathname.startsWith(start)) ? 'away' : 'home';
    if (document.querySelector('#frame-slot iframe')) return 'shown';
    const error = document.getElementById('err');
    if (error && error.getClientRects().length) return error.querySelector('[data-sign-in]') || !org ? 'signedOut' : 'denied';
    return 'loading';
  })();
  return { state, org };
})()`;

type Account = Pick<AccountInfo, 'id' | 'name' | 'email' | 'pinnedEmail' | 'orgId'>;

export const partitionOf = (account: Pick<Account, 'id' | 'email' | 'pinnedEmail'>) =>
  `persist:claude-${(account.pinnedEmail || account.email || account.id || 'main').toLowerCase().replace(/[^\w-]/g, '_')}`;
const isBlocked = (state: PageState | undefined) => state === 'signedOut' || state === 'denied' || state === 'otherAccount';
const isSettled = (state: PageState | undefined) => isBlocked(state) || state === 'unknown';

let knownTitles: Record<string, string> | null = null;
const readTitles = () => { knownTitles ??= readPreference<Record<string, string>>('pageTitles', {}); return knownTitles; };

/** A page's title: its own, else the one its page showed last, else the end of its address. */
export function pageTitle(page: Pick<PublishedPage, 'url' | 'title'>, titles = readTitles()): string {
  return page.title || titles[page.url] || `claude.ai/…/${page.url.split('/').pop()?.slice(0, 8) ?? ''}`;
}

function rememberAccount(url: string, accountId: string) {
  const remembered = readPreference<Record<string, string>>('pageAccounts', {});
  if (remembered[url] !== accountId) writePreference('pageAccounts', { ...remembered, [url]: accountId });
}

export function PagesView({ session, pages }: { session: SessionInfo; pages: readonly PublishedPage[] }) {
  const words = t.session.pages;
  const live = !!window.openSpaceDesktop;
  const shownUrl = useSessions((s) => s.shownPages[session.id]);
  const showPage = useSessions((s) => s.showPage);
  const linksKey = `claudeLinks:${session.id}`;
  const [links, setLinks] = useState(() => readPreference<PublishedPage[]>(linksKey, []));
  const [pasting, setPasting] = useState(false);
  const [wrongLink, setWrongLink] = useState(false);
  const [reloads, setReloads] = useState(0);
  const [accountSlot, setAccountSlot] = useState<HTMLElement | null>(null);
  const [titles, setTitles] = useState(readTitles);
  const listed = [...pages, ...links.filter((link) => !pages.some((page) => page.url === link.url))];
  const titleOf = (each: PublishedPage) => pageTitle(each, titles);
  const page = listed.find((each) => each.url === shownUrl) ?? listed[0];

  const paste = (typed: string) => {
    const url = claudePageLinks(typed.trim())[0];
    if (!url) { setWrongLink(true); return; }
    if (!listed.some((each) => each.url === url)) {
      const next = [{ url, title: '', copy: null }, ...links].slice(0, MAX_LINKS);
      setLinks(next);
      writePreference(linksKey, next);
    }
    showPage(session.id, url);
    setPasting(false);
    setWrongLink(false);
  };
  const forget = (url: string) => {
    const next = links.filter((link) => link.url !== url);
    setLinks(next);
    writePreference(linksKey, next);
  };
  const named = (url: string, title: string) => {
    if (titles[url] === title) return;
    const next = { ...titles, [url]: title };
    knownTitles = next;
    setTitles(next);
    writePreference('pageTitles', next);
  };
  const pasted = page && !pages.some((each) => each.url === page.url);

  return (
    <section className="cp-panel-view cp-browser cp-pages-view" aria-label={words.label}>
      <header className="cp-panel-view__head cp-browser__bar">
        {pasting || !page ? (
          <form className="cp-browser__address" onSubmit={(event) => { event.preventDefault(); paste(String(new FormData(event.currentTarget).get('link') ?? '')); }}>
            <label className="cp-sr-only" htmlFor={`page-link-${session.id}`}>{words.paste}</label>
            <input
              id={`page-link-${session.id}`} name="link" placeholder={words.pastePlaceholder} spellCheck={false} autoComplete="off" autoFocus={pasting}
              aria-invalid={wrongLink || undefined} title={wrongLink ? words.wrongLink : undefined}
              onChange={() => setWrongLink(false)}
              onKeyDown={(event) => { if (event.key === 'Escape' && page) { event.stopPropagation(); setPasting(false); setWrongLink(false); } }}
            />
          </form>
        ) : (
          <Picker kind="page" label={titleOf(page)} title={page.url} value={page.url} aria={words.pick} onChange={(url) => showPage(session.id, url)}
            options={listed.length > 1 ? listed.map((each) => ({ value: each.url, label: titleOf(each) })) : undefined} />
        )}
        {page && live && <span className="cp-pages-view__slot" ref={setAccountSlot} />}
        {page && !pasting && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.paste} title={words.paste} onClick={() => setPasting(true)}><PlusIcon /></button>}
        {pasted && !pasting && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.forget} title={words.forget} onClick={() => forget(page.url)}><CloseIcon /></button>}
        {page && live && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.reload} title={words.reload} onClick={() => setReloads(reloads + 1)}><RefreshIcon /></button>}
        {page && <a className="cp-icon-button" data-size="small" href={page.url} target="_blank" rel="noopener noreferrer" aria-label={words.onClaude} title={words.onClaude}><ExternalLinkIcon /></a>}
      </header>
      {wrongLink && <p className="cp-pages-view__notice" role="alert">{words.wrongLink}</p>}
      <div className="cp-browser__screen cp-pages-view__screen">
        {!page ? <EmptyState halo="calm" icon={<PagesIcon />} title={words.emptyTitle} text={words.empty} />
          : live ? <LivePage key={`${page.url}#${reloads}`} page={page} preferred={session.account} accountSlot={accountSlot} onTitle={(title) => named(page.url, title)} />
          : page.copy ? <iframe className="cp-pages-view__frame" src={page.copy} title={titleOf(page)} sandbox="allow-scripts" />
          : <div className="cp-browser__note"><p>{words.noCopy}</p></div>}
      </div>
      {page && !live && page.copy && <p className="cp-browser__caption">{words.copyOnly}</p>}
    </section>
  );
}

/**
 * The page live from claude.ai, signed in with one of the user's accounts: the one that opened it last, else the
 * session's. Open Space's copy shows while it loads. Signed out or without access there, the other accounts try it
 * at once, out of sight, and the first that shows it takes over.
 */
function LivePage({ page, preferred, accountSlot, onTitle }: { page: PublishedPage; preferred: string | undefined; accountSlot: HTMLElement | null; onTitle: (title: string) => void }) {
  const words = t.session.pages;
  const known = useSessions((s) => s.accounts);
  const accounts: Account[] = known.length ? known : [{ id: preferred ?? '', name: '' }];
  const [current, setCurrent] = useState(() => {
    const remembered = readPreference<Record<string, string>>('pageAccounts', {})[page.url];
    const listed = (id: string | undefined) => id !== undefined && (!known.length || known.some((account) => account.id === id));
    return [remembered, preferred].find(listed) ?? accounts[0].id;
  });
  const [chosen, setChosen] = useState(false);
  const [states, setStates] = useState<Record<string, PageState>>({});
  const report = (accountId: string, state: PageState) => setStates((before) => (before[accountId] === state ? before : { ...before, [accountId]: state }));
  const mine = states[current] ?? 'loading';
  const [title, setTitle] = useState('');
  const others = accounts.filter((account) => account.id !== current);
  const othersDone = others.every((account) => isSettled(states[account.id]));
  // tried out of sight until one shows it or all have answered, then let go
  const probing = isBlocked(mine) && !chosen && !othersDone ? others : [];
  const found = probing.find((account) => states[account.id] === 'shown');

  useEffect(() => {
    if (known.length && !known.some((account) => account.id === current)) setCurrent(known[0].id);
  }, [known, current]);
  useEffect(() => {
    if (found) { setCurrent(found.id); rememberAccount(page.url, found.id); }
  }, [found, page.url]);
  useEffect(() => {
    if (mine === 'shown') rememberAccount(page.url, current);
  }, [mine, current, page.url]);
  useEffect(() => {
    if (mine === 'shown' && title && !page.title) onTitle(title);
  }, [mine, title, page.title, onTitle]);

  const shownAccount = known.find((account) => account.id === current);
  const nameOf = (accountId: string) => accountName(accounts.find((account) => account.id === accountId) ?? { name: '' });
  const allBlocked = isBlocked(mine) && (chosen || others.every((account) => isBlocked(states[account.id])));
  const anyDenied = mine === 'denied' || others.some((account) => states[account.id] === 'denied');
  const covered = mine === 'loading' && !!page.copy;
  const currentAccount = accounts.find((account) => account.id === current) ?? accounts[0];
  const signOut = () => { void window.openSpaceDesktop?.signOutClaude?.(partitionOf(currentAccount)).then(() => setStates(({ [current]: _gone, ...rest }) => rest)); };

  return (
    <>
      {covered && page.copy && <iframe className="cp-pages-view__frame" src={page.copy} title={pageTitle(page)} sandbox="allow-scripts" />}
      <Webview url={page.url} partition={partitionOf(currentAccount)} org={currentAccount.orgId} hidden={covered || mine === 'otherAccount'} onState={(state) => report(current, state)} onTitle={setTitle} key={`${current}#${mine === 'otherAccount' ? 'out' : 'in'}`} />
      {probing.map((account) => <Webview key={account.id} url={page.url} partition={partitionOf(account)} org={account.orgId} hidden onState={(state) => report(account.id, state)} />)}
      {mine === 'otherAccount' && (chosen || allBlocked) && (
        <div className="cp-pages-view__account">
          <p>{words.otherAccount(nameOf(current), currentAccount.pinnedEmail || currentAccount.email || '')}</p>
          {window.openSpaceDesktop?.signOutClaude && <button type="button" className="cp-button" data-size="small" onClick={signOut}>{words.signOut}</button>}
        </div>
      )}
      {allBlocked && mine !== 'otherAccount' && <p className="cp-pages-view__account">{anyDenied ? words.denied : words.signedOut(nameOf(current))}</p>}
      {accounts.length > 1 && accountSlot && createPortal(
        <Picker
          kind="account" label={nameOf(current)} title={words.account} value={current} aria={words.account}
          badge={shownAccount && <AccountBadge account={shownAccount} />}
          options={accounts.map((account) => ({ value: account.id, label: accountName(account) }))}
          onChange={(id) => { setChosen(true); setCurrent(id); }}
        />,
        accountSlot,
      )}
    </>
  );
}

/**
 * claude.ai in a webview of the Mac app (desktop/main.ts allows only claude.ai, its sign-in pages and these
 * partitions), telling what it shows. Back on claude.ai after a sign-in, it goes to the page again, once. A page that
 * never says what it shows (claude.ai changed it) is shown as it is.
 */
function Webview({ url, partition, org, hidden, onState, onTitle }: { url: string; partition: string; org?: string; hidden: boolean; onState: (state: PageState) => void; onTitle?: (title: string) => void }) {
  const ref = useRef<WebviewElement>(null);
  const handlers = useRef({ onState, onTitle });
  handlers.current = { onState, onTitle };
  useEffect(() => {
    const view = ref.current;
    if (!view) return;
    let timer: ReturnType<typeof setInterval> | undefined;
    let probes = 0;
    let signingIn = false;
    let returned = false;
    const look = async () => {
      try {
        const found = (await view.executeJavaScript(PROBE)) as { state: PageState; org: string };
        let state = found.state;
        if ((state === 'shown' || state === 'denied') && org && found.org && found.org !== org) state = 'otherAccount';
        if (state === 'away' || state === 'signedOut') signingIn = true;
        if (state === 'home' && signingIn && !returned) { returned = true; clearInterval(timer); void view.loadURL(url); return; }
        if (state === 'loading' && ++probes >= PROBES_BEFORE_UNKNOWN) state = 'unknown';
        handlers.current.onState(state === 'home' ? 'unknown' : state);
        if (state !== 'loading') clearInterval(timer);
      } catch {
        // a page on its way out: the next one is looked at once ready
      }
    };
    const start = () => { clearInterval(timer); probes = 0; timer = setInterval(look, PROBE_MS); void look(); };
    const titled = (event: Event) => {
      const title = ((event as Event & { title?: string }).title ?? '').replace(/\s*[-–|]\s*Claude$/, '').trim();
      if (title && title !== 'Claude') handlers.current.onTitle?.(title);
    };
    view.addEventListener('dom-ready', start);
    view.addEventListener('did-navigate-in-page', start);
    view.addEventListener('page-title-updated', titled);
    return () => {
      clearInterval(timer);
      view.removeEventListener('dom-ready', start);
      view.removeEventListener('did-navigate-in-page', start);
      view.removeEventListener('page-title-updated', titled);
    };
  }, [url, org]);
  return createElement('webview', { ref, src: url, partition, allowpopups: 'true', className: 'cp-pages-view__live', 'data-hidden': hidden || undefined });
}

/** A choice shown as its text with a chevron (and a badge), the native list over it to pick; without options, the text alone. */
function Picker({ kind, label, title, value, aria, badge, options, onChange }: { kind: 'page' | 'account'; label: string; title: string; value: string; aria: string; badge?: ReactNode; options?: { value: string; label: string }[]; onChange: (value: string) => void }) {
  return (
    <span className="cp-pages-view__picker" data-kind={kind} title={title}>
      {badge}
      <span className="cp-pages-view__picked">{label}</span>
      {options && <ChevronDownIcon />}
      {options && (
        <select value={value} aria-label={aria} onChange={(event) => onChange(event.target.value)}>
          {options.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
        </select>
      )}
    </span>
  );
}
