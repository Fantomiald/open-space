import { useState, type FormEvent } from 'react';
import { isServerName, serverUrl } from '../../shared/tools.ts';
import { isOwnServer } from '../../shared/triggers.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { Modal } from './Modal.tsx';

const NO_SERVERS: readonly { name: string }[] = [];

export function ServerDialog({ query, onClose, onAdded }: { query: string; onClose: () => void; onAdded: (name: string) => void }) {
  const servers = useSessions((s) => s.tools?.servers ?? NO_SERVERS);
  const connected = useSessions((s) => s.tools?.connected ?? NO_SERVERS);
  const [name, setName] = useState(() => query.trim().toLowerCase().replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, ''));
  const [url, setUrl] = useState('');
  const [tried, setTried] = useState(false);
  const words = t.addons.server;
  const wanted = name.trim(), address = serverUrl(url);
  const badName = !isServerName(wanted) ? words.badName : isOwnServer(wanted) ? words.reserved : [...servers, ...connected].some((server) => server.name === wanted) ? words.taken : null;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setTried(true);
    if (badName || !address || !useSessions.getState().send({ t: 'addServer', name: wanted, url: address })) return;
    onAdded(wanted);
  };
  return (
    <Modal title={words.title} onClose={onClose}>
      <form className="cp-form" onSubmit={submit} noValidate>
        <p className="cp-addons__note">{words.intro}</p>
        <label>
          {words.name}
          <input value={name} maxLength={64} placeholder={words.nameExample} spellCheck={false} autoCapitalize="off" autoComplete="off" data-autofocus aria-invalid={(tried && !!badName) || undefined} onChange={(event) => setName(event.target.value.replace(/\s/g, '-'))} />
          {tried && badName && <small className="cp-addons__error" role="alert">{badName}</small>}
        </label>
        <label>
          {words.url}
          <input value={url} inputMode="url" placeholder={words.urlExample} spellCheck={false} autoCapitalize="off" autoComplete="off" aria-invalid={(tried && !address) || undefined} onChange={(event) => setUrl(event.target.value)} />
          {tried && !address && <small className="cp-addons__error" role="alert">{words.badUrl}</small>}
        </label>
        <div className="cp-form__actions">
          <button type="button" className="cp-button" data-variant="quiet" onClick={onClose}>{words.cancel}</button>
          <button type="submit" className="cp-button" data-variant="primary">{words.add}</button>
        </div>
      </form>
    </Modal>
  );
}
