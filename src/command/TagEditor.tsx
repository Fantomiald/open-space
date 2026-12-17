import { useState } from 'react';
import { MAX_TAG, MAX_TAGS, parseTags, withoutTag } from '../../shared/tags.ts';
import { sessionTagHues } from '../design/tag-colors.ts';
import { t } from '../i18n/index.ts';
import { CloseIcon, PlusIcon, TagIcon } from './Icons.tsx';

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
      {tags.map((tag, index) => (edited === tag ? <span key={tag}>{field(tag)}</span> : (
        <span key={tag} className="cp-tag" data-hue={hues[index]} data-removable="true">
          <button type="button" className="cp-tag__text" title={words.changeTag} onClick={() => setEdited(tag)}><TagIcon />{tag}</button>
          <button type="button" className="cp-tag__remove" aria-label={words.removeTag(tag)} title={words.removeTag(tag)} onClick={() => onChange(withoutTag(tags, tag))}><CloseIcon /></button>
        </span>
      )))}
      {tags.length < MAX_TAGS && (edited === null ? field(null) : (
        <button type="button" className="cp-tag" data-empty="true" title={words.addTag} onClick={() => setEdited(null)}>{tags.length ? <PlusIcon /> : <TagIcon />}{tags.length ? words.tagShort : words.addTag}</button>
      ))}
    </>
  );
}
