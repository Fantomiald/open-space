import { useCallback, useRef, useState } from 'react';
import { foldTag, MAX_SAVED_TAGS, MAX_TAG, MAX_TAG_HINT, TAG_HUES, usualTags, type SavedTag } from '../../shared/tags.ts';
import { tagHue } from '../design/tag-colors.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { CreateButton, GroupAction } from './Group.tsx';
import { ChevronUpIcon, SparklesIcon, TagIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { SureButton } from './Sure.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

const USUAL_MIN = 2;
const USUAL_MAX = 8;

export function SavedTags({ value, colored, onChange }: { value: readonly SavedTag[]; colored: boolean; onChange: (tags: SavedTag[]) => void }) {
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
  const drop = (index: number) => onChange(value.filter((_, at) => at !== index));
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
                {colored && <HuePicker tag={tag} onChange={(hue) => update(index, { hue })} />}
                <input aria-label={words.name} value={tag.name} maxLength={MAX_TAG} placeholder={words.newName} autoFocus={!tag.name} spellCheck={false} onChange={(e) => update(index, { name: e.target.value })}
                  onFocus={() => { named.current = tag.name.trim(); }}
                  onBlur={(e) => { const name = e.target.value.trim(); if (named.current && name && name !== named.current) useSessions.getState().send({ t: 'renameTag', from: named.current, to: name }); }} />
              </span>
              <input aria-label={words.when} value={tag.hint} maxLength={MAX_TAG_HINT} placeholder={words.whenPlaceholder} onChange={(e) => update(index, { hint: e.target.value })} />
              <span className="cp-saved-tags__count">{tag.name.trim() ? count(tag.name) : ''}</span>
              <span className="cp-saved-tags__actions">
                {index > 0 && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.up(tag.name)} title={words.up(tag.name)} onClick={() => move(index)}><ChevronUpIcon /></button>}
                <SureButton bare small label={words.remove(tag.name)} now={!tag.name.trim()} ask={{ title: t.common.sure.delete(tag.name), said: t.common.sure.tag, yes: t.common.sure.deleteYes, act: () => drop(index) }} />
              </span>
            </div>
          ))}
        </div>
      )}
      {!value.length && <EmptyState icon={<TagIcon />} title={words.none} text={words.noneText} />}
      <GroupAction>
        <button type="button" className="cp-button" data-variant="quiet" disabled={full} onClick={addUsual}><SparklesIcon />{words.usual}</button>
        <CreateButton label={words.add} title={full ? words.full : undefined} disabled={full} onClick={() => onChange([...value, { name: '', hint: '' }])} />
      </GroupAction>
      {noUsual && <span className="cp-saved-tags__none" role="status">{words.usualNone}</span>}
    </div>
  );
}

function HuePicker({ tag, onChange }: { tag: SavedTag; onChange: (hue: number | undefined) => void }) {
  const words = t.settings.prefs.rows.savedTags;
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLSpanElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  useDismiss(open, box, useCallback(() => setOpen(false), []));
  useMenuBelow(open, box, menu, 'start');
  const shown = tag.hue ?? tagHue(tag.name);
  const pick = (hue: number | undefined) => { onChange(hue); setOpen(false); };
  return (
    <span ref={box} className="cp-hue">
      <Tooltip text={words.color}>
        <button type="button" className="cp-hue__button" aria-label={words.colorOf(tag.name)} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}><i className="cp-tag-dot" data-hue={shown} /></button>
      </Tooltip>
      {open && (
        <div ref={menu} className="cp-detail__menu cp-hue__menu" popover="manual" role="menu" aria-label={words.colorOf(tag.name)}>
          {Array.from({ length: TAG_HUES }, (_, hue) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: a colour is its place
            <button key={hue} type="button" className="cp-hue__swatch" role="menuitemradio" aria-checked={shown === hue} aria-label={words.colorNumber(hue + 1)} onClick={() => pick(hue)}><i className="cp-tag-dot" data-hue={hue} /></button>
          ))}
          <button type="button" className="cp-hue__auto" role="menuitemradio" aria-checked={tag.hue === undefined} onClick={() => pick(undefined)}>{words.colorAuto}</button>
        </div>
      )}
    </span>
  );
}
