import { useMemo, useState, type DragEvent, type ReactNode } from 'react';
import { addSection, moveSection, NO_SECTIONS, placeSession, removeSection, renameSection, type ListSections } from '../../shared/list-sections.ts';
import { t } from '../i18n/index.ts';
import { TOUCH, useMedia } from '../lib/media.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { filedGroups, stepSection, type FiledGroup } from '../state/automation-sections.ts';
import { useSessions } from '../state/sessions.ts';
import { askSure } from '../state/sure.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { ChevronDownIcon, ChevronUpIcon, InboxIcon, NewFolderIcon, PencilIcon, PlusIcon, RemoveIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { NameField } from './NameField.tsx';
import { newSectionId } from './SessionMenu.tsx';
import { useCanSet } from './useCan.ts';

interface Carried { kind: 'item' | 'section'; id: string }
type Items = readonly { id: string }[];

/** The sections of the Pipelines and Automations pages, with `items`, what the page shows. */
export function useFiling<T extends { id: string }>(items: readonly T[]) {
  const sections = useSessions((s) => s.preferences.automationSections ?? NO_SECTIONS);
  const teams: Items = useSessions((s) => s.teams.teams), triggers: Items = useSessions((s) => s.triggers.triggers);
  const edits = useCanSet('automationSections');
  const [naming, setNaming] = useState<string | null>(null);
  const known = useMemo(() => new Set([...teams, ...triggers].map((each) => each.id)), [teams, triggers]);
  const { groups, apart } = useMemo(() => filedGroups(items, sections, known), [items, sections, known]);
  const save = (next: ListSections) => { if (next !== sections) useSessions.getState().setPreferences({ automationSections: next }); };
  const file = (id: string, section: string | null) => save(placeSession(sections, id, section));
  /** Makes a section, with `id` in it, and asks for its name. */
  const addNew = (id?: string) => {
    const section = newSectionId();
    const next = addSection(sections, section, t.session.list.newSection);
    if (next === sections) return;
    save(id === undefined ? next : placeSession(next, id, section));
    setNaming(section);
  };
  const placeOf = (id: string) => sections.sections.find((section) => section.id === sections.placed[id])?.id ?? null;
  /** The rows of an item's menu that file it. */
  const menuOf = (id: string): MenuItem[] => (edits ? [{
    label: t.session.detail.fileIn, icon: <InboxIcon />, inside: [
      { id: 'none', label: t.automata.sections.unsorted, checked: placeOf(id) === null, run: () => file(id, null) },
      ...sections.sections.map((section) => ({ id: section.id, label: section.name, checked: placeOf(id) === section.id, run: () => file(id, section.id) })),
      { id: 'new', label: t.session.list.newSection, icon: <PlusIcon />, apart: true, run: () => addNew(id) },
    ],
  }] : []);
  return { sections, groups, apart, edits, naming, setNaming, save, file, addNew, menuOf };
}

/** The menu of the list itself, where there is no row: what its element takes, and the menu when it is open. */
export function useSectionMenu(filing: { edits: boolean; addNew: () => void }, label: string) {
  const { menu, close, triggers } = useContextMenu<null>();
  const node = menu && (
    <ContextMenu key={menu.id} menu={menu} label={label} onClose={close}>
      <MenuItems close={close} items={[{ label: t.session.list.newSection, icon: <NewFolderIcon />, run: () => filing.addNew() }]} />
    </ContextMenu>
  );
  return { area: filing.edits ? triggers(null) : {}, node };
}

type Filing<T extends { id: string }> = ReturnType<typeof useFiling<T>>;

