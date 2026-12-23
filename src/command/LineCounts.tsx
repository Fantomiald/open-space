import { t } from '../i18n/index.ts';
import { formatShortCount } from '../lib/format.ts';

export function LineCounts({ added, removed, short = false }: { added: number; removed: number; short?: boolean }) {
  const shown = short ? formatShortCount : String;
  return (
    <span className="cp-line-counts">
      {(added > 0 || removed === 0) && <span data-sign="add" aria-hidden="true">+{shown(added)}</span>} {(removed > 0 || short) && <span data-sign="remove" aria-hidden="true">−{shown(removed)}</span>}
      <span className="cp-sr-only">{t.session.changes.lineCounts(added, removed)}</span>
    </span>
  );
}
