import { useState } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { readPreference } from '../lib/preferences.ts';
import type { PublishedPage } from '../state/feed.ts';
import { useSessions } from '../state/sessions.ts';
import { ChevronDownIcon, ExternalLinkIcon, PagesIcon } from './Icons.tsx';
import { PreviewBar } from './PreviewBar.tsx';
import { EmptyState } from './PrefsRow.tsx';

/** A page's title: its own, else the end of its address. */
export function pageTitle(page: Pick<PublishedPage, 'url' | 'title'>): string {
  return page.title || `claude.ai/…/${page.url.split('/').pop()?.slice(0, 8) ?? ''}`;
}

export function PagesView({ session, pages }: { session: SessionInfo; pages: readonly PublishedPage[] }) {
  const words = t.session.pages;
  const shownUrl = useSessions((s) => s.shownPages[session.id]);
  const showPage = useSessions((s) => s.showPage);
  const linksKey = `claudeLinks:${session.id}`;
  const [links] = useState(() => readPreference<PublishedPage[]>(linksKey, []));
  const listed = [...pages, ...links.filter((link) => !pages.some((page) => page.url === link.url))];
  const page = listed.find((each) => each.url === shownUrl) ?? listed[0];

  return (
    <section className="cp-panel-view cp-browser cp-pages-view" aria-label={words.label}>
      <PreviewBar>
        {page && (
          <Picker label={pageTitle(page)} title={page.url} value={page.url} aria={words.pick} onChange={(url) => showPage(session.id, url)}
            options={listed.length > 1 ? listed.map((each) => ({ value: each.url, label: pageTitle(each) })) : undefined} />
        )}
        {page && <a className="cp-icon-button" data-size="small" href={page.url} target="_blank" rel="noopener noreferrer" aria-label={words.onClaude} title={words.onClaude}><ExternalLinkIcon /></a>}
      </PreviewBar>
      <div className="cp-browser__screen cp-pages-view__screen">
        {!page && <EmptyState halo="calm" icon={<PagesIcon />} title={words.emptyTitle} text={words.empty} />}
        {page?.copy && <iframe className="cp-pages-view__frame" src={page.copy} title={pageTitle(page)} sandbox="allow-scripts" />}
        {page && !page.copy && <div className="cp-browser__note"><p>{words.noCopy}</p></div>}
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
