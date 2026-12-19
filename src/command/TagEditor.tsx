import { useCallback, useRef, useState } from 'react';
import { MAX_TAG, MAX_TAGS, parseTags, withoutTag } from '../../shared/tags.ts';
import { sessionTagHues } from '../design/tag-colors.ts';
import { t } from '../i18n/index.ts';
import { CloseIcon, PencilIcon, PlusIcon, TagIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

function TagPile({ tags, hues, onEdit, onRemove }: { tags: readonly string[]; hues: number[]; onEdit: (tag: string) => void; onRemove: (tag: string) => void }) {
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
        <span className="cp-tag-pile__dots" aria-hidden="true">{tags.map((tag, index) => <i key={tag} className="cp-tag-dot" data-hue={hues[index]} data-first={index === 0 || undefined} />)}</span>
        <span className="cp-tag-pile__rest">+{tags.length - 1}</span>
        <span className="cp-tag-pile__all">{tags.length}</span>
      </button>
      {open && (
        <div ref={menu} className="cp-detail__menu cp-tag-pile__menu" popover="manual" role="menu" aria-label={words.tagList}>
          {tags.map((tag, index) => (
            <div key={tag} className="cp-tag-pile__row">
              <button type="button" role="menuitem" title={words.changeTag} onClick={() => { close(); onEdit(tag); }}>
                <i className="cp-tag-dot" data-hue={hues[index]} aria-hidden="true" /><span>{tag}</span><PencilIcon />
              </button>
              <button type="button" className="cp-icon-button" aria-label={words.removeTag(tag)} title={words.removeTag(tag)} onClick={() => onRemove(tag)}><CloseIcon /></button>
            </div>
          ))}
        </div>
      )}
    </span>
  );
}

export function TagEditor({ tags, onChange, id }: { tags: readonly string[]; onChange: (tags: string[]) => void; id: string }) {
  const [edited, setEdited] = useState<string | null | undefined>(undefined);
  const hues = sessionTagHues([...tags]);
  const words = t.session.detail;
  const field = (tag: string | null) => (
    <form className="cp-detail__edit" data-kind="tag" onSubmit={(e) => {
      e.preventDefault();
      const typed = parseTags(String(new FormData(e.currentTarget).get('value') ?? ''));
      onChange(tag === null ? parseTags([...tags, ...typed].join(',')) : tags.flatMap((each) => (each === tag ? typed : [each])));
      setEdited(undefined);
    }}>
      <label className="cp-sr-only" htmlFor={`${id}-tag-field`}>{words.tag}</label>
      <input
        id={`${id}-tag-field`} name="value" autoFocus defaultValue={tag ?? ''} maxLength={MAX_TAG} size={Math.max(6, (tag ?? '').length + 2)}
        placeholder={tag === null ? words.newTag : words.tagPlaceholder}
        onBlur={() => setEdited(undefined)} onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); setEdited(undefined); } }}
      />
    </form>
  );
  return (
    <>
      {tags.map((tag, index) => (edited === tag ? <span key={tag} className="cp-detail__tag-edit">{field(tag)}</span> : (
        <span key={tag} className="cp-tag" data-hue={hues[index]} data-removable="true">
          <button type="button" className="cp-tag__text" title={words.changeTag} onClick={() => setEdited(tag)}><TagIcon />{tag}</button>
          <button type="button" className="cp-tag__remove" aria-label={words.removeTag(tag)} title={words.removeTag(tag)} onClick={() => onChange(withoutTag(tags, tag))}><CloseIcon /></button>
        </span>
      )))}
      {tags.length > 0 && edited === undefined && <TagPile tags={tags} hues={hues} onEdit={setEdited} onRemove={(tag) => onChange(withoutTag(tags, tag))} />}
      {tags.length < MAX_TAGS && (edited === null ? field(null) : (
        <button type="button" className="cp-tag" data-empty="true" title={words.addTag} onClick={() => setEdited(null)}><PlusIcon /><span className="cp-tag__label">{words.tagShort}</span></button>
      ))}
    </>
  );
}
