import { useState } from 'react';
import type { PlanItem } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { CheckIcon, ChevronDownIcon } from './Icons.tsx';

export function PlanStrip({ plan }: { plan: readonly PlanItem[] }) {
  const [open, setOpen] = useState(false);
  const done = plan.filter((item) => item.status === 'completed').length;
  if (done === plan.length) return null;
  const current = plan.find((item) => item.status === 'in_progress') ?? plan.find((item) => item.status !== 'completed');
  return (
    <section className="cp-pending cp-plan-strip" aria-label={t.focus.steps} data-folded={!open}>
      <div className="cp-pending__head">
        <button type="button" className="cp-pending__title" aria-expanded={open} aria-label={`${t.focus.steps}, ${done}/${plan.length}, ${current?.text}`} onClick={() => setOpen(!open)}>
          <ChevronDownIcon /><span className="cp-plan-strip__current">{open ? t.focus.steps : current?.text}</span><small>{done}/{plan.length}</small>
        </button>
      </div>
      {open && <ol className="cp-plan-strip__steps">{plan.map((item) => <li key={item.text} data-status={item.status}><i>{item.status === 'completed' && <CheckIcon />}</i>{item.text}</li>)}</ol>}
    </section>
  );
}
