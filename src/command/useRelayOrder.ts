import { useState, type DragEvent, type HTMLAttributes } from 'react';
import { accountRelay, isWorkerCli, type Relay, relayAccount, relayList, savedRelays } from '../../shared/providers.ts';
import { agentOn, needsSignIn } from '../../shared/protocol.ts';
import { agentDefault, droppedRelay, movedRelay } from '../state/agent-accounts.ts';
import { useSessions } from '../state/sessions.ts';
import { useDefaultAccount } from './Accounts.tsx';

const CARRIED = 'application/x-snowkite-relay';

export interface RelayPlace {
  first: boolean;
  on: boolean;
  missing: boolean;
  rank: number | null;
  use: (on: boolean) => void;
  up?: () => void;
  down?: () => void;
  row: HTMLAttributes<HTMLElement> & { 'data-drop'?: 'before' | 'after'; 'data-carried'?: true };
}

export function useRelayOrder(): { relays: Relay[]; place: (relay: Relay) => RelayPlace | null } {
  const preferences = useSessions((s) => s.preferences);
  const status = useSessions((s) => s.workerStatus);
  const accounts = useSessions((s) => s.accounts);
  const chosen = useDefaultAccount();
  const [carried, setCarried] = useState<Relay | null>(null);
  const [drop, setDrop] = useState<{ relay: Relay; after: boolean } | null>(null);

  const first: Relay = agentDefault(preferences, status) ?? accountRelay(chosen);
  const saved = savedRelays(preferences);
  const list = relayList(saved, accounts.map((account) => ({ id: account.id, paid: !!account.api })), first);
  const accountOf = (relay: Relay) => accounts.find((account) => account.id === relayAccount(relay));
  const off = preferences.relaysOff ?? [];
  const usable = (relay: Relay) => (isWorkerCli(relay) ? !!status[relay] && agentOn(relay, preferences) : !!accountOf(relay));
  const uses = (relay: Relay) => list.includes(relay) && usable(relay) && !off.includes(relay);
  const relays = [...list, ...accounts.map((account) => accountRelay(account.id)).filter((relay) => !list.includes(relay))];
  const moving = list.filter((relay) => relay !== first && usable(relay));
  const ranks = list.filter(uses);
  const save = (order: Relay[]) => useSessions.getState().setPreferences({ providerFallbackOrder: order.filter((each) => each !== first || !accountOf(first)?.api || saved.includes(first)) });
  const release = () => { setCarried(null); setDrop(null); };
  const side = (event: DragEvent<HTMLElement>, relay: Relay) => {
    const box = event.currentTarget.getBoundingClientRect();
    return relay === first || event.clientY > box.top + box.height / 2;
  };

  const place = (relay: Relay): RelayPlace | null => {
    if (!usable(relay)) return null;
    const account = accountOf(relay);
    const at = moving.indexOf(relay);
    const movable = at >= 0 && moving.length > 1;
    return {
      first: relay === first, on: uses(relay), rank: uses(relay) ? ranks.indexOf(relay) + 1 : null,
      missing: isWorkerCli(relay) ? status[relay] !== 'ready' : !account || needsSignIn(account),
      use: (on) => {
        if (on && !list.includes(relay)) save([...list, relay]);
        useSessions.getState().setPreferences({ relaysOff: on ? off.filter((each) => each !== relay) : [...off, relay] });
      },
      up: movable && at > 0 ? () => save(movedRelay(list, moving, relay, -1)) : undefined,
      down: movable && at < moving.length - 1 ? () => save(movedRelay(list, moving, relay, 1)) : undefined,
      row: {
        draggable: movable,
        'data-carried': carried === relay || undefined,
        'data-drop': drop?.relay === relay && carried !== relay ? (drop.after ? 'after' : 'before') : undefined,
        onDragStart: (event) => {
          event.dataTransfer.setData(CARRIED, relay);
          event.dataTransfer.effectAllowed = 'move';
          setCarried(relay);
        },
        onDragOver: (event) => {
          if (!carried) return;
          event.preventDefault();
          const after = side(event, relay);
          if (drop?.relay !== relay || drop.after !== after) setDrop({ relay, after });
        },
        onDrop: (event) => {
          if (!carried) return;
          event.preventDefault();
          save(droppedRelay(list, carried, relay, side(event, relay)));
          release();
        },
        onDragEnd: release,
      },
    };
  };
  return { relays, place };
}
