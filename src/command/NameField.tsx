import { useRef } from 'react';

/** A name written in its line: Enter and leaving keep it, Escape gives it up. */
export function NameField({ name, label, longest = 40, onDone, onCancel }: { name: string; label: string; longest?: number; onDone: (name: string) => void; onCancel: () => void }) {
  const left = useRef(false);
  const end = (action: () => void) => { if (!left.current) { left.current = true; action(); } };
  return (
    <input
      className="cp-list__rename" defaultValue={name.slice(0, longest)} maxLength={longest} aria-label={label} autoFocus onFocus={(event) => { event.currentTarget.select(); event.currentTarget.scrollIntoView({ block: 'nearest' }); }}
      onKeyDown={(event) => {
        event.stopPropagation();
        const { value } = event.currentTarget;
        if (event.key === 'Enter') end(() => onDone(value));
        if (event.key === 'Escape') end(onCancel);
      }}
      onBlur={(event) => { const { value } = event.currentTarget; end(() => onDone(value)); }}
    />
  );
}
