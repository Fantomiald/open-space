import type { ReactNode } from 'react';

/** One setting: its icon, title and what it does, and its control on the right (below it for a wide one). `config`: its name in Claude Code's /config. */
export function Row({ id, icon, title, hint, config, extra, wide, flash, children }: {
  id: string; icon: ReactNode; title: string; hint?: ReactNode; config?: string; extra?: ReactNode; wide?: boolean; flash?: boolean; children: ReactNode;
}) {
  return (
    <div className="cp-prefs__row" id={`setting-${id}`} data-wide={wide} data-flash={flash}>
      <span className="cp-prefs__row-icon">{icon}</span>
      <div className="cp-prefs__row-text">
        <span className="cp-prefs__row-title" id={`setting-${id}-title`} title={config && `/config: ${config}`}>{title}{config && <code className="cp-prefs__config">/config</code>}</span>
        {hint && <span className="cp-prefs__row-hint">{hint}</span>}
        {extra}
      </div>
      <div className="cp-prefs__row-control">{children}</div>
    </div>
  );
}

export function EmptyState({ icon, title, text, children }: { icon: ReactNode; title: string; text?: string; children?: ReactNode }) {
  return (
    <div className="cp-empty">
      <span className="cp-empty__icon">{icon}</span>
      <strong className="cp-empty__title">{title}</strong>
      {text && <p>{text}</p>}
      {children}
    </div>
  );
}

export function EmptyCard({ icon, title, text, children }: { icon: ReactNode; title: string; text: string; children?: ReactNode }) {
  return (
    <div className="cp-prefs__card cp-prefs__empty-card">
      <EmptyState icon={icon} title={title} text={text}>{children}</EmptyState>
    </div>
  );
}
