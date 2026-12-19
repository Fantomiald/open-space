import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type FormEvent, type PointerEvent as ReactPointerEvent } from 'react';
import { DASHBOARD_COLUMNS, DASHBOARD_ROW, hasNews, MAX_DASHBOARD_NAME, MAX_DASHBOARDS, unreadMods, type Dashboard, type DashboardTile } from '../../shared/dashboards.ts';
import { MAX_MOD_REQUEST, type ModInfo } from '../../shared/mods.ts';
import { t } from '../i18n/index.ts';
import { formatAgo } from '../lib/format.ts';
import { useMedia } from '../lib/media.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { useNow } from '../lib/useNow.ts';
import { addTile, cellsOf, columnWidth, DASHBOARD_GAP, gridHeight, moveTile, removeTile, resizeTile, stacked, tileBox } from '../../shared/dashboard-grid.ts';
import { MOD_HEAD } from '../state/mods.ts';
import { useCan, useCanSet, useIsLimited } from './useCan.ts';
import { useSessions } from '../state/sessions.ts';
import { boxVariables } from './boxes.ts';
import { CloseIcon, DashboardIcon, FoldListIcon, GripIcon, MOD_ICONS, PencilIcon, PlusIcon, PopOutIcon, ReadyIcon, RefreshIcon, RemoveIcon, SendIcon, SettingsIcon, SparklesIcon, StartingIcon, UnfoldListIcon } from './Icons.tsx';
import { ActionMenu, type MenuItem } from './ModWindows.tsx';
import { Modal } from './Modal.tsx';
import { ModSettingsView } from './ModsPanel.tsx';
import { useModPage } from './useModPage.tsx';
import { INTERACTIVE } from './useWindowDrag.ts';

/** under this width the grid becomes one column, tiles one under the other, not moved by hand */
const NARROW = 640;
const PHONE = '(max-width: 47.99rem)';
/** how far a press on a title goes before it carries the tile */
const CARRY_AFTER = 4;
/** a tile carried this close to the top or bottom of the dashboards scrolls them, at most this many pixels a frame */
const SCROLL_EDGE = 64;
const SCROLL_SPEED = 18;
/** rows left free under the lowest tile while one is carried, to drop it there */
const SPARE_ROWS = 6;
const SPOTLIGHT_MS = 1200;
const NO_DASHBOARDS: Dashboard[] = [];
const NO_MODS: ModInfo[] = [];

/** A tile being carried (`resize`: by its corner): where the press started, the tile then, and the layout it gives now. */
interface Carry { mod: string; resize: boolean; x: number; y: number; scroll: number; start: DashboardTile; started: boolean; dx: number; dy: number; layout: DashboardTile[] }

