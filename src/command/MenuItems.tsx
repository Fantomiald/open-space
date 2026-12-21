import { Fragment, type ReactNode } from 'react';

/** An item of a menu (ActionMenu, ContextMenu): `danger` in red, for what cannot be undone. */
export interface MenuItem { label: string; title?: string; icon: ReactNode; run: () => void; danger?: boolean; apart?: boolean; disabled?: boolean }

export function MenuItems({ items, close }: { items: readonly MenuItem[]; close: () => void }) {
  return items.map((item, index) => (
    <Fragment key={item.label}>
      {index > 0 && (item.apart || item.danger) && <hr className="cp-detail__separator" />}
      <button type="button" role="menuitem" title={item.title} disabled={item.disabled} data-variant={item.danger ? 'danger' : undefined} onClick={() => { close(); item.run(); }}>{item.icon}{item.label}</button>
    </Fragment>
  ));
}
