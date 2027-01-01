import { type ReactNode, useState } from 'react';
import { type AutomationTemplate, TEMPLATE_CATEGORIES, type TemplateCategory } from '../../shared/automation-templates.ts';
import { t } from '../i18n/index.ts';
import { scheduleLabel } from './AutomataDialog.tsx';
import { ActivityIcon, AutomatonIcon, ClockIcon, CodeIcon, PermissionIcon, TrendIcon, WebhookIcon } from './Icons.tsx';
import { Segmented } from './Segmented.tsx';
import { ToolMark } from './ToolLogo.tsx';

const ICONS: Record<string, () => ReactNode> = { watch: ActivityIcon, code: CodeIcon, security: PermissionIcon, team: AutomatonIcon, product: TrendIcon };

/** The automations to start from: one pressed opens the panel, filled in. */
export function AutomataTemplates({ onPick }: { onPick: (template: AutomationTemplate) => void }) {
  const [category, setCategory] = useState<TemplateCategory | 'all'>('all');
  const words = t.automata.board;
  const shown = words.templates.filter((each) => category === 'all' || each.category === category);
  return (
    <section aria-label={words.start}>
      <div className="cp-autos__head">
        <h3>{words.start}</h3>
        <Segmented label={words.start} value={category} onChange={setCategory} items={(['all', ...TEMPLATE_CATEGORIES] as const).map((key) => ({ key, label: words.categories[key] }))} />
      </div>
      <ul className="cp-autos__templates">
        {shown.map((each) => {
          const Icon = ICONS[each.category] ?? AutomatonIcon;
          return (
            <li key={each.id} className="cp-autos__template">
              <button type="button" className="cp-tile__open" aria-label={each.name} aria-describedby={`template-${each.id}`} onClick={() => onPick(each)} />
              <strong><span className="cp-autos__tile">{each.logo ? <ToolMark id={each.logo} small /> : <Icon />}</span>{each.name}</strong>
              <p id={`template-${each.id}`}>{each.about}</p>
              <small>{each.cron ? <ClockIcon /> : <WebhookIcon />}{each.cron ? scheduleLabel({ kind: 'cron', cron: each.cron }) : each.when}{each.needs && <span>{words.withTool(each.needs)}</span>}</small>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
