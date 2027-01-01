import { type CSSProperties, type ReactNode, useEffect, useState } from 'react';
import { DASHBOARD_TEMPLATES, fillTemplate } from '../../shared/dashboard-templates.ts';
import { DASHBOARD_COLUMNS, hasNews, MAX_DASHBOARDS, unreadMods, type Dashboard, type DashboardTile } from '../../shared/dashboards.ts';
import { MAX_MOD_REQUEST, type ModInfo } from '../../shared/mods.ts';
import { language, t } from '../i18n/index.ts';
import { dashboardKey, NEW_DASHBOARD } from '../state/team-writer.ts';
import { useSessions } from '../state/sessions.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { DescribeField, type DescribeWords } from './DescribeField.tsx';
import { CreateButton, Group } from './Group.tsx';
import { DashboardIcon, PencilIcon, PlusIcon, RemoveIcon, StartingIcon } from './Icons.tsx';
import { MenuItems } from './MenuItems.tsx';
import { ModMark } from './ModLogo.tsx';
import { ModPicture } from './ModPicture.tsx';
import { Examples, Place } from './Place.tsx';
import { useCan, useCanSet } from './useCan.ts';
import { defaultFolder } from '../../shared/folders.ts';

const NO_MODS: readonly ModInfo[] = [];
/** How many of its mods a dashboard shows the marks of. */
const MARKS = 4;
/** The rows a small one shows, at the least and at the most. */
const ROWS = { least: 12, most: 24 };

/** Asks an agent to make a dashboard, or to change the one of this id: it is the one new sessions are started with. */
export function describeDashboard(request: string, id: string | null): boolean {
  const { describeTeam, preferences, roots } = useSessions.getState();
  const words = t.mods.dashboards;
  const text = id === null ? words.prompt(request) : words.changePrompt(request, id);
  return describeTeam(id === null ? NEW_DASHBOARD : dashboardKey(id), request, { cwd: defaultFolder(roots, preferences.defaultFolder), text, permissionMode: preferences.permissionMode });
}

/** The field where a dashboard is described, with the state of the agent at it. */
export function DescribeDashboard({ id, words, examples }: { id: string | null; words: DescribeWords; examples?: boolean }) {
  const writer = useSessions((s) => s.teamWriters[id === null ? NEW_DASHBOARD : dashboardKey(id)]);
  const [request, setRequest] = useState('');
  const describe = () => { if (request.trim() && describeDashboard(request.trim(), id)) setRequest(''); };
  return (
    <div className="cp-wish">
      <DescribeField value={request} writer={writer} words={words} maxLength={MAX_MOD_REQUEST} onChange={setRequest} onSend={describe} />
      {examples && <Examples all={t.mods.dashboards.examples} onPick={setRequest} />}
    </div>
  );
}

export function DashboardsHome({ dashboards, onOpen, onCreate, onRename, onRemove }: {
  dashboards: readonly Dashboard[]; onOpen: (id: string) => void; onCreate: (name?: string, tiles?: DashboardTile[]) => void; onRename: (id: string) => void; onRemove: (id: string) => void;
}) {
  const words = t.mods.dashboards;
  const mods = useSessions((s) => s.mods) ?? NO_MODS;
  const edits = useCanSet('dashboards'), describes = useCan('create') && edits;
  const canCreate = edits && dashboards.length < MAX_DASHBOARDS;
  const unread = unreadMods(mods);
  const { menu, close, triggers } = useContextMenu<string>();
  const named = menu && dashboards.find((each) => each.id === menu.target);
  return (
    <Place title={words.heading} note={edits ? words.intro : words.fromComputer} action={canCreate && <CreateButton label={words.create} onClick={() => onCreate()} />} onClosePanel={() => {}}>
      {describes && canCreate && <DescribeDashboard id={null} words={words.ask} examples />}
      {dashboards.length > 0 && (
        <Group title={words.mine} holds="plain">
          <ul className="cp-tiles">
            {dashboards.map((each) => {
              const name = each.name || words.firstName, placed = each.tiles.flatMap((tile) => mods.find((mod) => mod.id === tile.mod) ?? []);
              return (
                <li key={each.id} className="cp-tile cp-own-mod" {...(edits ? triggers(each.id) : {})}>
                  <button type="button" className="cp-tile__open" aria-label={words.open(name)} onClick={() => onOpen(each.id)} />
                  <span className="cp-tool-logo" aria-hidden="true"><DashboardIcon /></span>
                  <span className="cp-tile__text">
                    <strong><span>{name}</span>{hasNews(each, unread) && <i title={words.tabNews(name)} />}</strong>
                    <small className="cp-own-mod__held">{words.modCount(placed.length)}{placed.slice(0, MARKS).map((mod) => <ModMark key={mod.id} mod={mod} />)}{placed.length > MARKS && `+${placed.length - MARKS}`}</small>
                  </span>
                  {edits && (
                    <span className="cp-own-mod__actions">
                      <button type="button" className="cp-icon-button" aria-label={words.renameNamed(name)} title={words.rename} onClick={() => onRename(each.id)}><PencilIcon /></button>
                      <button type="button" className="cp-icon-button" data-variant="danger" aria-label={words.removeNamed(name)} title={words.remove} onClick={() => onRemove(each.id)}><RemoveIcon /></button>
                    </span>
                  )}
                </li>
              );
            })}
          </ul>
        </Group>
      )}
      {(canCreate || (!edits && !dashboards.length)) && <Templates mods={mods} onCreate={canCreate ? onCreate : undefined} />}
      {menu && named && (
        <ContextMenu key={menu.id} menu={menu} label={named.name || words.firstName} onClose={close}>
          <MenuItems close={close} items={[
            { label: words.rename, icon: <PencilIcon />, run: () => onRename(named.id) },
            { label: words.remove, icon: <RemoveIcon />, run: () => onRemove(named.id), danger: true },
          ]} />
        </ContextMenu>
      )}
    </Place>
  );
}

