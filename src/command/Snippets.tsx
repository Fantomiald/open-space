import { MAX_SNIPPET_NAME, MAX_SNIPPET_TEXT, MAX_SNIPPETS, type Snippet } from '../../shared/app-preferences.ts';
import { t } from '../i18n/index.ts';
import { CloseIcon, PlusIcon } from './Icons.tsx';

const newId = () => Array.from(crypto.getRandomValues(new Uint8Array(8)), (byte) => byte.toString(16).padStart(2, '0')).join('');

export function Snippets({ value, onChange }: { value: readonly Snippet[]; onChange: (snippets: Snippet[]) => void }) {
  const words = t.settings.prefs.rows.snippets;
  const full = value.length >= MAX_SNIPPETS;
  const update = (id: string, changes: Partial<Snippet>) => onChange(value.map((each) => (each.id === id ? { ...each, ...changes } : each)));
  return (
    <div className="cp-snippets">
      {value.map((snippet) => (
        <div key={snippet.id} className="cp-snippets__row">
          <input aria-label={words.name} value={snippet.name} maxLength={MAX_SNIPPET_NAME} placeholder={words.namePlaceholder} autoFocus={!snippet.name && !snippet.text} spellCheck={false} onChange={(e) => update(snippet.id, { name: e.target.value })} />
          <textarea aria-label={words.text} rows={2} value={snippet.text} maxLength={MAX_SNIPPET_TEXT} placeholder={words.textPlaceholder} data-command={snippet.text.startsWith('!') || undefined} onChange={(e) => update(snippet.id, { text: e.target.value })} />
          <button type="button" className="cp-icon-button" data-size="small" aria-label={words.remove(snippet.name)} title={words.remove(snippet.name)} onClick={() => onChange(value.filter((each) => each.id !== snippet.id))}><CloseIcon /></button>
        </div>
      ))}
      <div><button type="button" className="cp-button" disabled={full} title={full ? words.full : undefined} onClick={() => onChange([...value, { id: newId(), name: '', text: '' }])}><PlusIcon />{words.add}</button></div>
    </div>
  );
}
