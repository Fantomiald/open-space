import { useEffect, useRef, useState, type FormEvent } from 'react';
import { isPhone } from '../lib/phone.ts';
import { installedFrom, MAX_MOD_DESCRIPTION, MAX_MOD_NAME, MAX_MOD_REQUEST, MOD_ICONS as ICON_NAMES, MOD_REFRESH, type CatalogMod, type ModIcon, type ModInfo } from '../../shared/mods.ts';
import { isSecretName, type SecretEntry } from '../../shared/secrets.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { language, t } from '../i18n/index.ts';
import { modsNews } from '../state/mods-news.ts';
import { isModShown, toggleMod } from '../state/mod-opening.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, BackIcon, CheckIcon, CloseIcon, DownloadIcon, KeyIcon, MOD_ICONS, ModsIcon, RemoveIcon, SettingsIcon, SparklesIcon, SendUpIcon } from './Icons.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { Modal } from './Modal.tsx';
import { ModMenu } from './RailMods.tsx';
import { SecretRows } from './SecretPrompt.tsx';
import { useCan } from './useCan.ts';

const NO_MODS: ModInfo[] = [];

/** The header's Mods button: it opens the mods' dialog, with a dot when something new waits in one. */
export function ModsButton() {
  const open = useSessions((s) => s.modsOpen);
  const openModsPanel = useSessions((s) => s.openModsPanel);
  const news = useSessions(modsNews);
  const words = t.mods;
  return (
    <div className="cp-mods">
      <Tooltip text={news ? words.news : words.title}>
        <button type="button" className="cp-button" data-variant="quiet" aria-haspopup="dialog" aria-expanded={open} data-news={news} aria-label={words.title} onClick={() => openModsPanel(true)}>
          <ModsIcon />
        </button>
      </Tooltip>
    </div>
  );
}

/** The mods' dialog: every mod to open or close, edit or delete, and the field that asks for a new one; or one mod's settings. */
export function ModsDialog() {
  const open = useSessions((s) => s.modsOpen);
  const settingsOf = useSessions((s) => (s.modSettings ? s.mods?.find((mod) => mod.id === s.modSettings) : undefined));
  const openModsPanel = useSessions((s) => s.openModsPanel);
  const openModSettings = useSessions((s) => s.openModSettings);
  const dashboards = useSessions((s) => s.view === 'dashboards');
  if (!open || (dashboards && settingsOf)) return null;
  // one dialog for both, so going to a mod's settings and back slides inside it rather than closing and opening again
  return (
    <Modal title={settingsOf ? t.mods.settingsView.title(settingsOf.name) : t.mods.title} onClose={() => openModsPanel(false)} wide look={settingsOf ? 'sheet' : undefined}>
      {settingsOf ? <ModSettingsView key={settingsOf.id} mod={settingsOf} onClose={() => openModSettings(null)} /> : <ModsContent />}
    </Modal>
  );
}

type ModsTab = 'mine' | 'catalog';

function ModsContent() {
  const mods = useSessions((s) => s.mods) ?? NO_MODS;
  const catalog = useSessions((s) => s.modCatalog);
  // a linked phone shows the mods the computer has, never what it could install (server/device-scope.ts)
  const installs = useCan('installMod') && catalog.length > 0;
  const [tab, setTab] = useState<ModsTab>(() => (mods.length || !installs ? 'mine' : 'catalog'));
  const words = t.mods;
  const tabs: { id: ModsTab; label: string; count: number }[] = [{ id: 'mine', label: words.heading, count: mods.length }, { id: 'catalog', label: words.catalog.heading, count: catalog.length }];
  return (
    <div className="cp-mods__list">
      {installs && (
        <div className="cp-segmented cp-mods__tabs" role="tablist" aria-label={words.title}>
          {tabs.map(({ id, label, count }) => (
            <button key={id} type="button" role="tab" aria-selected={tab === id} onClick={() => setTab(id)}>{label}<span className="cp-mods__count">{count}</span></button>
          ))}
        </div>
      )}
      {tab === 'catalog' && installs ? <CatalogPane mods={mods} catalog={catalog} /> : <OwnPane mods={mods} catalog={catalog} onCatalog={installs ? () => setTab('catalog') : undefined} />}
    </div>
  );
}