const newId = () => `d${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

export function Dashboards() {
  const words = t.mods.dashboards;
  const saved = useSessions((s) => s.preferences.dashboards ?? NO_DASHBOARDS);
  const setPreferences = useSessions((s) => s.setPreferences);
  // a linked phone shows the dashboards as they are: making and arranging them is the computer's (server/device-scope.ts)
  const edits = useCanSet('dashboards');
  // what was just changed here, shown until the server sends the settings back with it
  const [pending, setPending] = useState<Dashboard[] | null>(null);
  // the server's copy arrived: it is the one shown again
  useEffect(() => setPending(null), [saved]);
  const dashboards = pending ?? saved;
  const [chosen, setChosen] = useState(() => readPreference<string>('dashboard', ''));
  const shown = dashboards.find((each) => each.id === chosen) ?? dashboards[0];
  const [renaming, setRenaming] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [describing, setDescribing] = useState(false);
  const [focused, setFocused] = useState<string | null>(null);
  const [sideHidden, setSideHidden] = useState(() => readPreference<boolean>('dashboardsSideHidden', false));
  const toggleSide = () => { writePreference('dashboardsSideHidden', !sideHidden); setSideHidden(!sideHidden); };
  const phone = useMedia(PHONE);
  const mods = useSessions((s) => s.mods);
  const unread = unreadMods(mods);
  const settingsOf = useSessions((s) => (s.modsOpen && s.modSettings ? s.mods?.find((mod) => mod.id === s.modSettings) : undefined));
  const { openModsPanel } = useSessions.getState();
  const [spotlight, setSpotlight] = useState<string | null>(null);
  useEffect(() => {
    if (!spotlight) return;
    const timer = setTimeout(() => setSpotlight(null), SPOTLIGHT_MS);
    return () => clearTimeout(timer);
  }, [spotlight]);

  const save = (next: Dashboard[]) => { setPending(next); setPreferences({ dashboards: next }); };
  const choose = (id: string) => { setChosen(id); writePreference('dashboard', id); setRenaming(false); setFocused(null); };
  const change = (tiles: DashboardTile[]) => {
    // the first mod added makes the first dashboard
    if (!shown) { const id = newId(); save([{ id, name: words.firstName, tiles }]); choose(id); return; }
    save(dashboards.map((each) => (each.id === shown.id ? { ...each, tiles } : each)));
  };
  const create = () => {
    const id = newId();
    save([...dashboards, { id, name: words.newName(dashboards.length + 1), tiles: [] }]);
    choose(id);
    setRenaming(true);
  };
  const rename = (name: string) => {
    setRenaming(false);
    if (shown && name.trim() && name.trim() !== shown.name) save(dashboards.map((each) => (each.id === shown.id ? { ...each, name: name.trim() } : each)));
  };
  const remove = () => {
    setRemoving(false);
    if (shown) save(dashboards.filter((each) => each.id !== shown.id));
  };
  const tiles = shown?.tiles ?? [];
  const placed = mods ? tiles.filter((tile) => mods.some((mod) => mod.id === tile.mod)) : tiles;
  const canCreate = edits && dashboards.length < MAX_DASHBOARDS;
  const manage: MenuItem[] = [
    ...(canCreate ? [{ label: words.create, title: words.create, icon: <PlusIcon />, run: create }] : []),
    ...(shown ? [
      { label: words.rename, title: words.renameTitle, icon: <PencilIcon />, run: () => setRenaming(true) },
      { label: words.remove, title: words.removeTitle, icon: <RemoveIcon />, run: () => setRemoving(true), danger: true },
    ] : []),
  ];
  const isNews = (each: Dashboard) => each.id !== shown?.id && hasNews(each, unread);
  const title = shown?.name || words.firstName;
  const focusedMod = focused ? mods?.find((mod) => mod.id === focused && !placed.some((tile) => tile.mod === mod.id)) : undefined;
  const createMod = () => (phone ? openModsPanel(true) : setDescribing(true));
  const place = (mod: ModInfo) => (here: boolean) => change(here ? addTile(placed, mod.id, ...cellsFor(mod)) : removeTile(placed, mod.id));

  return (
    <section className="cp-dashboards" aria-label={words.label} data-drawer={!!settingsOf || undefined} data-side-hidden={sideHidden || undefined}>
      <aside className="cp-dashboards__side" aria-label={words.label}>
        <NewMod open={describing} onOpen={setDescribing} />
        <div className="cp-dashboards__group">
          <h2 className="cp-dashboards__heading">
            <span>{words.heading}</span>
            {canCreate && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.create} title={words.create} onClick={create}><PlusIcon /></button>}
          </h2>
          <ul className="cp-dashboards__list">
            {dashboards.map((each) => (
              <li key={each.id}>
                <button
                  type="button" className="cp-dashboards__row" aria-current={(!focusedMod && each.id === shown?.id) || undefined} title={isNews(each) ? words.tabNews(each.name || words.firstName) : undefined}
                  onClick={() => choose(each.id)} onDoubleClick={() => { if (!edits) return; choose(each.id); setRenaming(true); }}
                >
                  <span className="cp-dashboards__name">{each.name || words.firstName}</span>
                  {hasNews(each, unread) && <span className="cp-dashboards__news" role="img" aria-label={t.mods.unread} />}
                </button>
              </li>
            ))}
          </ul>
        </div>
        <div className="cp-dashboards__group cp-dashboards__mods">
          <h2 className="cp-dashboards__heading">
            <span>{words.mods}</span>
            {!!mods?.length && <span className="cp-dashboards__count">{mods.length}</span>}
          </h2>
          <ul className="cp-dashboards__list">
            {(mods ?? NO_MODS).map((mod) => (
              <ModRow
                key={mod.id} mod={mod} selected={settingsOf?.id === mod.id || focusedMod?.id === mod.id} placed={placed.some((tile) => tile.mod === mod.id)}
                onShow={() => { setFocused(null); setSpotlight(mod.id); }}
                onFocus={() => setFocused(mod.id)}
                onPlace={edits ? place(mod) : undefined}
              />
            ))}
          </ul>
        </div>
      </aside>

      <div className="cp-dashboards__main">
        <header className="cp-dashboards__phone">
          <div className="cp-dashboards__phone-top">
            <h1>{words.heading}</h1>
            {edits && <AddMod placed={placed} onAdd={change} onCreate={createMod} />}
            {edits && manage.length > 0 && <ActionMenu items={manage} />}
          </div>
          {dashboards.length > 1 && (
            <div className="cp-dashboards__chips" role="tablist" aria-label={words.label}>
              {dashboards.map((each) => (
                <button key={each.id} type="button" role="tab" aria-selected={each.id === shown?.id} data-news={hasNews(each, unread) || undefined} onClick={() => choose(each.id)}>
                  {each.name || words.firstName}
                </button>
              ))}
            </div>
          )}
        </header>

        {focusedMod ? <ModPane key={focusedMod.id} mod={focusedMod} onPlace={edits ? place(focusedMod) : undefined} onClose={() => setFocused(null)} /> : <>
        <header className="cp-dashboards__head">
          <button type="button" className="cp-icon-button cp-dashboards__side-toggle" aria-label={sideHidden ? words.showSide : words.hideSide} title={sideHidden ? words.showSide : words.hideSide} onClick={toggleSide}>{sideHidden ? <UnfoldListIcon /> : <FoldListIcon />}</button>
          {renaming && shown ? <NameField name={shown.name} onDone={rename} /> : sideHidden && dashboards.length > 1 ? (
            <div className="cp-segmented cp-dashboards__tabs" role="tablist" aria-label={words.label}>
              {dashboards.map((each) => (
                <button key={each.id} type="button" role="tab" aria-selected={each.id === shown?.id} data-news={hasNews(each, unread) || undefined} onClick={() => choose(each.id)} onDoubleClick={() => { if (!edits) return; choose(each.id); setRenaming(true); }}>
                  {each.name || words.firstName}
                </button>
              ))}
            </div>
          ) : (
            <h1 className="cp-dashboards__title" onDoubleClick={() => { if (edits && shown) setRenaming(true); }}>{shown ? title : words.heading}</h1>
          )}
          {shown && <span className="cp-dashboards__count" data-chip>{words.modCount(placed.length)}</span>}
          <span className="cp-dashboards__spacer" />
          {edits && !!placed.length && <AddMod placed={placed} onAdd={change} onCreate={createMod} />}
          {edits && shown && !renaming && <button type="button" className="cp-icon-button" aria-label={words.rename} title={words.renameTitle} onClick={() => setRenaming(true)}><PencilIcon /></button>}
          {edits && manage.length > 0 && <ActionMenu items={manage} />}
        </header>

        <div className="cp-dashboards__scroll">
          <Grid key={shown?.id ?? 'none'} tiles={tiles} onChange={change} onCreate={createMod} spotlight={spotlight} selected={settingsOf?.id ?? null} />
        </div>
        </>}
      </div>

      {settingsOf && (
        <aside className="cp-dashboards__drawer">
          <ModSettingsView key={settingsOf.id} mod={settingsOf} drawer onClose={() => openModsPanel(false)} />
        </aside>
      )}

      {removing && shown && (
        <Modal title={words.removeQuestion(shown.name)} onClose={() => setRemoving(false)}>
          <p className="cp-muted">{words.removeText}</p>
          <div className="cp-form__actions">
            <button type="button" className="cp-button" onClick={() => setRemoving(false)}>{words.cancel}</button>
            <button type="button" className="cp-button" data-variant="danger" data-autofocus onClick={remove}>{words.remove}</button>
          </div>
        </Modal>
      )}
    </section>
  );
}

function cellsFor(mod: ModInfo): [number, number] {
  const column = columnWidth(Math.max(NARROW, document.querySelector('.cp-dashboards__grid')?.clientWidth ?? 1200));
  return [cellsOf(mod.width, column), cellsOf(mod.height + MOD_HEAD, DASHBOARD_ROW)];
}

function useModMenu(mod: ModInfo, placed: boolean, onPlace?: (here: boolean) => void) {
  const words = t.mods;
  const isOpen = useSessions((s) => s.openMods.includes(mod.id));
  const { openMod, closeMod, deleteMod, openModSettings } = useSessions.getState();
  const configures = useCan('configureMod');
  const removes = useCan('deleteMod');
  const [removing, setRemoving] = useState(false);
  const items: MenuItem[] = [
    ...(configures ? [{ label: words.settings, title: words.settingsTitle(mod.name), icon: <SettingsIcon />, run: () => openModSettings(mod.id) }] : []),
    isOpen
      ? { label: words.dashboards.closeWindow, title: words.dashboards.closeWindow, icon: <CloseIcon />, run: () => closeMod(mod.id) }
      : { label: words.dashboards.openWindow, title: words.openTitle, icon: <PopOutIcon />, run: () => openMod(mod.id) },
    ...(onPlace ? [placed
      ? { label: words.dashboards.takeOff, title: words.dashboards.takeOffTitle(mod.name), icon: <CloseIcon />, run: () => onPlace(false) }
      : { label: words.dashboards.putHere, title: words.dashboards.putHere, icon: <PlusIcon />, run: () => onPlace(true) }] : []),
    ...(removes ? [{ label: words.dashboards.removeMod, title: words.removeTitle(mod.name), icon: <RemoveIcon />, run: () => setRemoving(true), danger: true }] : []),
  ];
  const confirm = removing && (
    <Modal title={words.dashboards.removeModQuestion(mod.name)} onClose={() => setRemoving(false)}>
      <p className="cp-muted">{words.dashboards.removeModText}</p>
      <div className="cp-form__actions">
        <button type="button" className="cp-button" onClick={() => setRemoving(false)}>{words.cancel}</button>
        <button type="button" className="cp-button" data-variant="danger" data-autofocus onClick={() => { setRemoving(false); deleteMod(mod.id); }}>{words.dashboards.removeMod}</button>
      </div>
    </Modal>
  );
  return { items, confirm };
}

function ModRow({ mod, selected, placed, onShow, onFocus, onPlace }: { mod: ModInfo; selected: boolean; placed: boolean; onShow: () => void; onFocus: () => void; onPlace?: (here: boolean) => void }) {
  const words = t.mods;
  const { items, confirm } = useModMenu(mod, placed, onPlace);
  const Icon = MOD_ICONS[mod.icon];
  const show = () => {
    if (!placed) { onFocus(); return; }
    document.querySelector(`[data-tile="${mod.id}"]`)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
    onShow();
  };
  return (
    <li className="cp-dashboards__mod" data-selected={selected || undefined}>
      <button type="button" className="cp-dashboards__row" aria-current={selected || undefined} title={placed ? words.dashboards.showTile(mod.name) : mod.description || mod.name} onClick={show}>
        <span className="cp-dashboards__badge"><Icon /></span>
        <span className="cp-dashboards__name">{mod.name}</span>
        {mod.draft ? <span className="cp-dashboards__draft">{words.draft}</span> : mod.unread && <span className="cp-dashboards__news" role="img" aria-label={words.unread} title={words.unread} />}
      </button>
      <ActionMenu items={items} trigger={{ label: words.dashboards.modActions(mod.name), icon: undefined }} />
      {confirm}
    </li>
  );
}

function ModPane({ mod, onPlace, onClose }: { mod: ModInfo; onPlace?: (here: boolean) => void; onClose: () => void }) {
  const words = t.mods;
  const { page, question, refreshNow, refreshing, refreshTitle } = useModPage(mod, true);
  const { items, confirm } = useModMenu(mod, false, onPlace);
  const writer = useSessions((s) => Object.values(s.sessions).find((session) => session.cwd === mod.folder));
  const show = useSessions((s) => s.show);
  const Icon = MOD_ICONS[mod.icon];
  return (
    <>
      <header className="cp-dashboards__head">
        <span className="cp-dashboards__badge"><Icon /></span>
        <h1 className="cp-dashboards__title">{mod.name}</h1>
        {mod.description && <span className="cp-dashboards__about">{mod.description}</span>}
        <span className="cp-dashboards__spacer" />
        {!mod.draft && <button type="button" className="cp-icon-button" aria-label={words.reload} title={refreshTitle} aria-busy={refreshing || undefined} onClick={refreshNow}><RefreshIcon /></button>}
        <ActionMenu items={items} trigger={{ label: words.dashboards.modActions(mod.name), icon: undefined }} />
        <button type="button" className="cp-icon-button" aria-label={words.close} title={words.close} onClick={onClose}><CloseIcon /></button>
      </header>
      <section className="cp-mod cp-dashboards__pane" aria-label={words.windowLabel(mod.name)} data-building={mod.draft}>
        {mod.draft ? (
          <div className="cp-mod__building" aria-busy="true">
            <p className="cp-mod__building-title">{words.building(writer?.name ?? null)}</p>
            <p>{words.buildingText}</p>
            {writer && <button type="button" className="cp-button" onClick={() => show(writer.id)}>{words.showSession}</button>}
          </div>
        ) : page}
        {question}
      </section>
      {confirm}
    </>
  );
}

function NewMod({ open, onOpen: setOpen }: { open: boolean; onOpen: (open: boolean) => void }) {
  const words = t.mods;
  const creates = useCan('createMod');
  const empty = useSessions((s) => !s.mods?.length);
  const building = useSessions((s) => s.mods?.some((mod) => mod.draft) ?? false);
  const [request, setRequest] = useState('');
  if (!creates) return <p className="cp-dashboards__from">{words.fromComputer}</p>;
  const submit = (event?: FormEvent) => {
    event?.preventDefault();
    if (request.trim() && useSessions.getState().createMod(request.trim())) { setRequest(''); setOpen(false); }
  };
  if (!open && !empty) return <button type="button" className="cp-button cp-dashboards__create" data-variant="create" title={words.newHint} onClick={() => setOpen(true)}><PlusIcon />{words.dashboards.newMod}</button>;
  return (
    <form className="cp-dashboards__new" onSubmit={submit}>
      <div className="cp-dashboards__describe" title={words.newHint} data-busy={building || undefined} aria-busy={building || undefined}>
        <SparklesIcon />
        <textarea
          autoFocus={!empty} value={request} maxLength={MAX_MOD_REQUEST} rows={1} placeholder={words.dashboards.describe} aria-label={words.newHeading}
          onChange={(event) => setRequest(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Escape' && !empty) { event.preventDefault(); setOpen(false); }
            if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) { event.preventDefault(); submit(); }
          }}
        />
        {building && !request.trim()
          ? <span className="cp-describe__busy" role="status" title={words.building(null)}><StartingIcon /><span className="cp-sr-only">{words.building(null)}</span></span>
          : <button type="submit" className="cp-icon-button" data-variant="primary" data-size="small" aria-label={words.create} title={words.create} disabled={!request.trim()}><SendIcon /></button>}
      </div>
    </form>
  );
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

/** The button that puts a mod on the dashboard: the mods not on it yet, or the way to make one. */
function AddMod({ placed, onAdd, onCreate }: { placed: readonly DashboardTile[]; onAdd: (tiles: DashboardTile[]) => void; onCreate: () => void }) {
  const words = t.mods.dashboards;
  const mods = useSessions((s) => s.mods);
  const creates = useCan('createMod');
  const left = (mods ?? []).filter((mod) => !placed.some((tile) => tile.mod === mod.id));
  const add = (mod: ModInfo) => onAdd(addTile(placed, mod.id, ...cellsFor(mod)));
  const newMod = { label: words.newMod, title: words.newModTitle, icon: <SparklesIcon />, run: onCreate, apart: true };
  return (
    <ActionMenu
      trigger={{ label: words.addTitle, icon: <PlusIcon />, text: words.add }}
      items={[
        ...left.map((mod) => { const Icon = MOD_ICONS[mod.icon]; return { label: mod.name, title: mod.description || mod.name, icon: <Icon />, run: () => add(mod) }; }),
        ...(mods?.length && !left.length ? [{ label: words.allPlaced, title: words.allPlaced, icon: <ReadyIcon />, run: () => {} }] : []),
        ...(creates ? [newMod] : []),
      ]}
    />
  );
}

/** The grid of one dashboard: its tiles where they are, the one carried under the pointer and its spot drawn under it. */
function Grid({ tiles, onChange, onCreate, spotlight, selected }: { tiles: DashboardTile[]; onChange: (tiles: DashboardTile[]) => void; onCreate: () => void; spotlight: string | null; selected: string | null }) {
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
      <div className="cp-dashboards__grid cp-autoboard__empty" ref={grid}>
        <span className="cp-autoboard__empty-icon"><DashboardIcon /></span>
        <h3>{words.empty}</h3>
        <p>{onDevice ? (mods?.length ? words.placedFromComputer : t.mods.fromComputer) : mods?.length ? words.emptyText : words.noMods}</p>
        {edits && <AddMod placed={tiles} onAdd={onChange} onCreate={onCreate} />}
      </div>
    );
  }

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
          <Tile
            key={tile.mod} mod={mod} box={box} carried={carried?.mod === tile.mod} narrow={narrow} order={layout.findIndex((each) => each.mod === tile.mod)}
            lit={spotlight === tile.mod || selected === tile.mod}
            onPress={(resize, event) => press(tile.mod, resize, event)} onFollow={move} onDrop={drop}
            onPlace={edits ? (here) => { if (!here) onChange(removeTile(known, tile.mod)); } : undefined}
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

function Tile({ mod, box, carried, narrow, order, lit, onPress, onFollow, onDrop, onPlace }: {
  mod: ModInfo; box: { left: number; top: number; width: number; height: number }; carried: boolean; narrow: boolean; order: number; lit: boolean;
  onPress: (resize: boolean, event: ReactPointerEvent<HTMLElement>) => void; onFollow: (event: ReactPointerEvent<HTMLElement>) => void; onDrop: () => void; onPlace?: (here: boolean) => void;
}) {
  const words = t.mods;
  const { page, question, fit, refreshNow, refreshing, refreshTitle } = useModPage(mod, true);
  // one column on a phone: as tall as its content, so a swipe over it scrolls the dashboards instead of a frame that eats it
  const fitted = narrow && !!fit;
  const style = { ...boxVariables(box), ...(narrow && { order }), ...(fitted && { '--fit': `${fit}px` }) } as CSSProperties;
  const { items, confirm } = useModMenu(mod, true, onPlace);
  const writer = useSessions((s) => Object.values(s.sessions).find((session) => session.cwd === mod.folder));
  const show = useSessions((s) => s.show);
  const now = useNow(60_000);
  const Icon = MOD_ICONS[mod.icon];
  const carry = { onPointerMove: onFollow, onPointerUp: onDrop, onPointerCancel: onDrop };
  // shown, the mod counts as seen at once (useModPage.tsx): the dot stays on its title until the pointer comes over it
  const [fresh, setFresh] = useState(mod.unread);
  useEffect(() => { if (mod.unread) setFresh(true); }, [mod.unread]);
  const ago = mod.dataAt ? formatAgo(Math.max(0, now - mod.dataAt)) : null;
  const meta = [fresh ? words.unread : null, ago].filter(Boolean).join(' · ');
  return (
    <section className="cp-mod cp-dashboards__tile" data-tile={mod.id} aria-label={words.dashboards.tileLabel(mod.name)} data-carried={carried || undefined} data-lit={lit || undefined} data-building={mod.draft} data-fitted={fitted || undefined} style={style} onPointerEnter={() => setFresh(false)}>
      <header className="cp-mod__head" data-fixed={narrow || undefined} onPointerDown={(event) => onPress(false, event)} {...carry}>
        <span className="cp-dashboards__badge"><Icon /></span>
        <span className="cp-mod__title">{mod.name}</span>
        {fresh && <span className="cp-dashboards__news" role="img" aria-label={words.unread} title={words.unread} />}
        {meta && <span className="cp-dashboards__meta">{meta}</span>}
        <div className="cp-detail__controls">
          {!mod.draft && <button type="button" className="cp-icon-button" aria-label={words.reload} title={refreshTitle} aria-busy={refreshing || undefined} onClick={refreshNow}><RefreshIcon /></button>}
          <ActionMenu items={items} trigger={{ label: words.dashboards.modActions(mod.name), icon: undefined }} />
        </div>
      </header>
      {mod.draft ? (
        <div className="cp-mod__building" aria-busy="true">
          <p className="cp-mod__building-title">{words.building(writer?.name ?? null)}</p>
          <p>{words.buildingText}</p>
          {writer && <button type="button" className="cp-button" onClick={() => show(writer.id)}>{words.showSession}</button>}
        </div>
      ) : page}
      {!narrow && (
        <span className="cp-dashboards__corner" role="presentation" title={words.dashboards.resize} onPointerDown={(event) => onPress(true, event)} {...carry}>
          <GripIcon />
        </span>
      )}
      {question}
      {confirm}
    </section>
  );
}
