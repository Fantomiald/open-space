import { type ComponentProps, type DragEvent, type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { addSection, moveSection, NO_SECTIONS, placeSession, removeSection, renameSection, type ListSections } from '../../shared/list-sections.ts';
import { t } from '../i18n/index.ts';
import { TOUCH, useMedia } from '../lib/media.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { filedGroups, stepSection, type FiledGroup } from '../state/automation-sections.ts';
import { useSessions } from '../state/sessions.ts';
import { askSure } from '../state/sure.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { ChevronDownIcon, ChevronUpIcon, CloseIcon, InboxIcon, NewFolderIcon, PencilIcon, PlusIcon, RemoveIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { NameField } from './NameField.tsx';
import { newSectionId } from './SessionMenu.tsx';
import { useCanSet } from './useCan.ts';

interface Carried { kind: 'item' | 'section'; id: string }
/** nothing to draw: one clear point */
const NO_IMAGE = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';
type Items = readonly { id: string }[];

/** The sections of the Pipelines and Automations pages, with `items`, what the page shows. Each `page` keeps which are folded there. */
export function useFiling<T extends { id: string; name: string }>(page: 'automations' | 'pipelines' | 'agents', items: readonly T[]) {
  const sections = useSessions((s) => s.preferences.automationSections ?? NO_SECTIONS);
  const teams: Items = useSessions((s) => s.teams.teams), triggers: Items = useSessions((s) => s.triggers.triggers), agents: Items = useSessions((s) => s.agents);
  const edits = useCanSet('automationSections');
  const [naming, setNaming] = useState<string | null>(null);
  const known = useMemo(() => new Set([...teams, ...triggers, ...agents].map((each) => each.id)), [teams, triggers, agents]);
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
      ...sections.sections.map((section) => ({ id: section.id, label: section.name, checked: placeOf(id) === section.id, run: () => file(id, section.id) })),
      { id: 'new', label: t.session.list.newSection, icon: <PlusIcon />, apart: true, run: () => addNew(id) },
    ],
  }, ...(placeOf(id) === null ? [] : [{ label: t.automata.sections.takeOut, icon: <CloseIcon />, run: () => file(id, null) }])] : []);
  return { foldedKey: `${page}Folded`, sections, groups, apart, edits, naming, setNaming, save, file, addNew, placeOf, menuOf };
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

type Filing<T extends { id: string; name: string }> = ReturnType<typeof useFiling<T>>;

/** The button that makes an empty section, beside what chooses what a page shows. */
export function NewSectionButton({ filing }: { filing: { edits: boolean; addNew: () => void } }) {
  const label = t.session.list.newSection;
  return filing.edits && <button type="button" className="cp-icon-button" aria-label={label} title={label} onClick={() => filing.addNew()}><NewFolderIcon /></button>;
}

/** The band over a group: what folds it, its icon, its name, how many it holds, and at its right what is said of them (`end`). */
export function GroupBand({ icon, name, count, closed, end, ...button }: { icon: ReactNode; name: string; count: number; closed?: boolean; end?: ReactNode } & Omit<ComponentProps<'button'>, 'name'>) {
  const inside = <>{closed !== undefined && <ChevronDownIcon />}{icon}<span className="cp-filed__name">{name}</span><span className="cp-filed__count">{count}</span>{end}</>;
  return closed === undefined ? <span className="cp-filed__fold">{inside}</span> : <button type="button" className="cp-filed__fold" aria-expanded={!closed} {...button}>{inside}</button>;
}

/** What follows the pointer: the picture and the name of what it carries. The browser's own is see-through, and as wide as the row. */
function Held({ name, children }: { name: string; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const follow = (event: globalThis.DragEvent) => {
      box.current?.style.setProperty('--held-x', `${event.clientX + 12}px`);
      box.current?.style.setProperty('--held-y', `${event.clientY + 12}px`);
    };
    document.addEventListener('dragover', follow);
    return () => document.removeEventListener('dragover', follow);
  }, []);
  return createPortal(<div ref={box} className="cp-filed__held" aria-hidden="true">{children}<span>{name}</span></div>, document.querySelector('.cp-app') ?? document.body);
}

/**
 * What a page shows: first what is in no section, without a band, then the sections of the user, in their order. Rows are in
 * one block, cards side by side (`role` 'group'). While something of a section is carried, the top says it can go back there. `name`: of what is in no section; `end`: at the right of a band, by what it holds; `loose`: what is
 * in no section, when the page has groups of its own for it and there is no section. The app has the same (native/app/src/screens/shared/filed.rs).
 */
