import type { KeyboardEvent, Ref } from 'react';
import { SearchIcon } from './Icons.tsx';

/** Where something is looked for: a field with its glass, and the key that leads to it while it is empty. */
export function SearchField({ ref, id, label, value, shortcut, onChange, onKeyDown }: {
  ref?: Ref<HTMLInputElement>; id?: string; label: string; value: string; shortcut?: string; onChange: (value: string) => void; onKeyDown?: (event: KeyboardEvent<HTMLInputElement>) => void;
}) {
  return (
    <label className="cp-search-field">
      <SearchIcon />
      <input ref={ref} id={id} type="search" value={value} placeholder={label} aria-label={label} autoComplete="off" spellCheck={false} onChange={(event) => onChange(event.target.value)} onKeyDown={onKeyDown} />
      {shortcut && !value && <kbd className="cp-kbd">{shortcut}</kbd>}
    </label>
  );
}
