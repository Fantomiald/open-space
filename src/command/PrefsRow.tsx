import { type ReactNode, useRef, useState } from 'react';
import { typedNumber } from '../state/settings-index.ts';
import { Halo } from './Halo.tsx';

/** One setting: its icon, title and what it does, and its control on the right (below it for a wide one). `config`: its name in Claude Code's /config. */
export function Row({ id, icon, title, badge, hint, config, extra, wide, sub, flash, children }: {
  id: string; icon: ReactNode; title: string; badge?: string; hint?: ReactNode; config?: string; extra?: ReactNode; wide?: boolean; sub?: boolean; flash?: boolean; children: ReactNode;
}) {
  return (
    <div className="cp-prefs__row" id={`setting-${id}`} data-wide={wide} data-sub={sub || undefined} data-flash={flash}>
      <span className="cp-prefs__row-icon">{icon}</span>
      <div className="cp-prefs__row-text">
        <span className="cp-prefs__row-title" id={`setting-${id}-title`} title={config && `/config: ${config}`}>{title}{badge && <span className="cp-prefs__badge">{badge}</span>}{config && <code className="cp-prefs__config">/config</code>}</span>
        {hint && <span className="cp-prefs__row-hint">{hint}</span>}
        {extra}
      </div>
      <div className="cp-prefs__row-control">{children}</div>
    </div>
  );
}

export function Block({ id, hint, flash, children }: { id: string; hint: ReactNode; flash?: boolean; children: ReactNode }) {
  return (
    <div className="cp-prefs__row cp-prefs__block" id={`setting-${id}`} data-wide="true" data-flash={flash}>
      <span className="cp-prefs__row-hint">{hint}</span>
      {children}
    </div>
  );
}

/** `halo`: for a view that is empty as a whole, or busy (it starts, it waits): never a row, a box or a search without a match. */
export function EmptyState({ icon, title, text, halo, children }: { icon: ReactNode; title: string; text?: string; halo?: 'calm' | 'busy'; children?: ReactNode }) {
  const mark = <span className="cp-empty__icon">{icon}</span>;
  return (
    <div className="cp-empty" role={halo === 'busy' ? 'status' : undefined}>
      {halo ? <Halo busy={halo === 'busy'} around={40}>{mark}</Halo> : mark}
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

/**
 * A whole number within bounds. What is typed stays in the field until it is left; only a number within bounds is told,
 * and what was there before comes back otherwise. `fallback`: the value in effect when there is none, shown as hint.
 */
export function NumberField({ label, value, min, max, fallback, disabled, onChange }: {
  label: string; value: number | undefined; min: number; max: number; fallback: number; disabled?: boolean; onChange: (value: number | undefined) => void;
}) {
  const [typed, setTyped] = useState<string | null>(null);
  const before = useRef(value);
  return (
    <input
      type="number" min={min} max={max} step={1} inputMode="numeric" aria-label={label} disabled={disabled}
      // the default is shown as a value: from an empty field the arrows would start at 0 and end on the minimum
      value={typed ?? value ?? fallback}
      onChange={(e) => {
        if (typed === null) before.current = value;
        setTyped(e.target.value);
        onChange(typedNumber(e.target.value, { min, max, fallback, before: before.current, current: value }));
      }}
      onBlur={() => setTyped(null)}
    />
  );
}

export function Choice<T extends string>({ labelledBy, value, options, onChange, disabled, mono }: {
  labelledBy: string; value: T; options: readonly (readonly [T, string, boolean?])[]; onChange: (value: T) => void; disabled?: boolean; mono?: boolean;
}) {
  return (
    <div className="cp-segmented cp-settings__choice" role="radiogroup" aria-labelledby={labelledBy} aria-disabled={disabled || undefined} data-mono={mono || undefined}>
      {options.map(([option, label, off]) => (
        <button key={option || 'auto'} type="button" role="radio" aria-checked={value === option} disabled={disabled || off} onClick={() => onChange(option)}>{label}</button>
      ))}
    </div>
  );
}
