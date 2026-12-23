import { useState, type ReactNode } from 'react';
import { installedFrom, MAX_MOD_REQUEST, type CatalogMod, type ModInfo } from '../../shared/mods.ts';
import { language, t } from '../i18n/index.ts';
import { isRunning } from '../state/labels.ts';
import { isModShown, openModAsUsual } from '../state/mod-opening.ts';
import { useSessions } from '../state/sessions.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { DescribeField } from './DescribeField.tsx';
import { DownloadIcon, ModsIcon, PlusIcon, RemoveIcon, SettingsIcon, StartingIcon } from './Icons.tsx';
import { useModAccount } from './ModConnect.tsx';
import { ModLogo } from './ModLogo.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { ModMenu } from './RailMods.tsx';
import { useCan } from './useCan.ts';

const NO_MODS: readonly ModInfo[] = [];

export function ModsTab() {
  const mods = useSessions((s) => s.mods) ?? NO_MODS;
  const catalog = useSessions((s) => s.modCatalog);
  const writer = useSessions((s) => s.modWriter);
  const [request, setRequest] = useState('');
  const creates = useCan('createMod');
  const installs = useCan('installMod');
  const offered = installs ? catalog.filter((entry) => !installedFrom(mods, entry)) : [];
  const words = t.addons.mods;
  const describe = () => { if (request.trim() && useSessions.getState().describeMod(request.trim())) setRequest(''); };
  return (
    <>
      <div className="cp-addons__intro">
        <h3>{words.heading}</h3>
        <p>{creates ? words.intro : words.fromComputer}</p>
        {creates && <DescribeField value={request} writer={writer} words={words.describe} maxLength={MAX_MOD_REQUEST} named onChange={setRequest} onSend={describe} />}
      </div>
      {mods.length > 0 && (
        <Group title={words.mine} count={mods.length} className="cp-mod-cards">
          {mods.map((mod) => <OwnMod key={mod.id} mod={mod} entry={catalog.find((each) => each.id === mod.catalog?.id)} asked={writer?.modId === mod.id ? writer.request : undefined} />)}
        </Group>
      )}
      {!mods.length && !installs && <EmptyState icon={<ModsIcon />} title={words.none} text={words.noneComputer} />}
      {offered.length > 0 && <Group title={words.ready} className="cp-mod-cards">{offered.map((entry) => <OfferedMod key={entry.id} entry={entry} />)}</Group>}
    </>
  );
}

function Group({ title, count, className, children }: { title: string; count?: number; className: string; children: ReactNode }) {
  return (
    <section className="cp-addons__group" aria-label={title}>
      <header><h4>{title}</h4>{count !== undefined && <span>{count}</span>}</header>
      <ul className={className}>{children}</ul>
    </section>
  );
}

function OfferedMod({ entry }: { entry: CatalogMod }) {
  const [asked, setAsked] = useState(false);
  const words = t.mods.catalog;
  const name = entry.name[language], description = entry.description[language];
  return (
    <li className="cp-mod-card">
      <img className="cp-mod-card__shot" src={`/mod-catalog/${entry.id}/preview.${language}.webp`} alt="" width={960} height={600} draggable={false} />
      <div className="cp-mod-card__caption">
        <ModLogo official={entry.id} icon={entry.icon} />
        <span className="cp-tool__text"><strong>{name}</strong><small title={description}>{description}</small></span>
        <button type="button" className="cp-icon-button cp-addons__add" disabled={asked} aria-label={words.installTitle(name)} title={words.installTitle(name)} onClick={() => { setAsked(true); useSessions.getState().installMod(entry.id); }}>{asked ? <StartingIcon /> : <PlusIcon />}</button>
      </div>
    </li>
  );
}

function OwnMod({ mod, entry, asked }: { mod: ModInfo; entry?: CatalogMod; asked?: string }) {
  const making = useSessions((s) => mod.draft && Object.values(s.sessions).some((session) => session.cwd === mod.folder && isRunning(session)));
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
  const line = !mod.draft ? [account && !mod.name.includes(account) && account, mod.description].filter(Boolean).join(' · ') : making ? t.addons.mods.building : t.addons.mods.unfinished;
  return (
    <li className="cp-own-mod" data-open={lit || undefined} onPointerLeave={() => setRemoving(false)} {...triggers(mod.id)}>
      <button type="button" className="cp-tool__open" aria-label={`${t.addons.mods.open} ${mod.name}`} onClick={open} />
      <ModLogo official={mod.catalog?.id ?? null} icon={mod.icon} />
      <span className="cp-tool__text">
        <strong><span>{mod.draft && asked ? asked : mod.name}</span>{mod.catalog && <em title={words.catalog.officialTitle}>{words.catalog.official}</em>}{mod.unread && !shown && <i title={words.unread} />}</strong>
        <small title={mod.description}>{line}</small>
      </span>
      <span className="cp-own-mod__actions" data-asking={removing || undefined}>
        {configures && <button type="button" className="cp-icon-button" aria-label={words.settingsTitle(mod.name)} title={words.settings} onClick={() => openModSettings(mod.id)}><SettingsIcon /></button>}
        {!removes ? null : removing
          ? <button type="button" className="cp-button" data-variant="danger" onClick={() => deleteMod(mod.id)}>{words.confirmRemove}</button>
          : <button type="button" className="cp-icon-button" aria-label={words.removeTitle(mod.name)} title={words.removeTitle(mod.name)} onClick={() => setRemoving(true)}><RemoveIcon /></button>}
      </span>
      {updates && <button type="button" className="cp-button" title={words.catalog.updateTitle} onClick={() => updateMod(mod.id)}><DownloadIcon />{words.catalog.update}</button>}
      {making && <span className="cp-tool__state"><StartingIcon /></span>}
      {menu && <ContextMenu key={menu.id} menu={menu} label={words.menu(mod.name)} onClose={close}><ModMenu mod={mod} close={close} /></ContextMenu>}
    </li>
  );
}
