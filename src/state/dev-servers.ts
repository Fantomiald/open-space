import { create } from 'zustand';
import { machineOf } from '../../shared/machines.ts';
import type { ServerMessage } from '../../shared/protocol.ts';
import type { DevServer, ProjectCommand } from '../../shared/terminal.ts';

interface DevServersState {
  servers: DevServer[];
  commands: Record<string, ProjectCommand[]>;
  receive: (message: Extract<ServerMessage, { t: 'devServers' | 'projectCommands' }>) => void;
}

export const localAddress = (port: number) => `http://localhost:${port}`;

export const serversOf = (servers: readonly DevServer[], sessionId: string) => servers.filter((server) => server.sessionId === sessionId);

export const useDevServers = create<DevServersState>((set, get) => ({
  servers: [],
  commands: {},
  receive: (message) => {
    if (message.t === 'projectCommands') { set({ commands: { ...get().commands, [message.sessionId]: message.commands } }); return; }
    const others = get().servers.filter((server) => (machineOf(server.sessionId) ?? undefined) !== message.machine);
    set({ servers: [...others, ...message.servers] });
  },
}));
