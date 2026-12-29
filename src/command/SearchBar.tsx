import { useId, type RefObject } from 'react';
import { t } from '../i18n/index.ts';
import { ChevronDownIcon, ChevronUpIcon, CloseIcon, SearchIcon } from './Icons.tsx';

export interface SearchBarProps {
  field: RefObject<HTMLInputElement | null>;
  label: string;
  query: string;
  onQuery: (query: string) => void;
  status: string;
  count: number;
  onNext: () => void;
  onPrevious: () => void;
  onClose: () => void;
}

export function SearchBar({ field, label, query, onQuery, status, count, onNext, onPrevious, onClose }: SearchBarProps) {
  const id = useId();
  const words = t.session.search;
  return (
    <div className="cp-search" role="search">
      <SearchIcon />
      <label className="cp-sr-only" htmlFor={id}>{label}</label>
      <input
        ref={field} id={id} type="search" value={query} placeholder={label} autoComplete="off" spellCheck={false}
        onChange={(event) => onQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === 'Enter') { event.preventDefault(); if (event.shiftKey) onPrevious(); else onNext(); }
          // Escape closes the bar here, instead of interrupting the session (App.tsx)
          if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); onClose(); }
        }}
      />
      <span className="cp-search__count" aria-live="polite">{query.trim() ? status : ''}</span>
      <button type="button" className="cp-icon-button" data-size="small" aria-label={words.previous} title={words.previousTitle} disabled={count < 2} onClick={onPrevious}><ChevronUpIcon /></button>
      <button type="button" className="cp-icon-button" data-size="small" aria-label={words.next} title={words.nextTitle} disabled={count < 2} onClick={onNext}><ChevronDownIcon /></button>
      <button type="button" className="cp-icon-button" data-size="small" aria-label={words.close} title={words.closeTitle} onClick={onClose}><CloseIcon /></button>
    </div>
  );
}
