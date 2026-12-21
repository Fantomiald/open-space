import type { CSSProperties } from 'react';

/** One usage bar of an account's row: its label, its percent (none: a dash), or the text shown in its place. */
export function Meter({ label, value, shown }: { label: string; value: number | null; shown?: string }) {
  return (
    <span className="cp-accounts__meter" data-level={value === null ? undefined : value >= 90 ? 'high' : value >= 70 ? 'mid' : undefined}>
      <span className="cp-accounts__meter-text"><span>{label}</span><span>{shown ?? (value === null ? '-' : `${value} %`)}</span></span>
      <span className="cp-accounts__meter-bar" style={{ '--fill': `${value ?? 0}%` } as CSSProperties} />
    </span>
  );
}
