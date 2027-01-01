import { useState } from 'react';
import { installedFrom, isNewMod, MAX_MOD_REQUEST, MOD_SORTS, type ModSort, sortedMods, type CatalogMod, type ModInfo } from '../../shared/mods.ts';
import { language, t } from '../i18n/index.ts';
import { useNow } from '../lib/useNow.ts';
import { isRunning } from '../state/labels.ts';
import { makingOf, usualTime } from '../state/mod-making.ts';
import { isModShown, openModAsUsual } from '../state/mod-opening.ts';
import { useSessions } from '../state/sessions.ts';
import { matchesTool } from '../state/tools.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { DescribeField } from './DescribeField.tsx';
import { Group } from './Group.tsx';
import { DownloadIcon, ModsIcon, OfficialIcon, PlusIcon, SettingsIcon, StartingIcon } from './Icons.tsx';
import { MakingMod } from './MakingMod.tsx';
import { useModAccount } from './ModConnect.tsx';
import { ModLogo, ModMark, originOf } from './ModLogo.tsx';
import { Examples } from './Place.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { ModPicture } from './ModPicture.tsx';
import { ModMenu } from './RailMods.tsx';
import { SearchField } from './SearchField.tsx';
import { useCan, useCanSet } from './useCan.ts';
import { SureButton } from './Sure.tsx';

const NO_MODS: readonly ModInfo[] = [];


export function ModsTab() {
  const mods = useSessions((s) => s.mods) ?? NO_MODS;
  const catalog = useSessions((s) => s.modCatalog);
  const sessions = useSessions((s) => s.sessions);
  const now = useNow();
  const [request, setRequest] = useState('');
  const [query, setQuery] = useState('');
  const creates = useCan('createMod');
  const installs = useCan('installMod');
  const words = t.addons.mods;
  const wanted = (name: string, description: string) => matchesTool(query, [name, description]);
  const offered = catalog.filter((entry) => !installedFrom(mods, entry) && wanted(entry.name[language], entry.description[language]));
  const shown = mods.filter((mod) => wanted(mod.making?.request ?? mod.name, mod.description));
  const making = shown.flatMap((mod) => { const each = makingOf(mod, Object.values(sessions), now); return each ? [{ mod, making: each }] : []; }).sort((a, b) => b.mod.addedAt - a.mod.addedAt);
  const usual = usualTime(mods);
  const sort = useSessions((s) => s.preferences.modSort ?? 'recent');
  const sorts = useCanSet('modSort') && mods.length > 1;
  const rest = sortedMods(shown, sort, now).filter((mod) => !making.some((each) => each.mod === mod));
  const describe = () => { if (request.trim() && useSessions.getState().describeMod(request.trim())) setRequest(''); };
  return (
    <>
      {creates && (
        <div className="cp-wish">
          <DescribeField value={request} words={words.describe} maxLength={MAX_MOD_REQUEST} onChange={setRequest} onSend={describe} />
          <Examples all={words.examples} onPick={setRequest} />
        </div>
      )}
      {mods.length > 0 && (
        <section className="cp-mine" aria-label={words.mine}>
          <div className="cp-mine__bar">
            <SearchField label={words.search} value={query} onChange={setQuery} />
            {sorts && (
              <select value={sort} aria-label={words.sort} onChange={(event) => useSessions.getState().setPreferences({ modSort: event.target.value as ModSort })}>
                {MOD_SORTS.map((each) => <option key={each} value={each}>{words.sorts[each]}</option>)}
              </select>
            )}
          </div>
          {shown.length > 0 && (
            <ul className="cp-tiles">
              {making.map((each) => <MakingMod key={each.mod.id} {...each} usual={usual} />)}
              {rest.map((mod) => <OwnMod key={mod.id} mod={mod} twin={!!mod.catalog && mods.some((each) => each !== mod && each.catalog?.id === mod.catalog?.id)} entry={catalog.find((each) => each.id === mod.catalog?.id)} />)}
            </ul>
          )}
        </section>
      )}
      {query.trim() && !shown.length && !offered.length && <EmptyState icon={<ModsIcon />} title={words.noneFound(query.trim())} text={creates ? words.noneFoundText : undefined} />}
      {offered.length > 0 && <Group title={words.ready} holds="plain"><ul className="cp-cards">{offered.map((entry) => <OfferedMod key={entry.id} entry={entry} installs={installs} />)}</ul></Group>}
    </>
  );
}

function OfferedMod({ entry, installs }: { entry: CatalogMod; installs: boolean }) {
  const asked = useSessions((s) => s.modsInstalling.includes(entry.id));
  const words = t.mods.catalog;
  const name = entry.name[language], description = entry.description[language];
  return (
    <li className="cp-show">
      <div className="cp-show__picture"><ModPicture entry={entry} /></div>
      <div className="cp-show__caption">
        <span className="cp-tile__text"><strong><ModMark mod={{ ...entry, catalog: entry, logo: null }} />{name}</strong><small title={description}>{description}</small></span>
        {installs && <button type="button" className="cp-icon-button" data-variant="outlined" disabled={asked} aria-label={words.installTitle(name)} title={words.installTitle(name)} onClick={() => useSessions.getState().installMod(entry.id)}>{asked ? <StartingIcon /> : <PlusIcon />}</button>}
      </div>
    </li>
  );
}

function OwnMod({ mod, twin, entry }: { mod: ModInfo; twin: boolean; entry?: CatalogMod }) {
  const making = useSessions((s) => mod.draft && Object.values(s.sessions).some((session) => !session.machine && session.cwd === mod.folder && isRunning(session)));
  const shown = useSessions((s) => isModShown(s, mod.id));
  const lit = useSessions((s) => s.modSettings === mod.id);
  const { deleteMod, openModSettings, updateMod } = useSessions.getState();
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
    <li className="cp-tile cp-own-mod" data-open={lit || undefined} {...triggers(mod.id)}>
      <button type="button" className="cp-tile__open" aria-label={`${t.addons.mods.open} ${mod.name}`} onClick={open} />
      <ModLogo official={originOf(mod)} icon={mod.icon} chosen={mod.logo} />
      <span className="cp-tile__text">
        <strong><span>{mod.making?.request ?? mod.name}</span>{mod.catalog && <em title={words.catalog.officialTitle}><OfficialIcon /></em>}{(fresh || mod.unread) && !shown && <i title={fresh ? t.addons.mods.fresh : words.unread} />}</strong>
        {line && <small title={mod.description}>{line}</small>}
      </span>
      <span className="cp-own-mod__actions">
        {updates && <button type="button" className="cp-icon-button" aria-label={`${words.catalog.update} ${mod.name}`} title={words.catalog.updateTitle} onClick={() => updateMod(mod.id)}><DownloadIcon /></button>}
        {configures && <button type="button" className="cp-icon-button" aria-label={words.settingsTitle(mod.name)} title={words.settings} onClick={() => openModSettings(mod.id)}><SettingsIcon /></button>}
        {removes && <SureButton bare label={words.removeTitle(mod.name)} ask={{ title: t.mods.dashboards.removeModQuestion(mod.name), said: t.mods.dashboards.removeModText, yes: t.mods.dashboards.removeMod, act: () => deleteMod(mod.id) }} />}
      </span>
      {making && <span className="cp-tile__state"><StartingIcon /></span>}
      {menu && <ContextMenu key={menu.id} menu={menu} label={words.menu(mod.name)} onClose={close}><ModMenu mod={mod} close={close} /></ContextMenu>}
    </li>
  );
}
