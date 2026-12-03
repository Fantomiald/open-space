import { useCallback, useRef, useState } from 'react';
import { DEFAULT_LOOK } from '../design/people-palette.ts';
import { t } from '../i18n/index.ts';
import { chibiHead } from '../room/chibi.ts';
import type { Availability } from '../state/availability.ts';
import { ChevronsUpDownIcon, ShuffleIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';
import { usePanelAbove } from './usePanelAbove.ts';

/**
 * Who takes the new session: someone of the crew who is free, or "Auto" (null), the server's choice by the request's
 * job. Closed, it shows only the face; open, everyone with their job, those with a session already greyed out.
 */
export function PersonPicker({ people, chosen, onChoose }: { people: readonly Availability[]; chosen: string | null; onChoose: (name: string | null) => void }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  usePanelAbove(open, box, panel);
  const current = people.find((person) => person.member.name === chosen)?.member;
  const pick = (name: string | null) => { onChoose(name); setOpen(false); };
  const words = t.composer.personPicker;

  return (
    <div className="cp-person" ref={box}>
      <button
        type="button" className="cp-person__trigger" aria-expanded={open} aria-controls="person-picker"
        aria-label={words.triggerLabel(current ? current.name : words.autoLower)} title={current ? current.name : words.autoTitle} onClick={() => setOpen(!open)}
      >
        {current ? <img src={chibiHead(current.look ?? DEFAULT_LOOK)} alt="" /> : <ShuffleIcon />}
        <ChevronsUpDownIcon />
      </button>
      {open && (
        <div ref={panel} className="cp-person__panel cp-popup" popover="manual" id="person-picker" role="radiogroup" aria-label={words.label}>
          {people.map(({ member, place }) => (
            <button
              key={member.name} type="button" role="radio" aria-checked={chosen === member.name} disabled={place !== 'free'}
              className="cp-person__option" onClick={() => pick(member.name)}
            >
              <img src={chibiHead(member.look ?? DEFAULT_LOOK)} alt="" />
              <span className="cp-person__name">{member.name}{place !== 'free' && <small> ({words.places[place]})</small>}</span>
              {member.jobs?.length ? <span className="cp-person__jobs">{member.jobs.map((job) => t.settings.jobs[job]).join(', ')}</span> : null}
            </button>
          ))}
          <button type="button" role="radio" aria-checked={chosen === null} className="cp-person__option" onClick={() => pick(null)}>
            <ShuffleIcon />
            <span className="cp-person__name">{words.auto}</span>
            <span className="cp-person__jobs">{words.autoHint}</span>
          </button>
        </div>
      )}
    </div>
  );
}
