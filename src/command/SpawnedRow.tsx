import { SPAWNED_POLICIES, type SpawnedPolicy } from '../../shared/triggers.ts';
import { t } from '../i18n/index.ts';
import { RestIcon } from './Icons.tsx';
import { Row } from './PrefsRow.tsx';

/** What becomes of the sessions a trigger's runs or a pipeline's agents start themselves (create_session). */
export function SpawnedRow({ value, onChange }: { value: SpawnedPolicy; onChange: (value: SpawnedPolicy) => void }) {
  const words = t.automata.spawned;
  return (
    <Row id="spawned" icon={<RestIcon />} title={words.title} hint={value === 'hide' ? `${words.hint} ${words.hideHint}` : words.hint}>
      <div className="cp-segmented" role="radiogroup" aria-label={words.title}>
        {SPAWNED_POLICIES.map((policy) => (
          <button key={policy} type="button" role="radio" aria-checked={value === policy} onClick={() => onChange(policy)}>{words.options[policy]}</button>
        ))}
      </div>
    </Row>
  );
}
