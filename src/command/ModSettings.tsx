import { type ReactNode, useEffect, useRef, useState, type FormEvent } from 'react';
import { isPhone } from '../lib/phone.ts';
import { MAX_MOD_DESCRIPTION, MAX_MOD_NAME, MAX_RAIL_MODS, MOD_REFRESH, type ModIcon, type ModInfo, toolOfMod } from '../../shared/mods.ts';
import { isSecretName, type SecretEntry } from '../../shared/secrets.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, KeyIcon, SparklesIcon } from './Icons.tsx';
import { useModAccount } from './ModConnect.tsx';
import { ModFilesField } from './ModFiles.tsx';
import { SecretRows } from './SecretPrompt.tsx';
import { ModIconPicker } from './ModIconPicker.tsx';
import { hasLogo, ModLogo, originOf } from './ModLogo.tsx';
import { PanelHead, PanelPart, PanelTitle } from './Place.tsx';
import { Switch } from './Switch.tsx';
import { useCanSet } from './useCan.ts';

const withValue = (rows: readonly SecretEntry[]) => rows.map((row) => ({ name: row.name.trim(), value: row.value })).filter((row) => row.name);

export function ModSettingsView({ mod, onClose }: { mod: ModInfo; onClose: () => void }) {
  const { configureMod, editMod, disconnectMod, openModConnect } = useSessions.getState();
  const first = useRef<HTMLInputElement>(null);
  useEffect(() => { if (!isPhone()) first.current?.focus({ preventScroll: true }); }, []);
  const words = t.mods.settingsView;
  const account = useModAccount(mod);
  const [tab, setTab] = useState<'overview' | 'advanced'>('overview');
  const [name, setName] = useState(mod.name);
  const [description, setDescription] = useState(mod.description);
  const [icon, setIcon] = useState<ModIcon>(mod.icon);
  const [logo, setLogo] = useState(mod.logo);
  const [refresh, setRefresh] = useState(mod.refresh);
  const triggers = useSessions((s) => s.triggers.triggers);
  // one gone since it was chosen: the button only reloads
  const [refreshTrigger, setRefreshTrigger] = useState(triggers.some((each) => each.id === mod.refreshTrigger) ? mod.refreshTrigger : null);
  const linked = triggers.find((each) => each.id === refreshTrigger) ?? triggers.find((each) => each.id === mod.refreshTrigger) ?? triggers.find((each) => each.id === mod.trigger);
  // what its service asks for is given in the dialog that connects it
  const needs = mod.connection ? [] : mod.env;
  const asked = needs.map((need) => need.name);
  const elsewhere = useSessions((s) => s.keys.unreachable?.mods[mod.id]);
  const [rows, setRows] = useState<SecretEntry[]>(() => {
    const names = [...asked, ...mod.envSet.filter((each) => !mod.env.some((need) => need.name === each))];
    return names.length ? names.map((each) => ({ name: each, value: '' })) : [{ name: '', value: '' }];
  });
  const hints = Object.fromEntries(needs.filter((need) => need.label).map((need) => [need.name, need.label]));
  const hasVariables = !mod.catalog || rows.some((row) => row.name);
  const entries = withValue(rows);
  const names = entries.map((row) => row.name);
  const rowsValid = entries.every((row) => isSecretName(row.name)) && new Set(names).size === names.length;
  const valid = name.trim() !== '' && rowsValid;
  const save = (event: FormEvent) => {
    event.preventDefault();
    if (!valid) return;
    // a variable asked for but left empty, never given: nothing to keep
    const env = entries.filter((row) => row.value || mod.envSet.includes(row.name));
    const served = mod.connection ? mod.env.filter((need) => mod.envSet.includes(need.name)).map((need) => ({ name: need.name, value: '' })) : [];
    configureMod(mod.id, { name: name.trim(), description: description.trim(), icon, ...(hasLogo(mod) ? {} : { logo }), refresh, refreshTrigger, env: [...env, ...served] });
    onClose();
  };
  return (
    <form className="cp-mod-form" onSubmit={save} aria-label={words.title(mod.name)}>
      <PanelHead onClose={onClose}>
        <button type="button" className="cp-button" onClick={() => editMod(mod.id)}><SparklesIcon />{words.editWithAgent}</button>
        <button type="submit" className="cp-button" data-variant="primary" disabled={!valid}>{words.save}</button>
      </PanelHead>
      <PanelTitle mark={<ModLogo official={originOf({ ...mod, logo })} icon={icon} chosen={logo} />} name={name.trim() || mod.name} note={description.trim()} />
      <div className="cp-mod-form__tabs">
        <div className="cp-segmented" role="tablist" aria-label={words.title(mod.name)}>
          {(['overview', 'advanced'] as const).map((each) => <button key={each} type="button" role="tab" aria-selected={tab === each} data-warn={(each === 'advanced' && !rowsValid) || undefined} onClick={() => setTab(each)}>{words.tabs[each]}</button>)}
        </div>
      </div>
      <div className="cp-slide__body">
        <div hidden={tab !== 'overview'}>
        <Where mod={mod} />
        {mod.connection && (
          <PanelPart title={t.mods.connect.row}>
            <div className="cp-block">
              <SettingRow title={t.mods.connect.services[mod.connection]} hint={!mod.connected ? t.mods.connect.disconnected : mod.uses ? account ?? '' : t.mods.connect.keyed}>
                {!mod.connected && <button type="button" className="cp-button" onClick={() => openModConnect(mod.id)}>{t.mods.connect.connect}</button>}
                {mod.connected && toolOfMod(mod) && <button type="button" className="cp-button" onClick={() => openModConnect(mod.id)}>{t.mods.connect.change}</button>}
                {mod.connected && <button type="button" className="cp-button" data-variant="quiet" onClick={() => disconnectMod(mod.id)}>{t.mods.connect.disconnect}</button>}
              </SettingRow>
            </div>
          </PanelPart>
        )}
        <ModFilesField mod={mod} />
        <PanelPart title={words.look}>
          <div className="cp-mod-form__fields">
            <label className="cp-field">
              <span>{words.name}</span>
              <input value={name} maxLength={MAX_MOD_NAME} required onChange={(event) => setName(event.target.value)} autoComplete="off" ref={first} />
            </label>
            <label className="cp-field">
              <span>{words.description}</span>
              <input value={description} maxLength={MAX_MOD_DESCRIPTION} placeholder={words.descriptionPlaceholder} onChange={(event) => setDescription(event.target.value)} autoComplete="off" />
            </label>
            {!hasLogo(mod) && <ModIconPicker icon={icon} logo={logo} onPick={(picked) => { setIcon(picked.icon); setLogo(picked.logo); }} />}
          </div>
        </PanelPart>
        </div>
        <div hidden={tab !== 'advanced'}>
        <PanelPart title={words.refresh}>
          <div className="cp-mod-form__fields">
            <label className="cp-field">
              <span>{words.refreshLabel}</span>
              <select value={refresh} onChange={(event) => setRefresh(Number(event.target.value) as ModInfo['refresh'])}>
                {MOD_REFRESH.map((seconds) => <option key={seconds} value={seconds}>{words.pace(seconds)}</option>)}
              </select>
              <small>{refresh ? words.refreshHint(refresh) : words.refreshNever}</small>
            </label>
            {linked && (
              <div className="cp-field" role="group" aria-label={words.button}>
                <span aria-hidden="true">{words.button}</span>
                <div className="cp-segmented" role="radiogroup" aria-label={words.button}>
                  <button type="button" role="radio" aria-checked={!refreshTrigger} onClick={() => setRefreshTrigger(null)}>{words.buttonReload}</button>
                  <button type="button" role="radio" aria-checked={!!refreshTrigger} onClick={() => setRefreshTrigger(linked.id)}>{words.buttonRun(linked.name)}</button>
                </div>
                {refreshTrigger && triggers.length > 1 && (
                  <select aria-label={words.buttonPick} value={refreshTrigger} onChange={(event) => setRefreshTrigger(event.target.value)}>
                    {triggers.map((each) => <option key={each.id} value={each.id}>{each.name}</option>)}
                  </select>
                )}
                <small>{refreshTrigger ? words.buttonRunHint : words.buttonReloadHint}</small>
              </div>
            )}
          </div>
        </PanelPart>
        {hasVariables && (
          <PanelPart title={words.env}>
            <p className="cp-note"><KeyIcon />{words.envHint}</p>
            {elsewhere?.length ? <p className="cp-keys__warning" role="status"><AlertIcon />{t.settings.keys.modUnreachable(elsewhere)}</p> : null}
            <SecretRows rows={rows} setRows={setRows} fixed={asked} kept={mod.envSet} hints={hints} addLabel={words.addVariable} focused={false} />
            {!rowsValid && <p data-tone="error" role="alert">{words.envInvalid}</p>}
          </PanelPart>
        )}
        </div>
      </div>
    </form>
  );
}