function OwnPane({ mods, catalog, onCatalog }: { mods: readonly ModInfo[]; catalog: readonly CatalogMod[]; onCatalog?: () => void }) {
  const [request, setRequest] = useState('');
  // a linked phone opens the mods, never makes nor changes one (server/device-scope.ts)
  const creates = useCan('createMod');
  const words = t.mods;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (request.trim() && useSessions.getState().createMod(request.trim())) setRequest('');
  };
  return (
    <div className="cp-mods__pane" role="tabpanel" aria-label={words.heading}>
      {creates && <form className="cp-mods__new" onSubmit={submit}>
        <div className="cp-teams__describe cp-mods__field">
          <SparklesIcon />
          <input id="cp-mods-request" value={request} maxLength={MAX_MOD_REQUEST} placeholder={words.newPlaceholder} aria-label={words.newHeading} onChange={(event) => setRequest(event.target.value)} autoComplete="off" />
          {request.trim() && <button type="submit" className="cp-icon-button cp-teams__send" aria-label={words.create} title={words.create}><SendUpIcon /></button>}
        </div>
        <p className="cp-mods__hint">{words.newHint}</p>
      </form>}
      {/* a linked phone is told where mods are made, in place of the field that makes one */}
      {!creates && <p className="cp-mods__none">{words.fromComputer}</p>}
      {mods.length > 0
        ? <ul className="cp-mods__grid">{mods.map((mod) => <ModCard key={mod.id} mod={mod} entry={catalog.find((each) => each.id === mod.catalog?.id)} />)}</ul>
        : onCatalog && <p className="cp-mods__none">{words.catalog.none}<button type="button" className="cp-button" data-variant="quiet" data-size="small" onClick={onCatalog}>{words.catalog.see}</button></p>}
    </div>
  );
}

function CatalogPane({ mods, catalog }: { mods: readonly ModInfo[]; catalog: readonly CatalogMod[] }) {
  const words = t.mods.catalog;
  return (
    <div className="cp-mods__pane" role="tabpanel" aria-label={words.heading}>
      <p className="cp-mods__hint">{words.hint}</p>
      <ul className="cp-mods__grid">
        {catalog.map((entry) => <CatalogCard key={entry.id} entry={entry} mod={installedFrom(mods, entry)} />)}
      </ul>
    </div>
  );
}

/** A mod of the catalogue: the button that installs it, or the one installed from it, to open. */
function CatalogCard({ entry, mod }: { entry: CatalogMod; mod: ModInfo | undefined }) {
  const [asked, setAsked] = useState(false);
  const words = t.mods.catalog;
  const Icon = MOD_ICONS[entry.icon];
  const name = entry.name[language], description = entry.description[language];
  const text = <><span className="cp-mods__icon"><Icon /></span><span className="cp-mods__text"><strong>{name}</strong>{description && <small title={description}>{description}</small>}</span></>;
  const install = () => {
    setAsked(true);
    useSessions.getState().installMod(entry.id);
  };
  const open = () => {
    if (!mod) return;
    useSessions.getState().openModsPanel(false);
    if (!isModShown(useSessions.getState(), mod.id)) toggleMod(mod.id);
  };
  return (
    <li className="cp-mods__card">
      {mod ? <button type="button" className="cp-mods__open" title={t.mods.openTitle} onClick={open}>{text}</button> : <span className="cp-mods__open">{text}</span>}
      <span className="cp-mods__side">
        {mod
          ? <span className="cp-mods__chip" data-tone="done"><CheckIcon />{words.installed}</span>
          : <button type="button" className="cp-button" data-size="small" disabled={asked} title={words.installTitle(name)} onClick={install}><DownloadIcon />{words.install}</button>}
      </span>
    </li>
  );
}

