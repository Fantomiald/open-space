import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { can } from '../state/scope.ts';
import { useSessions, type AddonsPage as Page } from '../state/sessions.ts';
import { CreateButton, SheetHead } from './Group.tsx';
import { ModSettingsView } from './ModSettings.tsx';
import { ModsTab } from './ModsTab.tsx';
import { SearchField } from './SearchField.tsx';
import { ServerDialog } from './ServerDialog.tsx';
import { ToolPanel } from './ToolPanel.tsx';
import { ToolsTab } from './ToolsTab.tsx';
import { useCan } from './useCan.ts';

export const AddonsPage = ({ page }: { page: Page }) => (page === 'tools' ? <ToolsPage /> : <ModsPage />);

function ToolsPage() {
  const live = useSessions((s) => s.connection === 'live');
  const accounts = useSessions((s) => s.accounts.length);
  const [opened, setOpened] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [adding, setAdding] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  const words = t.addons;
  const close = useCallback(() => setOpened(null), []);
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
    <Shell
      title={words.toolsTitle} note={words.tools.intro}
      action={<><SearchField ref={search} label={words.tools.search} value={query} onChange={setQuery} /><CreateButton label={words.addServer} title={words.server.title} onClick={() => setAdding(true)} /></>}
      panel={opened && <ToolPanel key={opened} opened={opened} onClose={close} />} onClosePanel={close}
    >
      <ToolsTab query={query} open={opened} onOpen={setOpened} onAdd={() => setAdding(true)} onNext={() => search.current?.focus()} />
      {adding && <ServerDialog query={query} onClose={() => setAdding(false)} onAdded={(name) => { setAdding(false); setQuery(''); setOpened(`server:${name}`); }} />}
    </Shell>
  );
}

function ModsPage() {
  const mod = useSessions((s) => s.mods?.find((each) => each.id === s.modSettings));
  const connected = useSessions((s) => s.connection === 'live' && !!s.mods?.some((each) => each.uses));
  const creates = useCan('createMod');
  const close = useCallback(() => useSessions.getState().openModSettings(null), []);
  useEffect(() => {
    const { scope, send } = useSessions.getState();
    if (connected && can(scope, 'tools')) send({ t: 'tools', list: true });
  }, [connected]);
  return (
    <Shell title={t.addons.modsTitle} note={creates ? t.addons.mods.intro : t.addons.mods.fromComputer} panel={mod && <aside className="cp-beside" data-wide><ModSettingsView key={mod.id} mod={mod} onClose={close} /></aside>} onClosePanel={close}>
      <ModsTab />
    </Shell>
  );
}

function Shell({ title, note, action, panel, onClosePanel, children }: { title: string; note: string; action?: ReactNode; panel: ReactNode; onClosePanel: () => void; children: ReactNode }) {
  const hasPanel = !!panel;
  useEffect(() => {
    if (!hasPanel) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || document.querySelector('dialog[open], [popover]:popover-open')) return;
      event.preventDefault();
      onClosePanel();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [hasPanel, onClosePanel]);
  return (
    <section className="cp-addons" aria-label={title} data-panel={hasPanel || undefined}>
      <div className="cp-sheet__scroll">
        <div className="cp-sheet" data-wide>
          <SheetHead title={title} note={note}>{action}</SheetHead>
          {children}
        </div>
      </div>
      {panel}
    </section>
  );
}