/** The ready-made ones: what is missing is installed first, then the dashboard is made and opened. */
function Templates({ mods, onCreate }: { mods: readonly ModInfo[]; onCreate?: (name: string, tiles: DashboardTile[]) => void }) {
  const words = t.mods.dashboards;
  const catalog = useSessions((s) => s.modCatalog);
  const installs = useCan('installMod');
  const [starting, setStarting] = useState<string | null>(null);
  const installing = useSessions((s) => s.modsInstalling.length);
  const waited = starting ? fillTemplate(DASHBOARD_TEMPLATES[starting], mods, catalog) : null;
  // biome-ignore lint/correctness/useExhaustiveDependencies: made once, when the last of its mods is there
  useEffect(() => {
    if (!starting || !waited) return;
    if (!waited.missing.length) { setStarting(null); onCreate?.(words.templates.find(({ id }) => id === starting)?.name ?? '', waited.tiles); }
    else if (!installing) setStarting(null);
  }, [starting, waited?.missing.length, installing]);
  const start = (id: string) => {
    for (const entry of fillTemplate(DASHBOARD_TEMPLATES[id], mods, catalog).missing) useSessions.getState().installMod(entry);
    setStarting(id);
  };
  const ready = words.templates.map((template) => ({ ...template, tiles: DASHBOARD_TEMPLATES[template.id], filled: fillTemplate(DASHBOARD_TEMPLATES[template.id], mods, catalog) }));
  const offered = ready.filter(({ tiles, filled }) => filled.tiles.length + filled.missing.length === tiles.length && (!onCreate || installs || !filled.missing.length));
  return offered.length > 0 && (
    <Group title={words.start} holds="plain">
      <ul className="cp-cards">
        {offered.map(({ id, name, note, tiles, filled: { missing } }) => {
          const label = missing.length ? words.startInstalling(name, missing.map((entry) => catalog.find((each) => each.id === entry)?.name[language] ?? entry).join(', ')) : words.startNamed(name);
          return (
            <li key={id} className="cp-show">
              {onCreate && <button type="button" className="cp-tile__open" aria-label={label} title={label} disabled={starting !== null} onClick={() => start(id)} />}
              <Plan tiles={tiles} picture={(id) => { const entry = catalog.find((each) => each.id === id); return entry && <ModPicture entry={entry} />; }} />
              <div className="cp-show__caption">
                <span className="cp-tile__text"><strong>{name}</strong><small>{note}</small></span>
                <span className="cp-tile__state">{missing.length && onCreate ? words.toInstall(missing.length) : words.modCount(tiles.length)}{onCreate && (starting === id ? <StartingIcon /> : <PlusIcon />)}</span>
              </div>
            </li>
          );
        })}
      </ul>
    </Group>
  );
}

/** A dashboard made small: each mod in its place, as it looks. */
function Plan({ tiles, picture }: { tiles: readonly DashboardTile[]; picture: (mod: string) => ReactNode }) {
  const rows = Math.min(ROWS.most, Math.max(ROWS.least, ...tiles.map((tile) => tile.y + tile.h)));
  const across = 100 / DASHBOARD_COLUMNS, down = 100 / rows;
  return (
    <div className="cp-show__picture cp-plan" aria-hidden="true">
      {tiles.filter((tile) => tile.y < rows).map((tile) => (
        <span key={tile.mod} className="cp-plan__tile" style={{ '--x': `${tile.x * across}%`, '--y': `${tile.y * down}%`, '--w': `${tile.w * across}%`, '--h': `${Math.min(tile.h, rows - tile.y) * down}%` } as CSSProperties}><span>{picture(tile.mod)}</span></span>
      ))}
    </div>
  );
}
