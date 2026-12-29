import { useCallback, useEffect, useRef, useState } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { DevServer } from '../../shared/terminal.ts';
import { t } from '../i18n/index.ts';
import { localAddress, serversOf, useDevServers } from '../state/dev-servers.ts';
import { homeOf } from '../state/machines.ts';
import { useSessions } from '../state/sessions.ts';
import { ExternalLinkIcon, ServerIcon } from './Icons.tsx';
import { useCan } from './useCan.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

export function DevServers({ session, servers }: { session: SessionInfo; servers: readonly DevServer[] }) {
  const words = t.session.servers;
  const { send, showBrowserLane, showPanel } = useSessions.getState();
  const browses = useCan('browser', session);
  const chrome = useSessions((s) => homeOf(s, session).browserAvailable);
  const stops = useCan('stopServer', session);
  const [open, setOpen] = useState(false);
  const [stopping, setStopping] = useState<ReadonlySet<number>>(new Set());
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLUListElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, button, panel);
  useEffect(() => { if (!open) setStopping(new Set()); }, [open]);

  const browse = (port: number) => {
    close();
    send({ t: 'browser', sessionId: session.id, lane: 0, action: { kind: 'navigate', url: localAddress(port) } });
    showBrowserLane(session.id, 0);
    showPanel('browser');
  };
  const stop = (port: number) => {
    if (send({ t: 'stopServer', sessionId: session.id, port })) setStopping(new Set([...stopping, port]));
  };

  return (
    <div className="cp-background" ref={box}>
      <button ref={button} type="button" className="cp-changes-chip" aria-expanded={open} aria-haspopup="true" aria-label={words.label(servers.length)} title={words.title} onClick={() => setOpen(!open)}>
        <ServerIcon /><span className="cp-detail__chip-label">{words.listLabel}</span><span className="cp-background__label cp-detail__chip-count">{servers.length > 1 ? servers.length : `:${servers[0]?.port}`}</span>
      </button>
      {open && (
        <ul ref={panel} className="cp-background__panel cp-servers" popover="manual" aria-label={words.listLabel}>
          {servers.map(({ port, name }) => (
            <li key={port} className="cp-background__task">
              <span className="cp-servers__port">:{port}</span>
              <span className="cp-background__description" title={name}>{name}</span>
              {!session.machine && <a className="cp-icon-button" data-size="small" href={localAddress(port)} target="_blank" rel="noreferrer" aria-label={words.outside(port)} title={words.outside(port)}><ExternalLinkIcon /></a>}
              {browses && chrome && <button type="button" className="cp-button" data-size="small" title={words.openTitle(port)} onClick={() => browse(port)}>{words.open}</button>}
              {stops && <button type="button" className="cp-button" data-size="small" disabled={stopping.has(port)} title={words.stopTitle(name, port)} onClick={() => stop(port)}>{words.stop}</button>}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export function useServers(sessionId: string): DevServer[] {
  const servers = useDevServers((s) => s.servers);
  return serversOf(servers, sessionId);
}