function ModCard({ mod, entry }: { mod: ModInfo; entry?: CatalogMod }) {
  const isOpen = useSessions((s) => isModShown(s, mod.id));
  const { openModsPanel, deleteMod, openModSettings, updateMod } = useSessions.getState();
  const [removing, setRemoving] = useState(false);
  const configures = useCan('configureMod');
  const removes = useCan('deleteMod');
  const updates = useCan('updateMod') && !!entry && entry.version > (mod.catalog?.version ?? 0);
  const { menu, close, triggers } = useContextMenu<string>();
  const words = t.mods;
  const Icon = MOD_ICONS[mod.icon];
  const chip = mod.draft ? <span className="cp-mods__chip">{words.draft}</span>
    : mod.unread && !isOpen ? <span className="cp-mods__chip" data-tone="news">{words.unread}</span>
    : isOpen ? <span className="cp-mods__chip" data-tone="open">{words.open}</span> : null;
  return (
    <li className="cp-mods__card" data-open={isOpen} onPointerLeave={() => setRemoving(false)} {...triggers(mod.id)}>
      <button type="button" className="cp-mods__open" aria-pressed={isOpen} title={isOpen ? words.close : words.openTitle} onClick={() => { if (!isOpen) openModsPanel(false); toggleMod(mod.id); }}>
        <span className="cp-mods__icon"><Icon /></span>
        <span className="cp-mods__text">
          <strong><span>{mod.name}</span>{entry && <span className="cp-mods__official" title={words.catalog.officialTitle}>{words.catalog.official}</span>}</strong>
          {mod.description && <small title={mod.description}>{mod.description}</small>}
        </span>
      </button>
      <span className="cp-mods__side">
        {chip}
        {updates && <button type="button" className="cp-button" data-size="small" title={words.catalog.updateTitle} onClick={() => updateMod(mod.id)}><DownloadIcon />{words.catalog.update}</button>}
        <span className="cp-mods__actions">
          {configures && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.settings} title={words.settingsTitle(mod.name)} onClick={() => openModSettings(mod.id)}><SettingsIcon /></button>}
          {!removes ? null : removing
            ? <button type="button" className="cp-button cp-mods__confirm" onClick={() => deleteMod(mod.id)}>{words.confirmRemove}</button>
            : <button type="button" className="cp-icon-button" data-size="small" aria-label={words.remove} title={words.removeTitle(mod.name)} onClick={() => setRemoving(true)}><RemoveIcon /></button>}
        </span>
      </span>
      {menu && <ContextMenu key={menu.id} menu={menu} label={words.menu(mod.name)} onClose={close}><ModMenu mod={mod} close={close} /></ContextMenu>}
    </li>
  );
}

const withValue = (rows: readonly SecretEntry[]) => rows.map((row) => ({ name: row.name.trim(), value: row.value })).filter((row) => row.name);

