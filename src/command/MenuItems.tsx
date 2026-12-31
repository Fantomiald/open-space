import { Fragment, type ReactNode } from 'react';
import { CheckIcon } from './Icons.tsx';
import { Submenu } from './Submenu.tsx';

/** An item of a menu (ActionMenu, ContextMenu): `danger` in red, for what cannot be undone; `many` when several can be `checked` at once, the menu then stays open; `inside`: it opens these beside it; `id` when two can have the same words. */
export interface MenuItem { id?: string; label: string; title?: string; icon?: ReactNode; run?: () => void; inside?: readonly MenuItem[]; danger?: boolean; apart?: boolean; disabled?: boolean; checked?: boolean; many?: boolean }

const roleOf = ({ checked, many }: MenuItem) => (checked === undefined ? { role: 'menuitem' } : { role: many ? 'menuitemcheckbox' : 'menuitemradio', 'aria-checked': checked });

export function MenuItems({ items, close }: { items: readonly MenuItem[]; close: () => void }) {
  return items.map((item, index) => (
    <Fragment key={item.id ?? item.label}>
      {index > 0 && (item.apart || item.danger) && <hr className="cp-detail__separator" />}
      {item.inside ? <Submenu icon={item.icon} label={item.label} title={item.title}><MenuItems items={item.inside} close={close} /></Submenu> : <button type="button" {...roleOf(item)} title={item.title} disabled={item.disabled} data-variant={item.danger ? 'danger' : undefined} onClick={() => { if (!item.many) close(); item.run?.(); }}>{item.icon}{item.label}{item.checked && <CheckIcon />}</button>}
    </Fragment>
  ));
}
