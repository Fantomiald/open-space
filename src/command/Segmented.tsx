import type { ReactNode } from 'react';

export type SegmentedItem<Key extends string> = { key: Key; label: ReactNode; title?: string };

export function Segmented<Key extends string>({ label, value, items, onChange, className, disabled }: {
  label: string; value: Key | null; items: readonly SegmentedItem<Key>[]; onChange: (key: Key) => void; className?: string; disabled?: boolean;
}) {
  return (
    <div className={className ? `cp-segmented ${className}` : 'cp-segmented'} role="tablist" aria-label={label}>
      {items.map((item) => (
        <button key={item.key} type="button" role="tab" aria-selected={value === item.key} title={item.title} disabled={disabled} onClick={() => onChange(item.key)}>{item.label}</button>
      ))}
    </div>
  );
}