export function ModSettingsView({ mod, onClose, drawer = false }: { mod: ModInfo; onClose: () => void; drawer?: boolean }) {
  const { configureMod, editMod } = useSessions.getState();
  const first = useRef<HTMLInputElement>(null);
  useEffect(() => { if (!isPhone()) first.current?.focus(); }, []);
  const words = t.mods.settingsView;
  const [name, setName] = useState(mod.name);
  const [description, setDescription] = useState(mod.description);
  const [icon, setIcon] = useState<ModIcon>(mod.icon);
  const [refresh, setRefresh] = useState(mod.refresh);
  const triggers = useSessions((s) => s.triggers.triggers);
  // one gone since it was chosen: the button only reloads
  const [refreshTrigger, setRefreshTrigger] = useState(triggers.some((each) => each.id === mod.refreshTrigger) ? mod.refreshTrigger : null);
  const runnable = triggers.find((each) => each.id === refreshTrigger) ?? triggers.find((each) => each.id === mod.trigger) ?? triggers[0];
  const asked = mod.env.map((need) => need.name);
  const elsewhere = useSessions((s) => s.keys.unreachable?.mods[mod.id]);
  const [rows, setRows] = useState<SecretEntry[]>(() => {
    const names = [...asked, ...mod.envSet.filter((each) => !asked.includes(each))];
    return names.length ? names.map((each) => ({ name: each, value: '' })) : [{ name: '', value: '' }];
  });
  const hints = Object.fromEntries(mod.env.filter((need) => need.label).map((need) => [need.name, need.label]));
  const entries = withValue(rows);
  const names = entries.map((row) => row.name);
  const rowsValid = entries.every((row) => isSecretName(row.name)) && new Set(names).size === names.length;
  const valid = name.trim() !== '' && rowsValid;
  const save = (event: FormEvent) => {
    event.preventDefault();
    if (!valid) return;
    // a variable asked for but left empty, never given: nothing to keep
    const env = entries.filter((row) => row.value || mod.envSet.includes(row.name));
    configureMod(mod.id, { name: name.trim(), description: description.trim(), icon, refresh, refreshTrigger, env });
    onClose();
  };
  const Icon = MOD_ICONS[icon];
  return (
    <form className="cp-mod-form" data-drawer={drawer || undefined} onSubmit={save} aria-label={words.title(mod.name)}>
      <header className="cp-mod-form__head">
        {!drawer && <button type="button" className="cp-icon-button" aria-label={words.back} title={words.back} onClick={onClose}><BackIcon /></button>}
        <span className="cp-mod-form__badge" aria-hidden="true"><Icon /></span>
        <h3>{words.title(name.trim() || mod.name)}</h3>
        {drawer && <button type="button" className="cp-icon-button" aria-label={words.close} title={words.close} onClick={onClose}><CloseIcon /></button>}
      </header>

      <div className="cp-mod-form__content">
        <label className="cp-mod-form__field">
          <span>{words.name}</span>
          <input value={name} maxLength={MAX_MOD_NAME} required onChange={(event) => setName(event.target.value)} autoComplete="off" ref={first} />
        </label>
        <label className="cp-mod-form__field">
          <span>{words.description}</span>
          <input value={description} maxLength={MAX_MOD_DESCRIPTION} placeholder={words.descriptionPlaceholder} onChange={(event) => setDescription(event.target.value)} autoComplete="off" />
        </label>
        <div className="cp-mod-form__field" role="radiogroup" aria-label={words.icon}>
          <span aria-hidden="true">{words.icon}</span>
          <div className="cp-mod-form__icons">
            {ICON_NAMES.map((each) => {
              const Each = MOD_ICONS[each];
              return <button key={each} type="button" role="radio" className="cp-mod-form__icon" aria-checked={each === icon} aria-label={each} title={each} onClick={() => setIcon(each)}><Each /></button>;
            })}
          </div>
        </div>
        <div className="cp-mod-form__field" role="radiogroup" aria-label={words.refreshLabel}>
          <span aria-hidden="true">{words.refreshLabel}</span>
          <div className="cp-mod-form__choices" data-many>
            {MOD_REFRESH.map((seconds) => (
              <button key={seconds} type="button" role="radio" className="cp-mod-form__choice" aria-checked={seconds === refresh} onClick={() => setRefresh(seconds)}>{words.pace(seconds)}</button>
            ))}
          </div>
          <small>{refresh ? words.refreshHint(refresh) : words.refreshNever}</small>
        </div>
        <div className="cp-mod-form__field" role="radiogroup" aria-label={words.button}>
          <span aria-hidden="true">{words.button}</span>
          <div className="cp-mod-form__choices">
            <button type="button" role="radio" className="cp-mod-form__choice" aria-checked={!refreshTrigger} onClick={() => setRefreshTrigger(null)}>{words.buttonReload}</button>
            <button type="button" role="radio" className="cp-mod-form__choice" aria-checked={!!refreshTrigger} disabled={!runnable} title={runnable ? undefined : words.buttonRunNone} onClick={() => setRefreshTrigger(runnable?.id ?? null)}>
              {runnable ? words.buttonRun(runnable.name) : words.buttonRunAny}
            </button>
          </div>
          {refreshTrigger && triggers.length > 1 && (
            <select aria-label={words.buttonPick} value={refreshTrigger} onChange={(event) => setRefreshTrigger(event.target.value)}>
              {triggers.map((each) => <option key={each.id} value={each.id}>{each.name}</option>)}
            </select>
          )}
          <small>{refreshTrigger ? words.buttonRunHint : words.buttonReloadHint}</small>
        </div>
        <div className="cp-mod-form__field cp-mod-form__env">
          <span>{words.env}</span>
          <p className="cp-mod-form__note"><KeyIcon />{words.envHint}</p>
          {elsewhere?.length ? <p className="cp-keys__warning" role="status"><AlertIcon />{t.settings.keys.modUnreachable(elsewhere)}</p> : null}
          <SecretRows rows={rows} setRows={setRows} fixed={asked} kept={mod.envSet} hints={hints} addLabel={words.addVariable} focused={false} />
          {!rowsValid && <p className="cp-mod-form__error" role="alert">{words.envInvalid}</p>}
        </div>
      </div>

      <footer className="cp-mod-form__foot">
        <button type="button" className="cp-button" onClick={() => editMod(mod.id)}><SparklesIcon />{words.editWithAgent}</button>
        <span className="cp-mod-form__actions">
          <button type="button" className="cp-button" onClick={onClose}>{words.cancel}</button>
          <button type="submit" className="cp-button" data-variant="primary" disabled={!valid}>{words.save}</button>
        </span>
      </footer>
    </form>
  );
}
