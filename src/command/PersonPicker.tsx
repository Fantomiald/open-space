import { type KeyboardEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { LibraryAgent } from '../../shared/agents.ts';
import type { Look } from '../../shared/look.ts';
import type { Team } from '../../shared/teams.ts';
import { DEFAULT_LOOK } from '../design/people-palette.ts';
import { t } from '../i18n/index.ts';
import { chibiHead } from '../room/chibi.ts';
import type { Availability } from '../state/availability.ts';
import { CheckIcon, ChevronDownIcon, PersonIcon, PipelineIcon, SearchIcon } from './Icons.tsx';
import { useMenuUnder } from './FolderMenu.tsx';
import { useDismiss } from './useDismiss.ts';

export type Who = { kind: 'auto' } | { kind: 'person'; name: string } | { kind: 'agent'; id: string } | { kind: 'pipeline'; id: string };

export const AUTO: Who = { kind: 'auto' };

interface Head { key: string; look: Look }

interface Option { key: string; who: Who; label: string; hint: string; heads: Head[]; disabled?: boolean; present?: boolean }

export function WhoPicker({ people, agents, teams, chosen, onChoose }: { people: readonly Availability[]; agents: readonly LibraryAgent[]; teams: readonly Team[]; chosen: Who; onChoose: (who: Who) => void }) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => { setOpen(false); setQuery(''); setActive(0); }, []);
  useDismiss(open, box, close);
  useMenuUnder(open, box, menu);
  const words = t.composer.personPicker;
  const wanted = query.trim().toLowerCase();

  const groups = useMemo(() => {
    const matches = (option: Option) => !wanted || `${option.label} ${option.hint}`.toLowerCase().includes(wanted);
    const pipelines: Option[] = teams.map((team) => ({ key: `pipeline-${team.id}`, who: { kind: 'pipeline', id: team.id }, label: team.name, hint: words.agentCount(team.members.length), heads: [] }));
    const agentOptions: Option[] = agents.map((agent) => ({ key: `agent-${agent.id}`, who: { kind: 'agent', id: agent.id }, label: agent.name, hint: agent.role, heads: [{ key: agent.id, look: agent.look }] }));
    const persons: Option[] = people.map(({ member, place }) => ({
      key: `person-${member.name}`, who: { kind: 'person', name: member.name }, label: member.name, heads: [{ key: member.name, look: member.look ?? DEFAULT_LOOK }], disabled: place !== 'free', present: place === 'desk',
      hint: place !== 'free' ? words.places[place] : member.jobs?.length ? member.jobs.map((job) => t.settings.jobs[job]).join(', ') : '',
    }));
    const auto: Option = { key: 'auto', who: AUTO, label: words.auto, hint: words.autoHint, heads: [] };
    return [
      { title: '', hint: '', options: [auto].filter(matches) },
      { title: words.pipelines, hint: words.pipelinesHint, options: pipelines.filter(matches) },
      { title: words.agents, hint: '', options: agentOptions.filter(matches) },
      { title: words.people, hint: '', options: persons.filter(matches) },
    ].filter((group) => group.options.length);
  }, [wanted, teams, agents, people, words]);
  const flat = groups.flatMap((group) => group.options).filter((option) => !option.disabled);
  useEffect(() => { setActive(0); }, [wanted]);
  useEffect(() => { if (open) document.getElementById(`who-${flat[active]?.key}`)?.scrollIntoView({ block: 'nearest' }); }, [active, open, flat]);

  const pick = (option: Option | undefined) => { if (option && !option.disabled) { onChoose(option.who); close(); } };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const step = event.key === 'ArrowDown' ? 1 : -1;
      setActive((current) => (current + step + flat.length) % Math.max(flat.length, 1));
    } else if (event.key === 'Enter') {
      event.preventDefault();
      pick(flat[active]);
    }
  };
  const same = (a: Who, b: Who) => JSON.stringify(a) === JSON.stringify(b);

  const team = chosen.kind === 'pipeline' ? teams.find((each) => each.id === chosen.id) : undefined;
  const agent = chosen.kind === 'agent' ? agents.find((each) => each.id === chosen.id) : undefined;
  const person = chosen.kind === 'person' ? people.find((each) => each.member.name === chosen.name)?.member : undefined;
  const label = team ? words.pipeline(team.name) : agent ? agent.name : person ? person.name : words.auto;
  const face = agent?.look ?? (person ? person.look ?? DEFAULT_LOOK : null);
  return (
    <div className="cp-pick" ref={box}>
      <button
        type="button" className="cp-pick__trigger" data-pipeline={team ? true : undefined} aria-expanded={open} aria-haspopup="listbox"
        aria-label={words.triggerLabel(team ? team.name : agent ? agent.name : person ? person.name : words.autoLower)} title={chosen.kind === 'auto' ? words.autoTitle : label} onClick={() => (open ? close() : setOpen(true))}
      >
        {team ? <PipelineIcon /> : face ? <img src={chibiHead(face)} alt="" /> : <PersonIcon />}
        <span className="cp-pick__label">{label}</span><ChevronDownIcon />
      </button>
      {open && (
        <div ref={menu} className="cp-pick__menu cp-pick__menu--who" popover="manual">
          <label className="cp-pick__search">
            <SearchIcon />
            <input
              type="search" value={query} autoFocus autoComplete="off" spellCheck={false} placeholder={words.search} aria-label={words.search}
              role="combobox" aria-expanded aria-controls="who-menu" aria-activedescendant={flat[active] ? `who-${flat[active].key}` : undefined}
              onChange={(e) => setQuery(e.target.value)} onKeyDown={onKeyDown}
            />
          </label>
          <div className="cp-pick__list" id="who-menu" role="listbox" aria-label={words.label}>
            {groups.map((group) => (
              <div key={group.title || 'auto'} className="cp-pick__group" role="group" aria-label={group.title || undefined}>
                {group.title && <p className="cp-pick__heading">{group.title}{group.hint && <span>{group.hint}</span>}</p>}
                {group.options.map((option) => (
                  <div
                    key={option.key} id={`who-${option.key}`} role="option" aria-selected={same(option.who, chosen)} aria-disabled={option.disabled || undefined}
                    data-active={flat[active]?.key === option.key || undefined} className="cp-pick__option"
                    onPointerDown={(e) => e.preventDefault()} onClick={() => pick(option)} onPointerEnter={() => { const at = flat.indexOf(option); if (at >= 0) setActive(at); }}
                  >
                    {option.who.kind === 'auto' ? <PersonIcon /> : option.who.kind === 'pipeline' ? <PipelineIcon /> : <img className="cp-pick__face" src={chibiHead(option.heads[0]?.look ?? DEFAULT_LOOK)} alt="" />}
                    <span className="cp-pick__name">
                      {option.label}
                    </span>
                    <span className="cp-pick__hint">{option.hint}{option.present && <span className="cp-pick__present" aria-hidden="true" />}</span>
                    {same(option.who, chosen) && <CheckIcon />}
                  </div>
                ))}
              </div>
            ))}
            {!groups.length && <p className="cp-pick__empty">{words.none}</p>}
          </div>
        </div>
      )}
    </div>
  );
}
