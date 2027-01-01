import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type FormEvent, type PointerEvent as ReactPointerEvent } from 'react';
import { DASHBOARD_COLUMNS, DASHBOARD_ROW, hasNews, MAX_DASHBOARD_NAME, MAX_DASHBOARDS, unreadMods, type Dashboard, type DashboardTile } from '../../shared/dashboards.ts';
import { installedFrom, type ModInfo } from '../../shared/mods.ts';
import { language, t } from '../i18n/index.ts';
import { formatAgo } from '../lib/format.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { useNow } from '../lib/useNow.ts';
import { addTile, cellsOf, columnWidth, DASHBOARD_GAP, gridHeight, moveTile, removeTile, resizeTile, stacked, tileBox } from '../../shared/dashboard-grid.ts';
import { MOD_HEAD } from '../state/mods.ts';
import { useCan, useCanSet, useIsLimited } from './useCan.ts';
import { useSessions } from '../state/sessions.ts';
import { boxVariables } from './boxes.ts';
import { BackIcon, CloseIcon, DownloadIcon, GripIcon, MaximizeIcon, MinimizeIcon, ModsIcon, PencilIcon, PlusIcon, PopOutIcon, ReadyIcon, RefreshIcon, RemoveIcon, SettingsIcon, StartingIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { ActionMenu } from './ModWindows.tsx';
import { useRailPin } from './RailMods.tsx';
import { Modal } from './Modal.tsx';
import { ModSettingsView } from './ModSettings.tsx';
import { SlidePanel } from './Place.tsx';
import { DashboardsHome, DescribeDashboard } from './DashboardsHome.tsx';
import { NEW_DASHBOARD } from '../state/team-writer.ts';
import { useModPage } from './useModPage.tsx';
import { INTERACTIVE } from './useWindowDrag.ts';
import { Fibre } from './Fibre.tsx';
import { ModLogo, ModMark, originOf } from './ModLogo.tsx';
import { ModPicture } from './ModPicture.tsx';
import { Group } from './Group.tsx';
import { Tile } from './Tiles.tsx';

/** under this width the grid becomes one column, tiles one under the other, not moved by hand */
const NARROW = 640;
/** how far a press on a title goes before it carries the tile */
const CARRY_AFTER = 4;
/** a tile carried this close to the top or bottom of the dashboards scrolls them, at most this many pixels a frame */
const SCROLL_EDGE = 64;
const SCROLL_SPEED = 18;
/** rows left free under the lowest tile while one is carried, to drop it there */
const SPARE_ROWS = 6;
const NO_DASHBOARDS: Dashboard[] = [];

/** A tile being carried (`resize`: by its corner): where the press started, the tile then, and the layout it gives now. */
interface Carry { mod: string; resize: boolean; x: number; y: number; scroll: number; start: DashboardTile; started: boolean; dx: number; dy: number; layout: DashboardTile[] }

const newId = () => `d${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

/** The dashboards, or the one open: the one left open is the one found again, from the rail and at the next start. */
export function Dashboards() {
  const words = t.mods.dashboards;
  const saved = useSessions((s) => s.preferences.dashboards ?? NO_DASHBOARDS);
  const setPreferences = useSessions((s) => s.setPreferences);
  // a linked phone shows the dashboards as they are: making and arranging them is the computer's (server/src/devices/linked/device_scope.rs)
  const edits = useCanSet('dashboards');
  const describes = useCan('create') && edits;
  // what was just changed here, shown until the server sends the settings back with it
  const [pending, setPending] = useState<Dashboard[] | null>(null);
  // the server's copy arrived: it is the one shown again
  useEffect(() => setPending(null), [saved]);
  const dashboards = pending ?? saved;
  const [chosen, setChosen] = useState(() => readPreference<string>('dashboard', ''));
  const shown = dashboards.find((each) => each.id === chosen);
  const [arranging, setArranging] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [removing, setRemoving] = useState<string | null>(null);
  const [full, setFull] = useState(false);
  const mods = useSessions((s) => s.mods);
  const madeHere = useSessions((s) => s.madeHere);
  const unread = unreadMods(mods);
  const settingsOf = useSessions((s) => s.mods?.find((mod) => mod.id === s.modSettings));
  const { openModSettings, placedHere } = useSessions.getState();

  const save = (next: Dashboard[]) => { setPending(next); setPreferences({ dashboards: next }); };
  const choose = (id: string) => { setChosen(id); writePreference('dashboard', id); setRenaming(false); setArranging(false); };
  const change = (tiles: DashboardTile[]) => { if (shown) save(dashboards.map((each) => (each.id === shown.id ? { ...each, tiles } : each))); };
  const create = (name?: string, tiles: DashboardTile[] = []) => {
    const id = newId();
    save([...dashboards, { id, name: name ?? words.newName(dashboards.length + 1), tiles }]);
    choose(id);
    if (name === undefined) { setArranging(true); setRenaming(true); }
  };
  const rename = (name: string) => {
    setRenaming(false);
    if (shown && name.trim() && name.trim() !== shown.name) save(dashboards.map((each) => (each.id === shown.id ? { ...each, name: name.trim() } : each)));
  };
  const renameFrom = (id: string) => { if (!edits) return; choose(id); setArranging(true); setRenaming(true); };
  const leave = () => { setFull(false); choose(''); openModSettings(null); };
  const remove = (id: string) => {
    setRemoving(null);
    if (shown?.id === id) leave();
    save(dashboards.filter((each) => each.id !== id));
  };
  // what an agent was asked to make here is opened once it is there
  const made = useSessions((s) => s.teamWriters[NEW_DASHBOARD]?.made);
  const opened = useRef(made);
  // biome-ignore lint/correctness/useExhaustiveDependencies: opened once
  useEffect(() => { if (made && made !== opened.current && !shown) choose(made); opened.current = made; }, [made]);
  const tiles = shown?.tiles ?? [];
  const placed = mods ? tiles.filter((tile) => mods.some((mod) => mod.id === tile.mod)) : tiles;
  const installed = madeHere ? mods?.find((mod) => mod.id === madeHere) : undefined;
  // biome-ignore lint/correctness/useExhaustiveDependencies: placed once, when the new mod shows up
  useEffect(() => {
    if (!installed) return;
    placedHere();
    if (shown && !placed.some((tile) => tile.mod === installed.id)) change(addTile(placed, installed.id, ...cellsFor(installed)));
  }, [installed]);
  useEffect(() => {
    if (!full) return;
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape' && !event.defaultPrevented && !document.querySelector('dialog[open], [popover]:popover-open, .cp-slide')) { event.preventDefault(); setFull(false); } };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [full]);
  const canCreate = edits && dashboards.length < MAX_DASHBOARDS;
  const tabMenu = useContextMenu<string>();
  const removed = dashboards.find((each) => each.id === removing);
  const question = removed && (
    <Modal look="question" title={words.removeQuestion(removed.name || words.firstName)} onClose={() => setRemoving(null)}>
      <p className="cp-muted">{words.removeText}</p>
      <div className="cp-form__actions">
        <button type="button" className="cp-button" onClick={() => setRemoving(null)}>{words.cancel}</button>
        <button type="button" className="cp-button" data-variant="destroy" data-autofocus onClick={() => remove(removed.id)}>{words.remove}</button>
      </div>
    </Modal>
  );
  if (!shown) return <>{question}<DashboardsHome dashboards={dashboards} onOpen={choose} onCreate={create} onRename={renameFrom} onRemove={setRemoving} /></>;
  const tabItems: MenuItem[] = [
    { label: words.rename, icon: <PencilIcon />, run: () => tabMenu.menu && renameFrom(tabMenu.menu.target) },
    ...(canCreate ? [{ label: words.create, icon: <PlusIcon />, run: () => create() }] : []),
    { label: words.remove, icon: <RemoveIcon />, run: () => tabMenu.menu && setRemoving(tabMenu.menu.target), danger: true },
  ];

  return (
    <section className="cp-dashboards" aria-label={words.label} data-full={full || undefined} data-arranging={arranging || undefined}>
      <div className="cp-dashboards__main">
        <header className="cp-dashboards__head">
          <button type="button" className="cp-icon-button" aria-label={words.back} title={words.back} onClick={leave}><BackIcon /></button>
          {renaming ? <NameField name={shown.name} onDone={rename} /> : dashboards.length > 1 ? (
            <div className="cp-segmented cp-dashboards__tabs" role="tablist" aria-label={words.label}>
              {dashboards.map((each) => (
                <button
                  key={each.id} {...(edits ? tabMenu.triggers(each.id) : {})} type="button" role="tab" aria-selected={each.id === shown.id} data-news={hasNews(each, unread) || undefined}
                  title={each.id !== shown.id && hasNews(each, unread) ? words.tabNews(each.name || words.firstName) : undefined}
                  onClick={() => { if (each.id !== shown.id) choose(each.id); }} onDoubleClick={() => renameFrom(each.id)}
                >
                  {each.name || words.firstName}
                </button>
              ))}
            </div>
          ) : (
            <h1 className="cp-dashboards__title" onDoubleClick={() => renameFrom(shown.id)}>{shown.name || words.firstName}</h1>
          )}
          {arranging && !renaming && <button type="button" className="cp-icon-button" aria-label={words.rename} title={words.rename} onClick={() => setRenaming(true)}><PencilIcon /></button>}
          {tabMenu.menu && <ContextMenu key={tabMenu.menu.id} menu={tabMenu.menu} label={words.label} onClose={tabMenu.close}><MenuItems items={tabItems} close={tabMenu.close} /></ContextMenu>}
          <span className="cp-dashboards__spacer" />
          {arranging && <button type="button" className="cp-icon-button" data-variant="danger" aria-label={words.remove} title={words.remove} onClick={() => setRemoving(shown.id)}><RemoveIcon /></button>}
          <button type="button" className="cp-icon-button" aria-pressed={full} aria-label={full ? words.leaveFullScreen : words.fullScreen} title={full ? words.leaveFullScreen : words.fullScreen} onClick={() => setFull(!full)}>{full ? <MinimizeIcon /> : <MaximizeIcon />}</button>
          {edits && <button type="button" className="cp-button" data-variant={arranging ? 'primary' : undefined} onClick={() => { setArranging(!arranging); setRenaming(false); }}>{arranging ? words.done : words.edit}</button>}
        </header>

        <div className="cp-dashboards__scroll">
          <Grid key={shown.id} tiles={tiles} onChange={change} arranging={arranging} selected={settingsOf?.id ?? null} />
          {arranging && placed.length > 0 && <div className="cp-dashboards__add"><AddMod placed={placed} onAdd={change} /></div>}
        </div>
        {describes && arranging && <div className="cp-dashboards__ask"><DescribeDashboard key={shown.id} id={shown.id} words={words.change} /></div>}
      </div>
      {settingsOf && <SlidePanel label={settingsOf.name} onClose={() => openModSettings(null)}><ModSettingsView key={settingsOf.id} mod={settingsOf} onClose={() => openModSettings(null)} /></SlidePanel>}
      {question}
    </section>
  );
}

function cellsFor(mod: ModInfo): [number, number] {
  const column = columnWidth(Math.max(NARROW, document.querySelector('.cp-dashboards__grid')?.clientWidth ?? 1200));
  return [cellsOf(mod.width, column), cellsOf(mod.height + MOD_HEAD, DASHBOARD_ROW)];
}

function useModMenu(mod: ModInfo, onTakeOff?: () => void) {
  const words = t.mods;
  const isOpen = useSessions((s) => s.openMods.includes(mod.id));
  const { openMod, closeMod, deleteMod, openModSettings } = useSessions.getState();
  const configures = useCan('configureMod');
  const removes = useCan('deleteMod');
  const pin = useRailPin(mod.id);
  const [removing, setRemoving] = useState(false);
  const items: MenuItem[] = [
    ...(configures ? [{ label: words.settings, icon: <SettingsIcon />, run: () => openModSettings(mod.id) }] : []),
    isOpen
      ? { label: words.dashboards.closeWindow, icon: <CloseIcon />, run: () => closeMod(mod.id) }
      : { label: words.dashboards.openWindow, icon: <PopOutIcon />, run: () => openMod(mod.id) },
    ...pin,
    ...(onTakeOff ? [{ label: words.dashboards.takeOff, icon: <CloseIcon />, run: onTakeOff }] : []),
    ...(removes ? [{ label: words.dashboards.removeMod, icon: <RemoveIcon />, run: () => setRemoving(true), danger: true }] : []),
  ];
  const confirm = removing && (
    <Modal look="question" title={words.dashboards.removeModQuestion(mod.name)} onClose={() => setRemoving(false)}>
      <p className="cp-muted">{words.dashboards.removeModText}</p>
      <div className="cp-form__actions">
        <button type="button" className="cp-button" onClick={() => setRemoving(false)}>{words.cancel}</button>
        <button type="button" className="cp-button" data-variant="destroy" data-autofocus onClick={() => { setRemoving(false); deleteMod(mod.id); }}>{words.dashboards.removeMod}</button>
      </div>
    </Modal>
  );
  return { items, confirm };
}

function NameField({ name, onDone }: { name: string; onDone: (name: string) => void }) {
  const [value, setValue] = useState(name);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => { field.current?.select(); }, []);
  const submit = (event: FormEvent) => { event.preventDefault(); onDone(value); };
  return (
    <form className="cp-dashboards__rename" onSubmit={submit}>
      <input
        ref={field} value={value} maxLength={MAX_DASHBOARD_NAME} aria-label={t.mods.dashboards.nameLabel} autoComplete="off"
        onChange={(event) => setValue(event.target.value)} onBlur={() => onDone(value)}
        onKeyDown={(event) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); onDone(name); } }}
      />
    </form>
  );
}

/** The button that puts a mod on the dashboard: those not on it yet, then those to install. */
function AddMod({ placed, onAdd }: { placed: readonly DashboardTile[]; onAdd: (tiles: DashboardTile[]) => void }) {
  const words = t.mods.dashboards;
  const mods = useSessions((s) => s.mods);
  const left = (mods ?? []).filter((mod) => !placed.some((tile) => tile.mod === mod.id));
  const installs = useCan('installMod');
  const catalog = useSessions((s) => s.modCatalog);
  const offered = installs ? catalog.filter((entry) => !installedFrom(mods ?? [], entry)) : [];
  const add = (mod: ModInfo) => onAdd(addTile(placed, mod.id, ...cellsFor(mod)));
  return (
    <ActionMenu
      trigger={{ label: words.add, icon: <PlusIcon />, text: words.add }}
      items={[
        ...left.map((mod) => ({ label: mod.name, title: mod.description || undefined, icon: <ModMark mod={mod} />, run: () => add(mod) })),
        ...(mods?.length && !left.length ? [{ label: words.allPlaced, icon: <ReadyIcon />, run: () => {} }] : []),
        ...offered.map((entry, index) => ({ label: t.mods.catalog.installNamed(entry.name[language]), title: entry.description[language] || undefined, icon: <DownloadIcon />, run: () => useSessions.getState().installMod(entry.id, true), apart: index === 0 })),
        { label: words.allMods, icon: <ModsIcon />, run: () => useSessions.getState().openAddons('mods'), apart: true },
      ]}
    />
  );
}

/** What an empty dashboard may take: the mods at hand, then those to install, each put there by a press. */
function FirstMods({ onAdd }: { onAdd: (tiles: DashboardTile[]) => void }) {
  const mods = useSessions((s) => s.mods) ?? [];
  const catalog = useSessions((s) => s.modCatalog);
  const installing = useSessions((s) => s.modsInstalling);
  const installs = useCan('installMod');
  const offered = installs ? catalog.filter((entry) => !installedFrom(mods, entry)) : [];
  const words = t.mods.dashboards;
  const plus = <span className="cp-tile__state"><PlusIcon /></span>;
  return (
    <>
      {mods.length > 0 && (
        <Group title={t.addons.modsTitle} holds="tiles">
          {mods.map((mod) => <Tile key={mod.id} name={mod.name} line={mod.description} label={words.addNamed(mod.name)} logo={<ModLogo official={originOf(mod)} icon={mod.icon} chosen={mod.logo} />} onOpen={() => onAdd(addTile([], mod.id, ...cellsFor(mod)))}>{plus}</Tile>)}
        </Group>
      )}
      {offered.length > 0 && (
        <Group title={t.addons.mods.ready} holds="plain">
          <ul className="cp-cards">
            {offered.map((entry) => (
              <li key={entry.id} className="cp-show">
                <button type="button" className="cp-tile__open" aria-label={t.mods.catalog.installNamed(entry.name[language])} disabled={installing.includes(entry.id)} onClick={() => useSessions.getState().installMod(entry.id, true)} />
                <div className="cp-show__picture"><ModPicture entry={entry} /></div>
                <div className="cp-show__caption"><span className="cp-tile__text"><strong><ModMark mod={{ ...entry, catalog: entry, logo: null }} />{entry.name[language]}</strong><small>{entry.description[language]}</small></span>{installing.includes(entry.id) ? <span className="cp-tile__state"><StartingIcon /></span> : plus}</div>
              </li>
            ))}
          </ul>
        </Group>
      )}
    </>
  );
}

/** The grid of one dashboard: its tiles where they are, the one carried under the pointer and its spot drawn under it. */
function Grid({ tiles, onChange, arranging, selected }: { tiles: DashboardTile[]; onChange: (tiles: DashboardTile[]) => void; arranging: boolean; selected: string | null }) {
  const words = t.mods.dashboards;
  const mods = useSessions((s) => s.mods);
  // a linked phone without full access neither makes mods nor lays them out: it is told where that is done
  const onDevice = useIsLimited();
  const edits = useCanSet('dashboards');
  const grid = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  // the empty grid and the filled one are two elements: the one shown is watched
  const filled = tiles.length > 0;
  useLayoutEffect(() => {
    const element = grid.current;
    if (!element) return;
    const observer = new ResizeObserver(() => setWidth(element.clientWidth));
    observer.observe(element);
    setWidth(element.clientWidth);
    return () => observer.disconnect();
  }, [filled]);
  const [carry, setCarry] = useState<Carry | null>(null);

  // a mod deleted since it was put here is left out of the grid, the others close up
  const known = mods ? tiles.filter((tile) => mods.some((mod) => mod.id === tile.mod)) : tiles;
  const narrow = width > 0 && width < NARROW;
  const layout = narrow ? stacked(known) : carry?.started ? carry.layout : known;
  const column = columnWidth(width);

  const scroller = () => grid.current?.closest<HTMLElement>('.cp-dashboards__scroll') ?? null;
  const press = (mod: string, resize: boolean, event: ReactPointerEvent<HTMLElement>) => {
    if (narrow || event.button !== 0 || (!resize && (event.target as HTMLElement).closest(INTERACTIVE))) return;
    const start = known.find((tile) => tile.mod === mod);
    if (!start) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    pointer.current = { x: event.clientX, y: event.clientY };
    setCarry({ mod, resize, x: event.clientX, y: event.clientY, scroll: scroller()?.scrollTop ?? 0, start, started: resize, dx: 0, dy: 0, layout: known });
  };
  // the pointer's travel since the press, the dashboards' scroll since then counted in
  const follow = (clientX: number, clientY: number) => {
    if (!carry) return;
    const dx = clientX - carry.x, dy = clientY - carry.y + (scroller()?.scrollTop ?? 0) - carry.scroll;
    if (!carry.started && Math.hypot(dx, dy) < CARRY_AFTER) return;
    const { start } = carry;
    const from = tileBox(start, column);
    const layout = carry.resize
      ? resizeTile(known, carry.mod, cellsOf(from.width + dx, column), cellsOf(from.height + dy, DASHBOARD_ROW))
      : moveTile(known, carry.mod, start.x + Math.round(dx / (column + DASHBOARD_GAP)), start.y + Math.round(dy / (DASHBOARD_ROW + DASHBOARD_GAP)));
    setCarry({ ...carry, started: true, dx, dy, layout });
  };
  const pointer = useRef<{ x: number; y: number } | null>(null);
  const latest = useRef(follow);
  latest.current = follow;
  const move = (event: ReactPointerEvent<HTMLElement>) => { pointer.current = { x: event.clientX, y: event.clientY }; follow(event.clientX, event.clientY); };
  // near the top or bottom edge, the dashboards scroll under the carried tile, which keeps up with them
  const carrying = !!carry?.started;
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroller reads a ref
  useEffect(() => {
    if (!carrying) return;
    let frame = requestAnimationFrame(function step() {
      const area = scroller(), at = pointer.current;
      if (area && at) {
        const box = area.getBoundingClientRect();
        const push = at.y > box.bottom - SCROLL_EDGE ? (at.y - (box.bottom - SCROLL_EDGE)) / SCROLL_EDGE : at.y < box.top + SCROLL_EDGE ? -((box.top + SCROLL_EDGE) - at.y) / SCROLL_EDGE : 0;
        const before = area.scrollTop;
        if (push) area.scrollTop += Math.round(Math.max(-1, Math.min(1, push)) * SCROLL_SPEED);
        if (area.scrollTop !== before) latest.current(at.x, at.y);
      }
      frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  }, [carrying]);
  const drop = () => {
    if (carry?.started && carry.layout.some((tile, index) => JSON.stringify(tile) !== JSON.stringify(known[index]))) onChange(carry.layout);
    setCarry(null);
  };

  if (!known.length) {
    return (
      <div className="cp-dashboards__first" ref={grid}>
        <h3>{words.empty}</h3>
        <p>{onDevice ? words.placedFromComputer : words.emptyText}</p>
        {edits && <FirstMods onAdd={onChange} />}
      </div>
    );
  }

  const inOrder = [...known].sort((a, b) => a.y - b.y || a.x - b.x);
  const before = (id: string) => {
    const previous = inOrder[inOrder.findIndex((tile) => tile.mod === id) - 1];
    return previous && (() => onChange(moveTile(known, id, previous.x, previous.y)));
  };
  const carried = carry?.started ? carry : null;
  const spot = carried && layout.find((tile) => tile.mod === carried.mod);
  return (
    <div className="cp-dashboards__grid" ref={grid} data-carrying={!!carried || undefined} data-narrow={narrow || undefined} style={{ '--grid-h': `${gridHeight(layout, carried ? SPARE_ROWS : 0)}px` } as CSSProperties}>
      {spot && <div className="cp-dashboards__spot" style={boxVariables(tileBox(spot, column))} />}
      {/* one order in the page whatever the layout: an iframe moved in the DOM loads again */}
      {[...known].sort((a, b) => a.mod.localeCompare(b.mod)).map((tile) => {
        const mod = mods?.find((each) => each.id === tile.mod);
        if (!mod) return null;
        const at = tileBox(layout.find((each) => each.mod === tile.mod) ?? tile, column);
        // the one carried follows the pointer, from where it was
        const box = carried?.mod === tile.mod ? carriedBox(carried, column) : at;
        return (
          <PlacedMod
            key={tile.mod} mod={mod} box={box} carried={carried?.mod === tile.mod} narrow={narrow} order={layout.findIndex((each) => each.mod === tile.mod)}
            lit={selected === tile.mod} arranging={arranging && !narrow}
            onPress={(resize, event) => press(tile.mod, resize, event)} onFollow={move} onDrop={drop}
            onBefore={before(tile.mod)}
            onTakeOff={edits ? () => onChange(removeTile(known, tile.mod)) : undefined}
          />
        );
      })}
    </div>
  );
}

/** Where the carried tile is drawn: moved by the pointer from where it was, or stretched by it from its corner. */
function carriedBox(carry: Carry, column: number) {
  const from = tileBox(carry.start, column);
  if (!carry.resize) return { ...from, left: from.left + carry.dx, top: from.top + carry.dy };
  const min = tileBox({ x: 0, y: 0, w: 2, h: 3 }, column);
  return { ...from, width: Math.max(min.width, Math.min(from.width + carry.dx, tileBox({ x: 0, y: 0, w: DASHBOARD_COLUMNS - carry.start.x, h: 1 }, column).width)), height: Math.max(min.height, from.height + carry.dy) };
}

function PlacedMod({ mod, box, carried, narrow, order, lit, arranging, onPress, onFollow, onDrop, onTakeOff, onBefore }: {
  mod: ModInfo; box: { left: number; top: number; width: number; height: number }; carried: boolean; narrow: boolean; order: number; lit: boolean; arranging: boolean;
  onPress: (resize: boolean, event: ReactPointerEvent<HTMLElement>) => void; onFollow: (event: ReactPointerEvent<HTMLElement>) => void; onDrop: () => void; onTakeOff?: () => void; onBefore?: () => void;
}) {
  const words = t.mods;
  const { page, question, fit, refreshNow, refreshing, refreshTitle } = useModPage(mod, true);
  // one column on a phone: as tall as its content, so a swipe over it scrolls the dashboards instead of a frame that eats it
  const fitted = narrow && !!fit;
  const style = { ...boxVariables(box), ...(narrow && { order }), ...(fitted && { '--fit': `${fit}px` }) } as CSSProperties;
  const { items, confirm } = useModMenu(mod, onTakeOff);
  const headMenu = useContextMenu<string>();
  const headTriggers = headMenu.triggers('head');
  const writer = useSessions((s) => Object.values(s.sessions).find((session) => !session.machine && session.cwd === mod.folder));
  const show = useSessions((s) => s.show);
  const now = useNow(60_000);
  const carry = { onPointerMove: onFollow, onPointerUp: onDrop, onPointerCancel: onDrop };
  // shown, the mod counts as seen at once (useModPage.tsx): the dot stays on its title until the pointer comes over it
  const [fresh, setFresh] = useState(mod.unread);
  useEffect(() => { if (mod.unread) setFresh(true); }, [mod.unread]);
  const ago = mod.dataAt ? formatAgo(Math.max(0, now - mod.dataAt)) : null;
  const meta = [fresh ? words.unread : null, ago].filter(Boolean).join(' · ');
  return (
    <section className="cp-mod cp-dashboards__tile" data-tile={mod.id} aria-label={words.dashboards.tileLabel(mod.name)} data-carried={carried || undefined} data-lit={lit || undefined} data-building={mod.draft} data-arranging={arranging || undefined} data-fitted={fitted || undefined} style={style} onPointerEnter={() => setFresh(false)}>
      <header className="cp-mod__head" data-fixed={narrow || undefined} onContextMenu={headTriggers.onContextMenu} onPointerDown={(event) => onPress(false, event)} {...carry}>
        <span className="cp-dashboards__badge"><ModMark mod={mod} /></span>
        <span className="cp-mod__title">{mod.name}</span>
        {fresh && <span className="cp-dashboards__news" role="img" aria-label={words.unread} title={words.unread} />}
        {meta && <span className="cp-dashboards__meta">{meta}</span>}
        <div className="cp-detail__controls">
          {arranging && onTakeOff
            ? <>
              {onBefore && <button type="button" className="cp-icon-button" aria-label={words.dashboards.moveBefore(mod.name)} title={words.dashboards.moveBefore(mod.name)} onClick={onBefore}><BackIcon /></button>}
              <button type="button" className="cp-icon-button" aria-label={words.dashboards.takeOffNamed(mod.name)} title={words.dashboards.takeOff} onClick={onTakeOff}><CloseIcon /></button>
            </>
            : <>
              {!mod.draft && <button type="button" className="cp-icon-button" aria-label={words.reload} title={refreshTitle} aria-busy={refreshing || undefined} onClick={refreshNow}><RefreshIcon /></button>}
              <ActionMenu items={items} trigger={{ label: words.dashboards.modActions(mod.name), icon: undefined }} />
            </>}
        </div>
      </header>
      {mod.draft ? (
        <div className="cp-mod__building" aria-busy="true">
          <p className="cp-mod__building-title">{words.building(writer && !writer.hidden ? writer.name : null)}</p>
          <p>{words.buildingText}</p>
          {writer && <button type="button" className="cp-button" onClick={() => show(writer.id)}>{words.showSession}</button>}
        </div>
      ) : page}
      {!narrow && (
        <span className="cp-dashboards__corner" role="presentation" title={words.dashboards.resize} onPointerDown={(event) => onPress(true, event)} {...carry}>
          <GripIcon />
        </span>
      )}
      {headMenu.menu && <ContextMenu key={headMenu.menu.id} menu={headMenu.menu} label={mod.name} onClose={headMenu.close}><MenuItems items={items} close={headMenu.close} /></ContextMenu>}
      {question}
      {confirm}
      {mod.draft && <Fibre />}
    </section>
  );
}
