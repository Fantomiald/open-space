import { useMemo, useState } from 'react';
import { MAX_PROJECT_SCRIPTS, MAX_SCRIPT, type ProjectScripts as Scripts } from '../../shared/app-preferences.ts';
import { isFullPath } from '../../shared/paths.ts';
import { seenRepos } from '../../shared/tag-rules.ts';
import { t } from '../i18n/index.ts';
import { folderName, homeRelative } from '../lib/format.ts';
import { useSessions } from '../state/sessions.ts';
import { CloseIcon, PlusIcon } from './Icons.tsx';

const OTHER = 'other';
type Projects = Record<string, Scripts>;

export function ProjectScripts({ value, onChange }: { value: Projects; onChange: (projects: Projects) => void }) {
  const words = t.settings.prefs.rows.projectScripts;
  const sessions = useSessions((s) => s.sessions);
  const [typing, setTyping] = useState(false);
  const [other, setOther] = useState('');
  const seen = useMemo(() => seenRepos(Object.values(sessions)).flatMap((folder) => folder.repos.map((repo) => repo.main)), [sessions]);
  const roots = Object.keys(value);
  const free = seen.filter((root) => !roots.includes(root));
  const add = (root: string) => { onChange({ ...value, [root]: { setup: '', archive: '' } }); setTyping(false); setOther(''); };
  const typed = other.trim().replace(/(.)[\\/]+$/, '$1');
  const valid = isFullPath(typed) && !roots.includes(typed);
  return (
    <div className="cp-scripts">
      {roots.map((root) => (
        <section key={root} className="cp-scripts__project" aria-label={folderName(root)}>
          <header className="cp-scripts__head">
            <strong>{folderName(root)}</strong><span title={root}>{homeRelative(root)}</span>
            <button type="button" className="cp-icon-button" data-size="small" aria-label={words.remove(folderName(root))} title={words.remove(folderName(root))} onClick={() => { const { [root]: _, ...rest } = value; onChange(rest); }}><CloseIcon /></button>
          </header>
          {(['setup', 'archive'] as const).map((which) => (
            <label key={which} className="cp-scripts__field">
              <span>{words[which]}</span>
              <textarea rows={1} maxLength={MAX_SCRIPT} value={value[root]![which]} placeholder={which === 'setup' ? words.setupPlaceholder : words.archivePlaceholder} spellCheck={false} autoCapitalize="none" onChange={(e) => onChange({ ...value, [root]: { ...value[root]!, [which]: e.target.value } })} />
            </label>
          ))}
        </section>
      ))}
      {roots.length < MAX_PROJECT_SCRIPTS && (
        <div className="cp-scripts__add">
          {typing || !free.length ? (
            <>
              <input aria-label={words.other} value={other} placeholder={words.other} spellCheck={false} autoCapitalize="none" autoFocus={typing} onChange={(e) => setOther(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && valid) { e.preventDefault(); add(typed); } }} />
              <button type="button" className="cp-button" disabled={!valid} onClick={() => add(typed)}><PlusIcon />{words.add}</button>
              {typed.length > 2 && !isFullPath(typed) && <span className="cp-prefs__row-hint">{words.invalid}</span>}
            </>
          ) : (
            <select aria-label={words.add} value="" onChange={(e) => { if (e.target.value === OTHER) setTyping(true); else if (e.target.value) add(e.target.value); }}>
              <option value="">{words.pick}</option>
              {free.map((root) => <option key={root} value={root}>{homeRelative(root)}</option>)}
              <option value={OTHER}>{words.other}</option>
            </select>
          )}
        </div>
      )}
    </div>
  );
}
