import { useState, type ReactNode } from 'react';
import { installedFrom, isNewMod, MAX_MOD_REQUEST, MOD_SORTS, type ModSort, sortedMods, type CatalogMod, type ModInfo } from '../../shared/mods.ts';
import { language, t } from '../i18n/index.ts';
import { useNow } from '../lib/useNow.ts';
import { isRunning } from '../state/labels.ts';
import { makingOf, usualTime } from '../state/mod-making.ts';
import { isModShown, openModAsUsual } from '../state/mod-opening.ts';
import { useSessions } from '../state/sessions.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { DescribeField } from './DescribeField.tsx';
import { DownloadIcon, ModsIcon, OfficialIcon, PlusIcon, RemoveIcon, SettingsIcon, StartingIcon } from './Icons.tsx';
import { MakingMod } from './MakingMod.tsx';
import { useModAccount } from './ModConnect.tsx';
import { ModLogo } from './ModLogo.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { ModMenu } from './RailMods.tsx';
import { useCan, useCanSet } from './useCan.ts';

const NO_MODS: readonly ModInfo[] = [];

export function ModsTab() {
  const mods = useSessions((s) => s.mods) ?? NO_MODS;
  const catalog = useSessions((s) => s.modCatalog);
  const sessions = useSessions((s) => s.sessions);
  const now = useNow();
  const [request, setRequest] = useState('');
  const creates = useCan('createMod');
  const installs = useCan('installMod');
  const offered = installs ? catalog.filter((entry) => !installedFrom(mods, entry)) : [];
  const words = t.addons.mods;
  const making = mods.flatMap((mod) => { const each = makingOf(mod, Object.values(sessions), now); return each ? [{ mod, making: each }] : []; }).sort((a, b) => b.mod.addedAt - a.mod.addedAt);
  const usual = usualTime(mods);
  const sort = useSessions((s) => s.preferences.modSort ?? 'recent');
  const sorts = useCanSet('modSort') && mods.length > 1;
  const describe = () => { if (request.trim() && useSessions.getState().describeMod(request.trim())) setRequest(''); };
  return (
    <>
      <div className="cp-addons__intro">
        <h3>{words.heading}</h3>
        <p>{creates ? words.intro : words.fromComputer}</p>
        {creates && <DescribeField value={request} words={words.describe} maxLength={MAX_MOD_REQUEST} named onChange={setRequest} onSend={describe} />}
      </div>
      {mods.length > 0 && (
        <Group title={words.mine} count={mods.length} className="cp-mod-cards" end={sorts && (
          <select className="cp-addons__sort" value={sort} aria-label={words.sort} onChange={(event) => useSessions.getState().setPreferences({ modSort: event.target.value as ModSort })}>
            {MOD_SORTS.map((each) => <option key={each} value={each}>{words.sorts[each]}</option>)}
          </select>
        )}>
          {making.map((each) => <MakingMod key={each.mod.id} {...each} usual={usual} />)}
          {sortedMods(mods, sort, now).filter((mod) => !making.some((each) => each.mod === mod)).map((mod) => <OwnMod key={mod.id} mod={mod} twin={!!mod.catalog && mods.some((each) => each !== mod && each.catalog?.id === mod.catalog?.id)} entry={catalog.find((each) => each.id === mod.catalog?.id)} />)}
        </Group>
      )}
      {!mods.length && !installs && <EmptyState icon={<ModsIcon />} title={words.none} text={words.noneComputer} />}
      {offered.length > 0 && <Group title={words.ready} className="cp-mod-cards">{offered.map((entry) => <OfferedMod key={entry.id} entry={entry} />)}</Group>}
    </>
  );
}

function Group({ title, count, className, end, children }: { title: string; count?: number; className: string; end?: ReactNode; children: ReactNode }) {
  return (
    <section className="cp-addons__group" aria-label={title}>
      <header><h4>{title}</h4>{count !== undefined && <span>{count}</span>}{end}</header>
      <ul className={className}>{children}</ul>
    </section>
  );
}

