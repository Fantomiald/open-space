import { useEffect, useRef, useState, type FormEvent } from 'react';
import { isPhone } from '../lib/phone.ts';
import { MAX_MOD_DESCRIPTION, MAX_MOD_NAME, MOD_ICONS as ICON_NAMES, MOD_REFRESH, type ModIcon, type ModInfo, toolOfMod } from '../../shared/mods.ts';
import { isSecretName, type SecretEntry } from '../../shared/secrets.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, CloseIcon, KeyIcon, MOD_ICONS, SparklesIcon } from './Icons.tsx';
import { useModAccount } from './ModConnect.tsx';
import { SecretRows } from './SecretPrompt.tsx';
import { hasLogo, ModMark } from './ModLogo.tsx';

const withValue = (rows: readonly SecretEntry[]) => rows.map((row) => ({ name: row.name.trim(), value: row.value })).filter((row) => row.name);

export function ModSettingsView({ mod, onClose }: { mod: ModInfo; onClose: () => void }) {
  const { configureMod, editMod, disconnectMod, openModConnect } = useSessions.getState();
  const first = useRef<HTMLInputElement>(null);
  useEffect(() => { if (!isPhone()) first.current?.focus(); }, []);
  const words = t.mods.settingsView;
  const account = useModAccount(mod);
  const [name, setName] = useState(mod.name);
  const [description, setDescription] = useState(mod.description);
  const [icon, setIcon] = useState<ModIcon>(mod.icon);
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
    configureMod(mod.id, { name: name.trim(), description: description.trim(), icon, refresh, refreshTrigger, env: [...env, ...served] });
    onClose();
  };
  return (
    <form className="cp-mod-form" onSubmit={save} aria-label={words.title(mod.name)}>
      <header className="cp-mod-form__head">
        <span className="cp-mod-form__badge" aria-hidden="true"><ModMark mod={{ catalog: mod.catalog, icon }} /></span>
        <h3>{words.title(name.trim() || mod.name)}</h3>
        <button type="button" className="cp-icon-button" aria-label={words.close} title={words.close} onClick={onClose}><CloseIcon /></button>
      </header>

      <div className="cp-mod-form__content">
        {mod.connection && (
          <div className="cp-mod-form__field">
            <span>{t.mods.connect.row}</span>
            <div className="cp-mod-connect__row">
              <span>{t.mods.connect.services[mod.connection]}<small>{!mod.connected ? t.mods.connect.disconnected : mod.uses ? account : t.mods.connect.keyed}</small></span>
              {mod.connected
                ? (
                  <span className="cp-mod-connect__acts">
                    {toolOfMod(mod) && <button type="button" className="cp-button" data-size="small" onClick={() => openModConnect(mod.id)}>{t.mods.connect.change}</button>}
                    <button type="button" className="cp-button" data-variant="quiet" data-size="small" onClick={() => disconnectMod(mod.id)}>{t.mods.connect.disconnect}</button>
                  </span>
                )
                : <button type="button" className="cp-button" data-size="small" onClick={() => openModConnect(mod.id)}>{t.mods.connect.connect}</button>}
            </div>
          </div>
        )}
        <label className="cp-mod-form__field">
          <span>{words.name}</span>
          <input value={name} maxLength={MAX_MOD_NAME} required onChange={(event) => setName(event.target.value)} autoComplete="off" ref={first} />
        </label>
        <label className="cp-mod-form__field">
          <span>{words.description}</span>
          <input value={description} maxLength={MAX_MOD_DESCRIPTION} placeholder={words.descriptionPlaceholder} onChange={(event) => setDescription(event.target.value)} autoComplete="off" />
        </label>
        {!hasLogo(mod) && <div className="cp-mod-form__field" role="radiogroup" aria-label={words.icon}>
          <span aria-hidden="true">{words.icon}</span>
          <div className="cp-mod-form__icons">
            {ICON_NAMES.map((each) => {
              const Each = MOD_ICONS[each];
              return <button key={each} type="button" role="radio" className="cp-mod-form__icon" aria-checked={each === icon} aria-label={each} title={each} onClick={() => setIcon(each)}><Each /></button>;
            })}
          </div>
        </div>}
        <div className="cp-mod-form__field" role="radiogroup" aria-label={words.refreshLabel}>
          <span aria-hidden="true">{words.refreshLabel}</span>
          <div className="cp-mod-form__choices" data-many>
            {MOD_REFRESH.map((seconds) => (
              <button key={seconds} type="button" role="radio" className="cp-mod-form__choice" aria-checked={seconds === refresh} onClick={() => setRefresh(seconds)}>{words.pace(seconds)}</button>
            ))}
          </div>
          <small>{refresh ? words.refreshHint(refresh) : words.refreshNever}</small>
        </div>
        {linked && <div className="cp-mod-form__field" role="radiogroup" aria-label={words.button}>
          <span aria-hidden="true">{words.button}</span>
          <div className="cp-mod-form__choices">
            <button type="button" role="radio" className="cp-mod-form__choice" aria-checked={!refreshTrigger} onClick={() => setRefreshTrigger(null)}>{words.buttonReload}</button>
            <button type="button" role="radio" className="cp-mod-form__choice" aria-checked={!!refreshTrigger} onClick={() => setRefreshTrigger(linked.id)}>
              {words.buttonRun(linked.name)}
            </button>
          </div>
          {refreshTrigger && triggers.length > 1 && (
            <select aria-label={words.buttonPick} value={refreshTrigger} onChange={(event) => setRefreshTrigger(event.target.value)}>
              {triggers.map((each) => <option key={each.id} value={each.id}>{each.name}</option>)}
            </select>
          )}
          <small>{refreshTrigger ? words.buttonRunHint : words.buttonReloadHint}</small>
        </div>}
        {hasVariables && (
          <div className="cp-mod-form__field cp-mod-form__env">
            <span>{words.env}</span>
            <p className="cp-mod-form__note"><KeyIcon />{words.envHint}</p>
            {elsewhere?.length ? <p className="cp-keys__warning" role="status"><AlertIcon />{t.settings.keys.modUnreachable(elsewhere)}</p> : null}
            <SecretRows rows={rows} setRows={setRows} fixed={asked} kept={mod.envSet} hints={hints} addLabel={words.addVariable} focused={false} />
            {!rowsValid && <p className="cp-mod-form__error" role="alert">{words.envInvalid}</p>}
          </div>
        )}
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
