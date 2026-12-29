import { useCallback, useEffect, useState, type ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { can } from '../state/scope.ts';
import { WorkPage } from './WorkPage.tsx';
import { useSessions, type AddonsPage as Page } from '../state/sessions.ts';
import { PlusIcon } from './Icons.tsx';
import { ModSettingsView } from './ModSettings.tsx';
import { ModsTab } from './ModsTab.tsx';
import { ServerDialog } from './ServerDialog.tsx';
import { ToolPanel } from './ToolPanel.tsx';
import { ToolsTab } from './ToolsTab.tsx';

export const AddonsPage = ({ page }: { page: Page }) => (page === 'tools' ? <ToolsPage /> : page === 'work' ? <WorkPage /> : <ModsPage />);

function ToolsPage() {
  const live = useSessions((s) => s.connection === 'live');
  const accounts = useSessions((s) => s.accounts.length);
  const [opened, setOpened] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [adding, setAdding] = useState(false);
  const words = t.addons;
  const close = useCallback(() => setOpened(null), []);
  useEffect(() => {
    const { scope, send } = useSessions.getState();
    if (live && can(scope, 'tools')) { send({ t: 'tools' }); send({ t: 'forges' }); }
  }, [live, accounts]);
  return (
    <Shell
      title={words.toolsTitle}
      action={<button type="button" className="cp-button" data-variant="quiet" title={words.server.title} onClick={() => setAdding(true)}><PlusIcon /><span>{words.addServer}</span></button>}
      panel={opened && <ToolPanel key={opened} opened={opened} onClose={close} />} onClosePanel={close}
    >
      <ToolsTab query={query} onQuery={setQuery} open={opened} onOpen={setOpened} onAdd={() => setAdding(true)} />
      {adding && <ServerDialog query={query} onClose={() => setAdding(false)} onAdded={(name) => { setAdding(false); setQuery(''); setOpened(`server:${name}`); }} />}
    </Shell>
  );
}

function ModsPage() {
  const mod = useSessions((s) => s.mods?.find((each) => each.id === s.modSettings));
  const connected = useSessions((s) => s.connection === 'live' && !!s.mods?.some((each) => each.uses));
  const close = useCallback(() => useSessions.getState().openModSettings(null), []);
  useEffect(() => {
    const { scope, send } = useSessions.getState();
    if (connected && can(scope, 'tools')) send({ t: 'tools', list: true });
  }, [connected]);
  return (
    <Shell title={t.addons.modsTitle} panel={mod && <aside className="cp-addons__panel"><ModSettingsView key={mod.id} mod={mod} onClose={close} /></aside>} onClosePanel={close}>
      <ModsTab />
    </Shell>
  );
}

function Shell({ title, action, panel, onClosePanel, children }: { title: string; action?: ReactNode; panel: ReactNode; onClosePanel: () => void; children: ReactNode }) {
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
      <div className="cp-addons__main">
        <header className="cp-addons__top"><h2>{title}</h2>{action}</header>
        <div className="cp-addons__scroll"><div className="cp-addons__content">{children}</div></div>
      </div>
      {panel}
    </section>
  );
}
