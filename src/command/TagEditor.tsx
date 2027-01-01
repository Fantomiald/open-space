import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { foldTag, isSavedTag, MAX_SAVED_TAGS, MAX_TAG, MAX_TAGS, parseTags, withoutTag, type SavedTag } from '../../shared/tags.ts';
import { tagHue } from '../design/tag-colors.ts';
import { t } from '../i18n/index.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { useSessions } from '../state/sessions.ts';
import { CheckIcon, CloseIcon, PencilIcon, PlusIcon, SparklesIcon, StarIcon, TagIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

function TagPile({ tags, hues, onEdit, onRemove }: { tags: readonly string[]; hues: (number | undefined)[]; onEdit: (tag: string) => void; onRemove: (tag: string) => void }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLSpanElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const words = t.session.detail;
  return (
    <span className="cp-tag-pile" ref={box} data-count={tags.length}>
      <button type="button" className="cp-tag-pile__button" aria-expanded={open} aria-haspopup="menu" aria-label={words.tagList} title={tags.join(', ')} onClick={() => setOpen(!open)}>
        <span className="cp-tag-pile__dots" aria-hidden="true">{tags.map((tag, index) => <i key={tag} className="cp-tag-dot" data-hue={hues[index] ?? 'none'} data-first={index === 0 || undefined} />)}</span>
        <span className="cp-tag-pile__rest">+{tags.length - 1}</span>
        <span className="cp-tag-pile__all">{tags.length}</span>
      </button>
      {open && (
        <div ref={menu} className="cp-detail__menu cp-tag-pile__menu" popover="manual" role="menu" aria-label={words.tagList}>
          {tags.map((tag, index) => (
            <div key={tag} className="cp-tag-pile__row">
              <button type="button" role="menuitem" title={words.changeTag} onClick={() => { close(); onEdit(tag); }}>
                <i className="cp-tag-dot" data-hue={hues[index] ?? 'none'} aria-hidden="true" /><span>{tag}</span><PencilIcon />
              </button>
              <button type="button" className="cp-icon-button" aria-label={words.removeTag(tag)} title={words.removeTag(tag)} onClick={() => onRemove(tag)}><CloseIcon /></button>
            </div>
          ))}
        </div>
      )}
    </span>
  );
}

export const TAG_PICKER_EVENT = 'snowkite:tag-picker';
const NO_SAVED_TAGS: readonly SavedTag[] = [];

const keepTag = (name: string) => {
  const { preferences, setPreferences } = useSessions.getState();
  const saved = preferences.savedTags ?? [];
  if (!isSavedTag(saved, name) && saved.length < MAX_SAVED_TAGS) setPreferences({ savedTags: [...saved, { name, hint: '' }] });
};

type PickerItem = { kind: 'session' | 'suggested' | 'saved' | 'create'; name: string };

function TagPicker({ tags, suggested, onChange, onClose }: { tags: readonly string[]; suggested?: string; onChange: (tags: string[]) => void; onClose: () => void }) {
  const saved = useSessions((s) => s.preferences.savedTags ?? NO_SAVED_TAGS);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const field = useRef<HTMLInputElement>(null);
  const words = t.session.detail;
  const typed = query.trim().slice(0, MAX_TAG);
  const matches = (name: string) => !typed || foldTag(name).includes(foldTag(typed));
  const has = (name: string) => tags.some((tag) => foldTag(tag) === foldTag(name));
  const shownSaved = saved.filter((tag) => matches(tag.name));
  const full = saved.length >= MAX_SAVED_TAGS;
  const items: PickerItem[] = [
    ...tags.filter((tag) => !isSavedTag(saved, tag) && matches(tag)).map((tag) => ({ kind: 'session' as const, name: tag })),
    ...(suggested && !has(suggested) && !isSavedTag(saved, suggested) && matches(suggested) ? [{ kind: 'suggested' as const, name: suggested }] : []),
    ...shownSaved.map((tag) => ({ kind: 'saved' as const, name: tag.name })),
    ...(typed && !isSavedTag(saved, typed) && !has(typed) && !(suggested && foldTag(suggested) === foldTag(typed)) ? [{ kind: 'create' as const, name: typed }] : []),
  ];
  const current = Math.min(active, Math.max(0, items.length - 1));

  const pick = (item: PickerItem) => {
    if (has(item.name)) onChange(withoutTag(tags, item.name));
    else if (tags.length < MAX_TAGS) onChange(parseTags([...tags, item.name].join(',')));
    if (item.kind === 'create' || item.kind === 'suggested') { setQuery(''); setActive(0); }
  };

  const keep = (name: string) => {
    if (full) return;
    keepTag(name);
    field.current?.focus();
  };

  const onKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      setActive((current + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % Math.max(1, items.length));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (items[current]) pick(items[current]);
    } else if (!query && /^[1-9]$/.test(e.key) && !e.metaKey && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      const tag = saved[Number(e.key) - 1];
      if (tag) pick({ kind: 'saved', name: tag.name });
    }
  };

  const row = (item: PickerItem, index: number) => {
    const checked = has(item.name);
    const digit = item.kind === 'saved' ? saved.findIndex((tag) => tag.name === item.name) + 1 : 0;
    const box = (
      <button key={`${item.kind}-${item.name}`} type="button" role="menuitemcheckbox" aria-checked={checked} className="cp-tag-picker__item" data-active={item.kind !== 'session' && index === current ? true : undefined} data-kind={item.kind} onPointerMove={() => setActive(index)} onClick={() => pick(item)}>
        <span className="cp-tag-picker__check" aria-hidden="true" />
        <i className="cp-tag-dot" data-hue={tagHue(item.name, saved) ?? 'none'} aria-hidden="true" />
        <span className="cp-tag-picker__name">{item.name}</span>
        {digit > 0 && digit <= 9 && !typed && <kbd className="cp-kbd">{digit}</kbd>}
        {item.kind === 'suggested' && index === current && <kbd className="cp-kbd">↵</kbd>}
      </button>
    );
    if (item.kind === 'session') return (
      <div key={`session-${item.name}`} className="cp-tag-picker__row" data-active={index === current || undefined}>
        {box}
        <Tooltip text={full ? words.tagsFull : words.keepInTags}>
          <button type="button" className="cp-tag-picker__keep" aria-label={words.keepInTags} aria-disabled={full || undefined} onPointerMove={() => setActive(index)} onClick={() => keep(item.name)}><StarIcon /></button>
        </Tooltip>
      </div>
    );
    return (
      item.kind === 'create' ? (
        <button key="create" type="button" role="menuitem" className="cp-tag-picker__item" data-active={index === current || undefined} data-kind="create" onPointerMove={() => setActive(index)} onClick={() => pick(item)}>
          <PlusIcon /><span className="cp-tag-picker__name">{words.createTag(item.name)}</span>
        </button>
      ) : box
    );
  };

  const savedFrom = items.findIndex((item) => item.kind === 'saved');
  const suggestedAt = items.findIndex((item) => item.kind === 'suggested');
  return (
    <div className="cp-tag-picker" role="dialog" aria-label={words.addTag}>
      <div className="cp-tag-picker__search">
        <TagIcon />
        <input ref={field} autoFocus value={query} maxLength={MAX_TAG} placeholder={words.tagSearch} aria-label={words.tagSearch} onChange={(e) => { setQuery(e.target.value); setActive(0); }} onKeyDown={onKey} spellCheck={false} />
        <kbd className="cp-kbd">esc</kbd>
      </div>
      <div className="cp-tag-picker__list" role="menu">
        {items[0]?.kind === 'session' && <div className="cp-tag-picker__label"><span>{words.otherTags}</span></div>}
        {items.map((item, index) => (item.kind === 'session' ? row(item, index) : null))}
        {suggestedAt >= 0 && <div className="cp-tag-picker__label"><span className="cp-tag-picker__why"><SparklesIcon />{words.tagSuggested}</span></div>}
        {suggestedAt >= 0 && row(items[suggestedAt], suggestedAt)}
        {savedFrom >= 0 && <div className="cp-tag-picker__label"><span>{words.yourTags}</span><span>{saved.length}</span></div>}
        {items.map((item, index) => (item.kind === 'saved' || item.kind === 'create' ? row(item, index) : null))}
      </div>
      <div className="cp-tag-picker__foot">
        <span>{words.tagPickerHint}</span>
        <button type="button" onClick={() => { onClose(); useSessions.getState().openSettings(true, 'tags', 'savedTags'); }}>{words.manageTags}</button>
      </div>
    </div>
  );
}

