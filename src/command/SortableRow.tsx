// A row of Settings > Accounts that the user moves: by its grip (drag and drop, or the arrow keys once it has the focus)
// and by the Move up / Move down items of its menu.
import { type DragEvent, type KeyboardEvent, useState } from 'react';
import type { RowKey } from '../../shared/account-order.ts';
import { t } from '../i18n/index.ts';
import { dropIndex } from '../state/sortable.ts';
import { GripIcon } from './Icons.tsx';

const ROW_TYPE = 'application/x-atrium-account-row';

/** Where a row stands in the list, and how it moves. */
export interface Sortable { key: RowKey; index: number; count: number; name: string; move: (key: RowKey, to: number) => void }

/** The props of a movable row's element and its grip; nothing for a row that does not move. */
export function useSortableRow(sortable: Sortable | undefined, order: readonly RowKey[]) {
  const [armed, setArmed] = useState(false);
  const [over, setOver] = useState<'before' | 'after' | null>(null);
  if (!sortable) return { row: {}, grip: null, moves: null };
  const { key, index, count, name, move } = sortable;
  const moves = { up: index > 0 ? () => move(key, index - 1) : null, down: index < count - 1 ? () => move(key, index + 1) : null };
  const row = {
    draggable: armed,
    'data-drop': over ?? undefined,
    onDragStart: (event: DragEvent) => { event.dataTransfer.setData(ROW_TYPE, key); event.dataTransfer.effectAllowed = 'move'; },
    onDragEnd: () => { setArmed(false); setOver(null); },
    onDragOver: (event: DragEvent<HTMLElement>) => {
      if (!event.dataTransfer.types.includes(ROW_TYPE)) return;
      event.preventDefault();
      const box = event.currentTarget.getBoundingClientRect();
      setOver(event.clientY < box.top + box.height / 2 ? 'before' : 'after');
    },
    onDragLeave: () => setOver(null),
    onDrop: (event: DragEvent) => {
      const dropped = event.dataTransfer.getData(ROW_TYPE) as RowKey;
      const after = over === 'after';
      setOver(null);
      if (!dropped || dropped === key) return;
      event.preventDefault();
      move(dropped, dropIndex(order.indexOf(dropped), index, after));
    },
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const step = event.key === 'ArrowUp' ? moves.up : event.key === 'ArrowDown' ? moves.down : null;
    if (!step) return;
    event.preventDefault();
    step();
  };
  const grip = (
    <button
      type="button" className="cp-accounts__grip" aria-label={t.common.accounts.reorder(name)} title={t.common.accounts.reorderHint}
      onPointerDown={() => setArmed(true)} onPointerUp={() => setArmed(false)} onKeyDown={onKeyDown}
    >
      <GripIcon />
    </button>
  );
  return { row, grip, moves };
}
