import { useState, type FormEvent } from 'react';
import { MAX_CUSTOM_COMMAND, parseCustomCommand } from '../../shared/custom-command.ts';
import { isHeaderName, isServerName, serverUrl } from '../../shared/tools.ts';
import { isOwnServer } from '../../shared/triggers.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { commandError } from './AgentCatalog.tsx';
import { Modal } from './Modal.tsx';

const NO_SERVERS: readonly { name: string }[] = [];

export function ServerDialog({ query, onClose, onAdded }: { query: string; onClose: () => void; onAdded: (name: string) => void }) {
  const servers = useSessions((s) => s.tools?.servers ?? NO_SERVERS);
  const connected = useSessions((s) => s.tools?.connected ?? NO_SERVERS);
  const [name, setName] = useState(() => query.trim().toLowerCase().replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, ''));
  const [url, setUrl] = useState('');
  const [way, setWay] = useState<'address' | 'command'>('address');
  const [key, setKey] = useState('');
  const [header, setHeader] = useState('');
  const [command, setCommand] = useState('');
  const [tried, setTried] = useState(false);
  const words = t.addons.server;
  const wanted = name.trim(), address = serverUrl(url);
  const badName = !isServerName(wanted) ? words.badName : isOwnServer(wanted) ? words.reserved : [...servers, ...connected].some((server) => server.name === wanted) ? words.taken : null;
  const parsed = parseCustomCommand(command);
  const badHeader = !!header.trim() && !isHeaderName(header.trim());
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setTried(true);
    if (badName) return;
    const { send } = useSessions.getState();
    if (way === 'command') {
      if (!parsed.ok || !send({ t: 'addCommand', name: wanted, command: command.trim() })) return;
    } else if (!address || badHeader || !send({ t: 'addServer', name: wanted, url: address, ...(key.trim() && { key: key.trim(), ...(header.trim() && { header: header.trim() }) }) })) return;
    onAdded(wanted);
  };
  return (
    <Modal title={words.title} onClose={onClose}>
      <form className="cp-form" onSubmit={submit} noValidate>
        {way === 'address' && <p className="cp-addons__note">{words.intro}</p>}
        <label>
          {words.name}
          <input value={name} maxLength={64} placeholder={words.nameExample} spellCheck={false} autoCapitalize="off" autoComplete="off" data-autofocus aria-invalid={(tried && !!badName) || undefined} onChange={(event) => setName(event.target.value.replace(/\s/g, '-'))} />
          {tried && badName && <small className="cp-addons__error" role="alert">{badName}</small>}
        </label>
        <div className="cp-segmented" role="radiogroup" aria-label={words.ways}>
          {(['address', 'command'] as const).map((each) => <button key={each} type="button" role="radio" aria-checked={way === each} onClick={() => { setWay(each); setTried(false); }}>{words.way[each]}</button>)}
        </div>
        {way === 'command' ? (
          <label>
            {words.command}
            <input className="cp-agent-sheet__command" value={command} maxLength={MAX_CUSTOM_COMMAND} placeholder={words.commandExample} spellCheck={false} autoCapitalize="off" autoComplete="off" aria-invalid={(tried && !parsed.ok) || undefined} onChange={(event) => setCommand(event.target.value)} />
            {tried && !parsed.ok ? <small className="cp-addons__error" role="alert">{commandError(parsed.error)}</small> : <small className="cp-muted">{words.commandHint}</small>}
          </label>
        ) : <>
        <label>
          {words.url}
          <input value={url} inputMode="url" placeholder={words.urlExample} spellCheck={false} autoCapitalize="off" autoComplete="off" aria-invalid={(tried && !address) || undefined} onChange={(event) => setUrl(event.target.value)} />
          {tried && !address && <small className="cp-addons__error" role="alert">{words.badUrl}</small>}
        </label>
        <label>
          {words.key}
          <input type="password" value={key} maxLength={500} autoComplete="off" onChange={(event) => setKey(event.target.value)} />
          <small className="cp-muted">{words.keyHint}</small>
        </label>
        {key.trim() && (
          <label>
            {words.header}
            <input value={header} maxLength={100} placeholder="Authorization" spellCheck={false} autoCapitalize="off" autoComplete="off" aria-invalid={(tried && badHeader) || undefined} onChange={(event) => setHeader(event.target.value)} />
            {tried && badHeader ? <small className="cp-addons__error" role="alert">{words.badHeader}</small> : <small className="cp-muted">{words.headerHint}</small>}
          </label>
        )}
        </>}
        <div className="cp-form__actions">
          <button type="button" className="cp-button" data-variant="quiet" onClick={onClose}>{words.cancel}</button>
          <button type="submit" className="cp-button" data-variant="primary">{words.add}</button>
        </div>
      </form>
    </Modal>
  );
}
