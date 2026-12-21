import { useRef, useState } from 'react';
import { foldTag, MAX_SAVED_TAGS, MAX_TAG, MAX_TAG_HINT, usualTags, type SavedTag } from '../../shared/tags.ts';
import { tagHue } from '../design/tag-colors.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { ChevronUpIcon, CloseIcon, PlusIcon, SparklesIcon } from './Icons.tsx';

const USUAL_MIN = 2;
const USUAL_MAX = 8;

export function SavedTags({ value, onChange }: { value: readonly SavedTag[]; onChange: (tags: SavedTag[]) => void }) {
  const words = t.settings.prefs.rows.savedTags;
  const sessions = useSessions((s) => s.sessions);
  const tagLists = Object.values(sessions).map((session) => session.tags);
  const [noUsual, setNoUsual] = useState(false);
  const named = useRef('');
  const count = (name: string) => tagLists.filter((tags) => tags?.some((tag) => foldTag(tag) === foldTag(name))).length;
  const full = value.length >= MAX_SAVED_TAGS;

  const update = (index: number, changes: Partial<SavedTag>) => onChange(value.map((tag, at) => (at === index ? { ...tag, ...changes } : tag)));
  const move = (index: number) => {
    const next = [...value];
    [next[index - 1], next[index]] = [next[index], next[index - 1]];
    onChange(next);
  };
  const addUsual = () => {
    const found = usualTags(tagLists, value).filter((tag) => tag.count >= USUAL_MIN).slice(0, Math.min(USUAL_MAX, MAX_SAVED_TAGS - value.length));
    setNoUsual(!found.length);
    if (found.length) onChange([...value, ...found.map((tag) => ({ name: tag.name, hint: '' }))]);
  };

  return (
    <div className="cp-saved-tags">
      {value.length > 0 && (
        <div className="cp-saved-tags__grid">
          <div className="cp-saved-tags__head">
            <span>{words.name}</span><span>{words.when}</span><span className="cp-saved-tags__count">{words.count}</span><span />
          </div>
          {value.map((tag, index) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: a row is its place, its name changes as it is typed
            <div key={index} className="cp-saved-tags__row">
              <span className="cp-saved-tags__name">
                <i className="cp-tag-dot" data-hue={tagHue(tag.name)} aria-hidden="true" />
                <input aria-label={words.name} value={tag.name} maxLength={MAX_TAG} placeholder={words.newName} autoFocus={!tag.name} spellCheck={false} onChange={(e) => update(index, { name: e.target.value })}
                  onFocus={() => { named.current = tag.name.trim(); }}
                  onBlur={(e) => { const name = e.target.value.trim(); if (named.current && name && name !== named.current) useSessions.getState().send({ t: 'renameTag', from: named.current, to: name }); }} />
              </span>
              <input aria-label={words.when} value={tag.hint} maxLength={MAX_TAG_HINT} placeholder={words.whenPlaceholder} onChange={(e) => update(index, { hint: e.target.value })} />
              <span className="cp-saved-tags__count">{tag.name.trim() ? count(tag.name) : ''}</span>
              <span className="cp-saved-tags__actions">
                {index > 0 && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.up(tag.name)} title={words.up(tag.name)} onClick={() => move(index)}><ChevronUpIcon /></button>}
                <button type="button" className="cp-icon-button" data-size="small" aria-label={words.remove(tag.name)} title={words.remove(tag.name)} onClick={() => onChange(value.filter((_, at) => at !== index))}><CloseIcon /></button>
              </span>
            </div>
          ))}
        </div>
      )}
      <div className="cp-saved-tags__buttons">
        <button type="button" className="cp-button" disabled={full} title={full ? words.full : undefined} onClick={() => onChange([...value, { name: '', hint: '' }])}><PlusIcon />{words.add}</button>
        <button type="button" className="cp-button" disabled={full} onClick={addUsual}><SparklesIcon />{words.usual}</button>
        {noUsual && <span className="cp-saved-tags__none">{words.usualNone}</span>}
      </div>
    </div>
  );
}
