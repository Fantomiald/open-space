import { useState } from 'react';
import { isFullPath } from '../../shared/paths.ts';
import { homeRelative } from '../lib/format.ts';
import { LANGUAGES, type Language } from '../../shared/i18n.ts';
import { PERMISSION_MODES, type Preferences, type RootSuggestion } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { modeLabel, models } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';

/**
 * The folders sessions may run in: the suggested ones and those already chosen, checked or not, plus any folder typed in
 * full; and the default one. Shown read-only when OFFICE_ROOTS sets them. At the first start and in the settings.
 */
export function FoldersPicker({ roots, onRoots, defaultFolder, onDefaultFolder, suggestions, locked, withDefault = true }: {
  roots: string[]; onRoots: (roots: string[]) => void; defaultFolder: string; onDefaultFolder: (folder: string) => void;
  suggestions: RootSuggestion[] | null; locked: boolean;
  /** the default folder's field below the list (the settings show it as a row of its own) */
  withDefault?: boolean;
}) {
  const [other, setOther] = useState('');
  const [pickFailed, setPickFailed] = useState(false);
  const nativePicker = window.openSpaceDesktop?.pickFolder ? { pickFolder: window.openSpaceDesktop.pickFolder } : undefined;
  const addFolder = (folder: string) => { if (!roots.includes(folder)) onRoots([...roots, folder]); };
  const browse = async () => {
    setPickFailed(false);
    try {
      const folder = await nativePicker?.pickFolder();
      if (folder) addFolder(folder);
    } catch { setPickFailed(true); }
  };
  const toggle = (folder: string) => onRoots(roots.includes(folder) ? roots.filter((root) => root !== folder) : [...roots, folder]);
  const add = () => {
    // a trailing separator would make the same folder twice; a drive root or "/" keeps its own
    const folder = other.trim().replace(/(?<=[^\\/:])[\\/]+$/, '');
    if (!isFullPath(folder)) return;
    addFolder(folder);
    setOther('');
  };
  const listed = [...(suggestions ?? []).map((folder) => folder.path), ...roots.filter((root) => !suggestions?.some((folder) => folder.path === root))];
  return (
    <>
      {locked ? (
        <p>{t.settings.folders.lockedBy}<code>OFFICE_ROOTS</code>{t.settings.folders.lockedList(roots.map(homeRelative).join(', '))}</p>
      ) : (
        <>
          <ul className="cp-onboarding__folders">
            {listed.map((folder) => {
              const projects = suggestions?.find((suggestion) => suggestion.path === folder)?.projects;
              return (
                <li key={folder}>
                  <label>
                    <input type="checkbox" checked={roots.includes(folder)} onChange={() => toggle(folder)} />
                    <span className="cp-onboarding__folder" title={folder}>{homeRelative(folder)}</span>
                    <span className="cp-muted">{projects === undefined ? t.settings.folders.added : projects < 0 ? t.settings.folders.notLookedInto : t.settings.folders.projects(projects)}</span>
                  </label>
                </li>
              );
            })}
            {suggestions === null && <li className="cp-muted">{t.settings.folders.searching}</li>}
          </ul>
          <div className="cp-onboarding__other">
            <input value={other} onChange={(e) => setOther(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); add(); } }} placeholder={t.settings.folders.otherPlaceholder} aria-label={t.settings.folders.otherLabel} />
            {nativePicker && <button type="button" className="cp-button" onClick={() => { void browse(); }}>{t.settings.folders.browse}</button>}
            <button type="button" className="cp-button" disabled={!isFullPath(other.trim())} onClick={add}>{t.settings.folders.add}</button>
          </div>
          {pickFailed && <p className="cp-detail__error" role="alert">{t.settings.folders.browseFailed}</p>}
        </>
      )}
      {withDefault && roots.length > 1 && (
        <label className="cp-onboarding__field">
          <span>{t.settings.folders.defaultFolder}</span>
          <select value={roots.includes(defaultFolder) ? defaultFolder : roots[0]} onChange={(e) => onDefaultFolder(e.target.value)}>
            {roots.map((root) => <option key={root} value={root}>{homeRelative(root)}</option>)}
          </select>
        </label>
      )}
    </>
  );
}

type Habits = Pick<Preferences, 'model' | 'permissionMode' | 'notifications' | 'agentNote'>;


/** How the user likes to work: default model and permissions, sound, notifications, festivals, a note for every agent. */
export function HabitsFields({ habits, onHabits }: { habits: Habits; onHabits: (habits: Habits) => void }) {
  const sound = useSessions((s) => s.sound);
  const toggleSound = useSessions((s) => s.toggleSound);
  return (
    <>
      <div className="cp-onboarding__grid">
        <label className="cp-onboarding__field">
          <span>{t.settings.habits.model}</span>
          <select value={habits.model} onChange={(e) => onHabits({ ...habits, model: e.target.value })}>
            {models().map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        </label>
        <label className="cp-onboarding__field">
          <span>{t.settings.habits.permissions}</span>
          <select value={habits.permissionMode} onChange={(e) => onHabits({ ...habits, permissionMode: e.target.value as Preferences['permissionMode'] })}>
            {PERMISSION_MODES.map((mode) => <option key={mode} value={mode}>{modeLabel(mode)}</option>)}
          </select>
        </label>
      </div>
      <label className="cp-crew__check"><input type="checkbox" checked={sound} onChange={toggleSound} /> {t.settings.habits.sound}</label>
      <label className="cp-crew__check"><input type="checkbox" checked={habits.notifications} onChange={(e) => onHabits({ ...habits, notifications: e.target.checked })} /> {t.settings.habits.notifications}</label>
      <label className="cp-onboarding__field">
        <span>{t.settings.habits.agentNote} <small className="cp-muted">{t.settings.habits.agentNoteHint}</small></span>
        <textarea rows={2} maxLength={600} value={habits.agentNote} onChange={(e) => onHabits({ ...habits, agentNote: e.target.value })} placeholder={t.settings.habits.agentNotePlaceholder} />
      </label>
    </>
  );
}

/** Each language written in itself, so it can be found whatever the page is shown in. */
export const LANGUAGE_NAMES: Record<Language, string> = { fr: 'Français', en: 'English' };

/** The language of the page, of the server's messages and of new agents' instructions. */
export function LanguagePicker({ language, onLanguage }: { language: Language; onLanguage: (language: Language) => void }) {
  return (
    <label className="cp-onboarding__field">
      <span>{t.settings.language}</span>
      <select value={language} onChange={(e) => onLanguage(e.target.value as Language)}>
        {LANGUAGES.map((option) => <option key={option} value={option} lang={option}>{LANGUAGE_NAMES[option]}</option>)}
      </select>
    </label>
  );
}

