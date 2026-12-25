import type { CSSProperties, ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { capitalized } from '../lib/format.ts';
import { ChevronDownIcon, ChevronUpIcon, GripIcon } from './Icons.tsx';
import { Switch } from './Switch.tsx';
import type { RelayPlace } from './useRelayOrder.ts';

export interface RosterWindow { label: string; value: number; reset: string; tag?: string }
const level = (value: number) => (value >= 90 ? 'high' : value >= 70 ? 'rising' : undefined);

export function RosterHead({ relays }: { relays: boolean }) {
  const words = t.common.accounts;
  return (
    <div className="cp-roster__head" aria-hidden="true">
      <span /><span /><span>{words.fiveHour}</span><span>{capitalized(words.week)}</span><span>{relays && words.agents.relay}</span><span />
    </div>
  );
}

function Gauge({ value, title, wide, children }: { value: number; title?: string; wide?: boolean; children: ReactNode }) {
  return (
    <span className="cp-roster__gauge" data-wide={wide || undefined} data-level={level(value)} title={title}>
      <span className="cp-roster__value">{children}</span>
      <span className="cp-roster__bar" style={{ '--fill': `${value}%` } as CSSProperties} />
    </span>
  );
}

export function RosterUsage({ five, longer, spent, children }: { five?: RosterWindow | null; longer?: RosterWindow | null; spent?: { amount: string; budget: string; value: number }; children?: ReactNode }) {
  if (children) return <span className="cp-roster__note">{children}</span>;
  if (spent) return <Gauge value={spent.value} wide><b>{spent.amount}</b><small>{t.common.accounts.ofBudget(spent.budget)}</small></Gauge>;
  const cell = (window: RosterWindow | null | undefined) => (window
    ? <Gauge value={window.value} title={`${window.label} · ${window.reset}`}><b>{t.common.percent(window.value)}</b>{window.tag ? <small>{window.tag}</small> : <small className="cp-roster__when">{window.label}</small>}</Gauge>
    : <span className="cp-roster__gauge" data-none />);
  return <>{cell(five)}{cell(longer)}</>;
}

export function RosterRow({ id, badge, title, meta, name, place, usage, menu, isDefault, children }: {
  id: string; badge: ReactNode; title: ReactNode; meta: ReactNode; name: string; place: RelayPlace | null; usage: ReactNode; menu: ReactNode; isDefault: boolean; children?: ReactNode;
}) {
  const words = t.common.accounts;
  return (
    <div className="cp-roster__row" role="listitem" id={id} data-default={isDefault || undefined} data-off={(place ? !place.on : true) || undefined} data-missing={place?.missing || undefined} {...place?.row}>
      <span className="cp-roster__rank" aria-hidden="true">{place?.rank}{place?.row.draggable && <GripIcon />}</span>
      <div className="cp-roster__who">
        {badge}
        <div className="cp-roster__text">
          <span className="cp-roster__name">{title}</span>
          <span className="cp-roster__meta">{meta}</span>
        </div>
      </div>
      {usage}
      <span className="cp-roster__relay">{place && <Switch checked={place.on} label={words.agents.relayUse(name)} onChange={place.use} />}</span>
      {menu}
      {children}
    </div>
  );
}

export function RelayMoves({ place, close }: { place: RelayPlace | null; close: () => void }) {
  const words = t.common.accounts.agents;
  if (!place?.up && !place?.down) return null;
  const run = (move?: () => void) => () => { close(); move?.(); };
  return (
    <>
      <button type="button" role="menuitem" disabled={!place.up} onClick={run(place.up)}><ChevronUpIcon />{words.moveUp}</button>
      <button type="button" role="menuitem" disabled={!place.down} onClick={run(place.down)}><ChevronDownIcon />{words.moveDown}</button>
    </>
  );
}
