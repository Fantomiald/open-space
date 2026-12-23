import { Fragment, type ReactNode } from 'react';
import { CheckIcon } from './Icons.tsx';

/** An item of a menu (ActionMenu, ContextMenu): `danger` in red, for what cannot be undone; `many` when several can be `checked` at once, the menu then stays open. */
export interface MenuItem { label: string; title?: string; icon: ReactNode; run: () => void; danger?: boolean; apart?: boolean; disabled?: boolean; checked?: boolean; many?: boolean }

const roleOf = ({ checked, many }: MenuItem) => (checked === undefined ? { role: 'menuitem' } : { role: many ? 'menuitemcheckbox' : 'menuitemradio', 'aria-checked': checked });

export function MenuItems({ items, close }: { items: readonly MenuItem[]; close: () => void }) {
  return items.map((item, index) => (
    <Fragment key={item.label}>
      {index > 0 && (item.apart || item.danger) && <hr className="cp-detail__separator" />}
      <button type="button" {...roleOf(item)} title={item.title} disabled={item.disabled} data-variant={item.danger ? 'danger' : undefined} onClick={() => { if (!item.many) close(); item.run(); }}>{item.icon}{item.label}{item.checked && <CheckIcon />}</button>
    </Fragment>
  ));
}
