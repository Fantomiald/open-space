import { useState } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { claudePageLinks, type PublishedPage } from '../state/feed.ts';
import { useSessions } from '../state/sessions.ts';
import { ChevronDownIcon, CloseIcon, ExternalLinkIcon, PlusIcon } from './Icons.tsx';

const MAX_LINKS = 12;

/** A page's title: its own, else the end of its address. */
export function pageTitle(page: Pick<PublishedPage, 'url' | 'title'>): string {
  return page.title || `claude.ai/…/${page.url.split('/').pop()?.slice(0, 8) ?? ''}`;
}

export function PagesView({ session, pages }: { session: SessionInfo; pages: readonly PublishedPage[] }) {
  const words = t.session.pages;
  const shownUrl = useSessions((s) => s.shownPages[session.id]);
  const showPage = useSessions((s) => s.showPage);
  const linksKey = `claudeLinks:${session.id}`;
  const [links, setLinks] = useState(() => readPreference<PublishedPage[]>(linksKey, []));
  const [pasting, setPasting] = useState(false);
  const [wrongLink, setWrongLink] = useState(false);
  const listed = [...pages, ...links.filter((link) => !pages.some((page) => page.url === link.url))];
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
          <Picker label={pageTitle(page)} title={page.url} value={page.url} aria={words.pick} onChange={(url) => showPage(session.id, url)}
            options={listed.length > 1 ? listed.map((each) => ({ value: each.url, label: pageTitle(each) })) : undefined} />
        )}
        {page && !pasting && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.paste} title={words.paste} onClick={() => setPasting(true)}><PlusIcon /></button>}
        {pasted && !pasting && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.forget} title={words.forget} onClick={() => forget(page.url)}><CloseIcon /></button>}
        {page && <a className="cp-icon-button" data-size="small" href={page.url} target="_blank" rel="noopener noreferrer" aria-label={words.onClaude} title={words.onClaude}><ExternalLinkIcon /></a>}
      </header>
      {wrongLink && <p className="cp-pages-view__notice" role="alert">{words.wrongLink}</p>}
      <div className="cp-browser__screen cp-pages-view__screen">
        {page?.copy ? <iframe className="cp-pages-view__frame" src={page.copy} title={pageTitle(page)} sandbox="allow-scripts" />
          : <div className="cp-browser__note"><p>{page ? words.noCopy : words.empty}</p></div>}
      </div>
      {page?.copy && <p className="cp-browser__caption">{words.copyOnly}</p>}
    </section>
  );
}

/** The page shown, as its text with a chevron, the native list over it to pick; without options, the text alone. */
function Picker({ label, title, value, aria, options, onChange }: { label: string; title: string; value: string; aria: string; options?: { value: string; label: string }[]; onChange: (value: string) => void }) {
  return (
    <span className="cp-pages-view__picker" data-kind="page" title={title}>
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