function OfferedMod({ entry }: { entry: CatalogMod }) {
  const asked = useSessions((s) => s.modsInstalling.includes(entry.id));
  const words = t.mods.catalog;
  const name = entry.name[language], description = entry.description[language];
  return (
    <li className="cp-mod-card">
      <img className="cp-mod-card__shot" src={`/mod-catalog/${entry.id}/preview.${language}.webp`} alt="" width={960} height={600} draggable={false} />
      <div className="cp-mod-card__caption">
        <ModLogo official={entry.id} icon={entry.icon} chosen={null} />
        <span className="cp-tool__text"><strong>{name}</strong><small title={description}>{description}</small></span>
        <button type="button" className="cp-icon-button cp-addons__add" disabled={asked} aria-label={words.installTitle(name)} title={words.installTitle(name)} onClick={() => useSessions.getState().installMod(entry.id)}>{asked ? <StartingIcon /> : <PlusIcon />}</button>
      </div>
    </li>
  );
}

function OwnMod({ mod, twin, entry }: { mod: ModInfo; twin: boolean; entry?: CatalogMod }) {
  const making = useSessions((s) => mod.draft && Object.values(s.sessions).some((session) => !session.machine && session.cwd === mod.folder && isRunning(session)));
  const shown = useSessions((s) => isModShown(s, mod.id));
  const lit = useSessions((s) => s.modSettings === mod.id);
  const { deleteMod, openModSettings, updateMod } = useSessions.getState();
  const [removing, setRemoving] = useState(false);
  const configures = useCan('configureMod');
  const removes = useCan('deleteMod');
  const updates = useCan('updateMod') && !!entry && entry.version > (mod.catalog?.version ?? 0);
  const { menu, close, triggers } = useContextMenu<string>();
  const words = t.mods;
  const open = () => openModAsUsual(mod.id);
  const account = useModAccount(mod);
  const fresh = !mod.draft && !mod.opened && isNewMod(mod, Date.now());
  const line = !mod.draft ? [twin && account && !mod.name.includes(account) && account, mod.description].filter(Boolean).join(' · ') : making ? t.addons.mods.building : t.addons.mods.unfinished;
  return (
    <li className="cp-own-mod" data-open={lit || undefined} onPointerLeave={() => setRemoving(false)} {...triggers(mod.id)}>
      <button type="button" className="cp-tool__open" aria-label={`${t.addons.mods.open} ${mod.name}`} onClick={open} />
      <ModLogo official={mod.catalog?.id ?? null} icon={mod.icon} chosen={mod.logo} />
      <span className="cp-tool__text">
        <strong><span>{mod.making?.request ?? mod.name}</span>{mod.catalog && <em title={words.catalog.officialTitle}><OfficialIcon /></em>}{(fresh || mod.unread) && !shown && <i title={fresh ? t.addons.mods.fresh : words.unread} />}</strong>
        <small title={mod.description}>{line}</small>
      </span>
      <span className="cp-own-mod__actions" data-asking={removing || undefined}>
        {updates && <button type="button" className="cp-icon-button" aria-label={`${words.catalog.update} ${mod.name}`} title={words.catalog.updateTitle} onClick={() => updateMod(mod.id)}><DownloadIcon /></button>}
        {configures && <button type="button" className="cp-icon-button" aria-label={words.settingsTitle(mod.name)} title={words.settings} onClick={() => openModSettings(mod.id)}><SettingsIcon /></button>}
        {!removes ? null : removing
          ? <button type="button" className="cp-button" data-variant="danger" onClick={() => deleteMod(mod.id)}>{words.confirmRemove}</button>
          : <button type="button" className="cp-icon-button" aria-label={words.removeTitle(mod.name)} title={words.removeTitle(mod.name)} onClick={() => setRemoving(true)}><RemoveIcon /></button>}
      </span>
      {making && <span className="cp-tool__state"><StartingIcon /></span>}
      {menu && <ContextMenu key={menu.id} menu={menu} label={words.menu(mod.name)} onClose={close}><ModMenu mod={mod} close={close} /></ContextMenu>}
    </li>
  );
}