function SuggestedTag({ tag, onKeep, onDrop }: { tag: string; onKeep: () => void; onDrop: () => void }) {
  const words = t.session.detail;
  return (
    <span className="cp-suggested-tag" title={words.suggestedTitle}>
      <SparklesIcon /><span>{tag}</span>
      <button type="button" className="cp-suggested-tag__keep" aria-label={words.keepSuggested(tag)} title={words.keepSuggested(tag)} onClick={onKeep}><CheckIcon /></button>
      <button type="button" className="cp-suggested-tag__drop" aria-label={words.dropSuggested(tag)} title={words.dropSuggested(tag)} onClick={onDrop}><CloseIcon /></button>
    </span>
  );
}

export function TagEditor({ tags, onChange, id, suggested, onDropSuggested }: { tags: readonly string[]; onChange: (tags: string[]) => void; id: string; suggested?: string; onDropSuggested?: () => void }) {
  const [edited, setEdited] = useState<string | undefined>(undefined);
  const [picking, setPicking] = useState(false);
  const pickerBox = useRef<HTMLSpanElement>(null);
  const pickerMenu = useRef<HTMLDivElement>(null);
  const closePicker = useCallback(() => setPicking(false), []);
  useDismiss(picking, pickerBox, closePicker);
  useMenuBelow(picking, pickerBox, pickerMenu, 'start');
  useEffect(() => {
    const onOpen = (event: Event) => { if ((event as CustomEvent<string>).detail === id) setPicking(true); };
    window.addEventListener(TAG_PICKER_EVENT, onOpen);
    return () => window.removeEventListener(TAG_PICKER_EVENT, onOpen);
  }, [id]);
  const savedTags = useSessions((s) => s.preferences.savedTags);
  const hues = tags.map((tag) => tagHue(tag, savedTags));
  const words = t.session.detail;
  const field = (tag: string) => (
    <form className="cp-detail__edit" data-kind="tag" onSubmit={(e) => {
      e.preventDefault();
      const typed = parseTags(String(new FormData(e.currentTarget).get('value') ?? ''));
      onChange(tags.flatMap((each) => (each === tag ? typed : [each])));
      setEdited(undefined);
    }}>
      <label className="cp-sr-only" htmlFor={`${id}-tag-field`}>{words.tag}</label>
      <input
        id={`${id}-tag-field`} name="value" autoFocus defaultValue={tag} maxLength={MAX_TAG} size={Math.max(6, tag.length + 2)}
        placeholder={words.tagPlaceholder}
        onBlur={() => setEdited(undefined)} onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); setEdited(undefined); } }}
      />
    </form>
  );
  return (
    <>
      {tags.map((tag, index) => (edited === tag ? <span key={tag} className="cp-detail__tag-edit">{field(tag)}</span> : (
        <span key={tag} className="cp-tag" data-hue={hues[index] ?? 'none'} data-removable="true">
          <button type="button" className="cp-tag__text" title={words.changeTag} onClick={() => setEdited(tag)}>{tag}</button>
          <button type="button" className="cp-tag__remove" aria-label={words.removeTag(tag)} title={words.removeTag(tag)} onClick={() => onChange(withoutTag(tags, tag))}><CloseIcon /></button>
        </span>
      )))}
      {tags.length > 0 && edited === undefined && <TagPile tags={tags} hues={hues} onEdit={setEdited} onRemove={(tag) => onChange(withoutTag(tags, tag))} />}
      {suggested && !tags.length && onDropSuggested && (
        <SuggestedTag tag={suggested} onKeep={() => onChange([suggested])} onDrop={onDropSuggested} />
      )}
      <span className="cp-tag-picker__anchor" ref={pickerBox}>
        {tags.length < MAX_TAGS && (
          <button type="button" className="cp-tag" data-empty="true" title={`${words.addTag} (T)`} aria-expanded={picking} aria-haspopup="dialog" onClick={() => setPicking(!picking)}><PlusIcon /><span className="cp-tag__label">{words.tagShort}</span></button>
        )}
        {picking && (
          <div ref={pickerMenu} className="cp-detail__menu cp-tag-picker__menu" popover="manual">
            <TagPicker tags={tags} suggested={suggested} onChange={onChange} onClose={closePicker} />
          </div>
        )}
      </span>
    </>
  );
}
