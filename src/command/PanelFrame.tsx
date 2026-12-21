import type { KeyboardEventHandler, ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { BackIcon, RefreshIcon } from './Icons.tsx';

/**
 * A view shown in a session's panel in place of its conversation (what it changed, its MCP servers, its context, the
 * plan's usage): back to the conversation, a line saying what is there, its own `actions`, and a refresh. `footer`: a bar
 * kept under the scrolling body (the Changes view's pending comments).
 */
export function PanelFrame({ label, summary, onBack, onRefresh, refreshTitle, actions, footer, onKeyDown, children }: { label: string; summary: ReactNode; onBack?: () => void; onRefresh: () => void; refreshTitle?: string; actions?: ReactNode; footer?: ReactNode; onKeyDown?: KeyboardEventHandler<HTMLElement>; children: ReactNode }) {
  const words = t.session.panel;
  const refresh = refreshTitle ?? words.refresh;
  return (
    <section className="cp-panel-view" aria-label={label} onKeyDown={onKeyDown}>
      {(summary || onBack) && (
        <header className="cp-panel-view__head">
          {onBack && <button type="button" className="cp-button" data-variant="quiet" onClick={onBack}><BackIcon />{words.back}</button>}
          <p className="cp-panel-view__summary" aria-live="polite">{summary}</p>
          {actions}
          <button type="button" className="cp-icon-button" aria-label={refresh} title={refresh} onClick={onRefresh}><RefreshIcon /></button>
        </header>
      )}
      <div className="cp-panel-view__body">{children}</div>
      {footer}
    </section>
  );
}