/** The rows of a page under the titles of their sections; as they are when there is none. `name`: of the rows in no section. */
export function FiledSections<T extends { id: string }>({ filing, name, role, children }: { filing: Filing<T>; name: string; role: 'list' | 'group'; children: (item: T) => ReactNode }) {
  const { sections, groups, apart, edits, naming, setNaming, save, file } = filing;
  const [folded, setFolded] = useState(() => readPreference<string[]>('automationsFolded', []));
  const [carried, setCarried] = useState<Carried | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const { menu, close, triggers } = useContextMenu<string>();
  const touch = useMedia(TOUCH);
  const draggable = edits && !touch && sections.sections.length > 0;
  const words = t.session.list;
  const fold = (id: string) => {
    const next = folded.includes(id) ? folded.filter((each) => each !== id) : [...folded, id];
    writePreference('automationsFolded', next);
    setFolded(next);
  };
  const endCarry = () => { setCarried(null); setOver(null); };
  const carry = (kind: Carried['kind'], id: string) => (event: DragEvent<HTMLElement>) => {
    event.stopPropagation();
    event.dataTransfer.effectAllowed = 'move';
    event.dataTransfer.setData('text/plain', id);
    setCarried({ kind, id });
  };
  const dropTarget = ({ section }: FiledGroup<T>) => {
    const key = section?.id ?? '';
    const accepts = carried !== null && (carried.kind === 'item' || section !== null);
    return {
      onDragOver: (event: DragEvent<HTMLElement>) => {
        if (!accepts) return;
        event.preventDefault();
        if (over !== key) setOver(key);
      },
      onDragLeave: (event: DragEvent<HTMLElement>) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null) && over === key) setOver(null);
      },
      onDrop: (event: DragEvent<HTMLElement>) => {
        if (!carried || !accepts) return;
        event.preventDefault();
        if (carried.kind === 'item') file(carried.id, section?.id ?? null);
        else save(moveSection(sections, carried.id, section?.id ?? null));
        endCarry();
      },
    };
  };
  const shown = groups.flatMap(({ section }) => (section ? [section.id] : []));
  const target = sections.sections.find((section) => section.id === menu?.target);
  const step = (id: string, by: 1 | -1) => () => save(stepSection(sections, shown, id, by));
  const group = (each: FiledGroup<T>) => {
    const { section, items } = each;
    const closed = section !== null && folded.includes(section.id);
    const id = `filed-${section?.id ?? 'none'}`;
    const label = section?.name ?? t.automata.sections.unsorted;
    const bare = section === null && items.length > 0;
    const named = section !== null && naming === section.id;
    return (
      <section key={id} className="cp-filed" data-drop={carried && over === (section?.id ?? '') ? carried.kind : undefined} {...dropTarget(each)}>
        {section && named && <h3 className="cp-filed__title"><NameField name={section.name} label={words.sectionName} onDone={(next) => { save(renameSection(sections, section.id, next)); setNaming(null); }} onCancel={() => setNaming(null)} /></h3>}
        {section && !named && (
          <h3 className="cp-filed__title" draggable={draggable} data-carried={carried?.id === section.id || undefined} onDragStart={carry('section', section.id)} onDragEnd={endCarry} {...(edits ? triggers(section.id) : {})}>
            <button type="button" className="cp-filed__fold" aria-expanded={!closed} aria-controls={id} title={edits ? words.sectionTitle : words.collapse(section.name)} onClick={() => fold(section.id)} onDoubleClick={edits ? () => setNaming(section.id) : undefined}>
              <ChevronDownIcon /><span className="cp-filed__name">{section.name}</span><span className="cp-filed__count">{items.length}</span>
            </button>
          </h3>
        )}
        {!section && !bare && <h3 className="cp-filed__title"><span className="cp-filed__fold">{label}</span></h3>}
        {/* biome-ignore lint/a11y/useAriaPropsSupportedByRole: both roles it is given have a name */}
        <div className="cp-filed__items" id={id} role={role} aria-label={bare ? name : label} hidden={closed}>
          {items.map((item) => (
            <div key={item.id} className="cp-filed__item" draggable={draggable} data-carried={carried?.id === item.id || undefined} onDragStart={draggable ? carry('item', item.id) : undefined} onDragEnd={draggable ? endCarry : undefined}>{children(item)}</div>
          ))}
          {!items.length && <p className="cp-filed__empty">{words.emptySection}</p>}
        </div>
      </section>
    );
  };
  return (
    <>
      {groups.map(group)}
      {carried?.kind === 'item' && apart.map(group)}
      {menu && target && (
        <ContextMenu key={menu.id} menu={menu} label={target.name} onClose={close}>
          <MenuItems close={close} items={[
            { label: words.renameSection, icon: <PencilIcon />, run: () => setNaming(target.id) },
            ...(shown.length > 1 ? [
              { label: words.sectionUp, icon: <ChevronUpIcon />, disabled: shown[0] === target.id, run: step(target.id, -1) },
              { label: words.sectionDown, icon: <ChevronDownIcon />, disabled: shown.at(-1) === target.id, run: step(target.id, 1) },
            ] : []),
            { label: words.removeSection, title: t.automata.sections.removeTitle, icon: <RemoveIcon />, danger: true, run: () => askSure({ title: t.common.sure.delete(target.name), said: t.automata.sections.removeTitle, yes: t.common.sure.deleteYes, act: () => save(removeSection(sections, target.id)) }) },
          ]} />
        </ContextMenu>
      )}
    </>
  );
}
