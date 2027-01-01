import { type FormEvent, useCallback, useEffect, useRef, useState } from 'react';
import { MAX_MOD_REQUEST } from '../../shared/mods.ts';
import { t } from '../i18n/index.ts';
import { can } from '../state/scope.ts';
import { useSessions, type AddonsPage as Page } from '../state/sessions.ts';
import { CreateButton } from './Group.tsx';
import { ModSettingsView } from './ModSettings.tsx';
import { ModsTab } from './ModsTab.tsx';
import { PanelHead, PanelPart, PanelTitle, Place } from './Place.tsx';
import { type Found, ServerPanel } from './ServerDialog.tsx';
import { ToolPanel } from './ToolPanel.tsx';
import { ToolsTab } from './ToolsTab.tsx';
import { useCan } from './useCan.ts';

export const AddonsPage = ({ page }: { page: Page }) => (page === 'tools' ? <ToolsPage /> : <ModsPage />);

function ToolsPage() {
  const live = useSessions((s) => s.connection === 'live');
  const accounts = useSessions((s) => s.accounts.length);
  const [opened, setOpened] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [adding, setAdding] = useState<Found | null>(null);
  const search = useRef<HTMLInputElement>(null);
  const words = t.addons;
  const close = useCallback(() => { setOpened(null); setAdding(null); }, []);
  const open = (key: string) => { setAdding(null); setOpened(key); };
  const add = (found: Found = { name: query }) => { setOpened(null); setAdding(found); };
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== '/' || event.metaKey || event.ctrlKey || event.altKey || document.querySelector('dialog[open]')) return;
      if (event.target instanceof HTMLElement && (event.target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(event.target.tagName))) return;
      event.preventDefault();
      search.current?.focus();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  useEffect(() => {
    const { scope, send } = useSessions.getState();
    if (live && can(scope, 'tools')) { send({ t: 'tools' }); send({ t: 'forges' }); }
  }, [live, accounts]);
  return (
    <Place
      title={words.toolsTitle} note={words.tools.intro}
      action={<CreateButton label={words.addServer} title={words.server.title} onClick={() => add()} />}
      panel={adding ? <ServerPanel found={adding} onClose={close} onAdded={(name) => { setQuery(''); open(`server:${name}`); }} /> : opened && <ToolPanel key={opened} opened={opened} onClose={close} />} onClosePanel={close}
    >
      <ToolsTab query={query} search={search} onQuery={setQuery} open={opened} onOpen={open} onNext={() => search.current?.focus()} onAdd={add} />
    </Place>
  );
}

function ModsPage() {
  const mod = useSessions((s) => s.mods?.find((each) => each.id === s.modSettings));
  const connected = useSessions((s) => s.connection === 'live' && !!s.mods?.some((each) => each.uses));
  const creates = useCan('createMod');
  const [making, setMaking] = useState(false);
  const close = useCallback(() => { setMaking(false); useSessions.getState().openModSettings(null); }, []);
  useEffect(() => {
    const { scope, send } = useSessions.getState();
    if (connected && can(scope, 'tools')) send({ t: 'tools', list: true });
  }, [connected]);
  return (
    <Place
      title={t.addons.modsTitle} note={creates ? t.addons.mods.intro : t.addons.mods.fromComputer}
      action={creates && <CreateButton label={t.addons.mods.create} onClick={() => { close(); setMaking(true); }} />}
      panel={mod ? <ModSettingsView key={mod.id} mod={mod} onClose={close} /> : making && <NewModPanel onClose={close} />} onClosePanel={close}
    >
      <ModsTab />
    </Place>
  );
}

/** Where a mod is asked for at length; the field of the page does for a line. */
function NewModPanel({ onClose }: { onClose: () => void }) {
  const [request, setRequest] = useState('');
  const words = t.addons.mods;
  const ask = (event: FormEvent) => {
    event.preventDefault();
    if (request.trim() && useSessions.getState().describeMod(request.trim())) onClose();
  };
  return (
    <form className="cp-mod-form" onSubmit={ask} aria-label={words.create}>
      <PanelHead onClose={onClose}>
        <button type="button" className="cp-button" data-variant="quiet" onClick={onClose}>{words.cancel}</button>
        <button type="submit" className="cp-button" data-variant="primary" disabled={!request.trim()}>{words.describe.send}</button>
      </PanelHead>
      <PanelTitle name={words.create} note={words.createNote} />
      <div className="cp-slide__body">
        <PanelPart title={words.wanted}>
          <textarea className="cp-mod-form__wanted" value={request} rows={6} maxLength={MAX_MOD_REQUEST} placeholder={words.wantedExample} aria-label={words.wanted} autoFocus onChange={(event) => setRequest(event.target.value)} />
        </PanelPart>
      </div>
    </form>
  );
}