export function FiledSections<T extends { id: string; name: string }>({ filing, name, role, face, end, loose, children }: {
  filing: Filing<T>; name: string; role: 'list' | 'group'; /** its picture, in what follows the pointer */ face: (item: T) => ReactNode; end?: (items: T[]) => ReactNode; loose?: (items: T[], row: (item: T) => ReactNode) => ReactNode; children: (item: T) => ReactNode;
}) {
  const { foldedKey, sections, groups, apart, edits, naming, setNaming, save, file, placeOf } = filing;
  const [folded, setFolded] = useState(() => readPreference<string[]>(foldedKey, []));
  const [carried, setCarried] = useState<Carried | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const { menu, close, triggers } = useContextMenu<string>();
  const touch = useMedia(TOUCH);
  const draggable = edits && !touch && sections.sections.length > 0;
  const words = t.session.list;
  const [nothing] = useState(() => { const image = new Image(); image.src = NO_IMAGE; return image; });
  const held = carried && (carried.kind === 'item' ? groups.flatMap((each) => each.items).find((item) => item.id === carried.id) : sections.sections.find((section) => section.id === carried.id));
  const fold = (id: string) => {
    const next = folded.includes(id) ? folded.filter((each) => each !== id) : [...folded, id];
    writePreference(foldedKey, next);
    setFolded(next);
  };
  const endCarry = () => { setCarried(null); setOver(null); };
  const carry = (kind: Carried['kind'], id: string) => (event: DragEvent<HTMLElement>) => {
    event.stopPropagation();
    event.dataTransfer.effectAllowed = 'move';
    event.dataTransfer.setData('text/plain', id);
    event.dataTransfer.setDragImage(nothing, 0, 0);
    // a list that moves under the pointer as a drag starts ends it in Chrome
    setTimeout(() => setCarried({ kind, id }));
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
  const cards = role === 'group';
  const leaves = carried?.kind === 'item' && placeOf(carried.id) !== null;
  const shown = groups.flatMap(({ section }) => (section ? [section.id] : []));
  const target = sections.sections.find((section) => section.id === menu?.target);
  const step = (id: string, by: 1 | -1) => () => save(stepSection(sections, shown, id, by));
  const row = (item: T) => <div key={item.id} className="cp-filed__item" draggable={draggable} data-carried={carried?.id === item.id || undefined} onDragStart={draggable ? carry('item', item.id) : undefined} onDragEnd={draggable ? endCarry : undefined}>{children(item)}</div>;
  const group = (each: FiledGroup<T>) => {
    const { section, items } = each;
    const closed = section !== null && folded.includes(section.id);
    const id = `filed-${section?.id ?? 'none'}`;
    const named = section !== null && naming === section.id;
    const drop = carried && over === (section?.id ?? '') ? carried.kind : undefined;
    if (!section) {
      // biome-ignore lint/a11y/useAriaPropsSupportedByRole: both roles it is given have a name
      const list = loose && !shown.length ? loose(items, row) : <div className="cp-filed__items" role={role} aria-label={name}>{items.map(row)}</div>;
      return <section key={id} className="cp-filed" data-out={leaves || undefined} data-drop={drop} {...dropTarget(each)}>{items.length ? list : <p className="cp-filed__out">{t.automata.sections.takeOut}</p>}</section>;
    }
    return (
      <section key={id} className="cp-filed" data-drop={drop} {...dropTarget(each)}>
        {named && <h3 className="cp-filed__title"><NameField name={section.name} label={words.sectionName} onDone={(next) => { save(renameSection(sections, section.id, next)); setNaming(null); }} onCancel={() => setNaming(null)} /></h3>}
        {!named && (
          <h3 className="cp-filed__title" draggable={draggable} data-carried={carried?.id === section.id || undefined} onDragStart={carry('section', section.id)} onDragEnd={endCarry} {...(edits ? triggers(section.id) : {})}>
            <GroupBand icon={<InboxIcon />} name={section.name} count={items.length} closed={closed} end={end?.(items)} aria-controls={id} title={edits ? words.sectionTitle : words.collapse(section.name)} onClick={() => fold(section.id)} onDoubleClick={edits ? () => setNaming(section.id) : undefined} />
          </h3>
        )}
        {/* biome-ignore lint/a11y/useAriaPropsSupportedByRole: both roles it is given have a name */}
        <div className="cp-filed__items" id={id} role={role} aria-label={section.name} hidden={closed}>
          {items.map(row)}
          {!items.length && <p className="cp-filed__empty">{words.emptySection}</p>}
        </div>
      </section>
    );
  };
  return (
    <div className="cp-filing" data-cards={cards || undefined}>
      {leaves && apart.filter((each) => !each.section).map(group)}
      {groups.map(group)}
      {carried?.kind === 'item' && apart.filter((each) => each.section).map(group)}
      {held && <Held name={held.name}>{carried.kind === 'item' ? face(held as T) : <InboxIcon />}</Held>}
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
    </div>
  );
}