function SettingRow({ title, hint, children }: { title: string; hint: string; children: ReactNode }) {
  return (
    <div className="cp-row">
      <span className="cp-row__text"><span className="cp-row__title">{title}</span><span className="cp-row__hint">{hint}</span></span>
      <span className="cp-row__control">{children}</span>
    </div>
  );
}

const NO_PINS: readonly string[] = [];

/** Where a mod shows besides its page: what is turned here is done at once. */
function Where({ mod }: { mod: ModInfo }) {
  const words = t.mods.settingsView;
  const pins = useSessions((s) => s.preferences.railMods ?? NO_PINS);
  const listed = useSessions((s) => s.mods);
  const isOpen = useSessions((s) => s.modPage !== mod.id && s.openMods.includes(mod.id));
  const pinnable = useCanSet('railMods');
  const { openMod, closeMod, setPreferences } = useSessions.getState();
  const known = pins.filter((id) => listed?.some((each) => each.id === id));
  const pinned = known.includes(mod.id), full = !pinned && known.length >= MAX_RAIL_MODS;
  return (
    <PanelPart title={words.where}>
      <div className="cp-block">
        {pinnable && (
          <SettingRow title={words.rail} hint={full ? t.mods.railFull(MAX_RAIL_MODS) : words.railHint}>
            <Switch checked={pinned} disabled={full} label={words.rail} onChange={(on) => setPreferences({ railMods: on ? [...known, mod.id] : known.filter((id) => id !== mod.id) })} />
          </SettingRow>
        )}
        <SettingRow title={words.floating} hint={words.floatingHint}>
          <Switch checked={isOpen} label={words.floating} onChange={(on) => (on ? openMod(mod.id) : closeMod(mod.id))} />
        </SettingRow>
      </div>
    </PanelPart>
  );
}
