import { useState } from 'react';
import { t } from '../i18n/index.ts';
import { actionName, type FeedItem } from '../state/feed.ts';
import { fileUrl } from '../state/machines.ts';
import type { Viewed } from './Viewer.tsx';

/** The lines of an output shown before "… +N lines" opens the rest, like Claude Code before ctrl+o. */
const SHOWN_LINES = 3;

/**
 * One action of a session as Claude Code shows it (Preferences.detailedActions): "Bash(the command)", then what it
 * gave back: its first lines, how many lines a file read had, the picture it read, or that it is still running or failed.
 */
export function ActionBlock({ call, sessionId, onView }: { call: FeedItem & { kind: 'tool' }; sessionId: string; onView: (image: Viewed) => void }) {
  const words = t.session.feed.action;
  const [open, setOpen] = useState(false);
  const output = call.output?.read ? undefined : call.output;
  const kept = output?.lines ?? [];
  const lines = open ? kept : kept.slice(0, SHOWN_LINES);
  const status = call.ok === null ? 'running' : call.ok ? 'done' : 'failed';
  return (
    <li className="cp-feed__item" data-kind="action">
      <div className="cp-edit" data-status={status}>
        <p className="cp-edit__head"><code>{actionName(call.tool)}</code>{call.detail ? `(${call.detail})` : ''}</p>
        <Outcome call={call} lines={lines} sessionId={sessionId} onView={onView} />
        {open && output && output.total > kept.length && <p className="cp-edit__summary">{words.cut(output.total - kept.length)}</p>}
        {output && output.total > SHOWN_LINES && (
          <button type="button" className="cp-edit__more" onClick={() => setOpen(!open)}>{open ? t.session.feed.diff.less : t.session.feed.diff.more(output.total - lines.length)}</button>
        )}
      </div>
    </li>
  );
}

/** What the call gave back, or how it stands while it has nothing to show. */
function Outcome({ call, lines, sessionId, onView }: { call: FeedItem & { kind: 'tool' }; lines: readonly string[]; sessionId: string; onView: (image: Viewed) => void }) {
  const words = t.session.feed.action;
  if (call.ok === null) return <p className="cp-edit__summary">{words.running}</p>;
  if (call.output?.image) return <PictureRead src={fileUrl(sessionId, `/attachments/${call.output.image}`)} title={call.detail} onView={onView} />;
  if (call.output?.read) return <p className="cp-edit__summary">{words.read(call.output.total)}</p>;
  if (lines.length) return <pre className="cp-edit__output">{lines.join('\n')}</pre>;
  if (call.ok && call.quiet) return null;
  return <p className="cp-edit__summary">{call.ok ? words.empty : words.failed}</p>;
}

/** The picture a Read call gave back, opened in large on a click. */
function PictureRead({ src, title, onView }: { src: string; title: string; onView: (image: Viewed) => void }) {
  const alt = title.split('/').pop() ?? '';
  return (
    <button type="button" className="cp-edit__image" title={t.session.feed.imageTitle} onClick={() => onView({ src, alt, caption: title, kind: 'image' })}>
      <img src={src} alt={alt} loading="lazy" />
    </button>
  );
}
