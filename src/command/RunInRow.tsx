import { RUN_PLACES, type RunPlace } from '../../shared/triggers.ts';
import { t } from '../i18n/index.ts';
import { BranchIcon } from './Icons.tsx';
import { Row } from './PrefsRow.tsx';

export function RunInRow({ value, onChange }: { value: RunPlace; onChange: (value: RunPlace) => void }) {
  const words = t.automata.runIn;
  return (
    <Row id="run-in" icon={<BranchIcon />} title={words.title} hint={words.hints[value]}>
      <div className="cp-segmented" role="radiogroup" aria-label={words.title}>
        {RUN_PLACES.map((place) => (
          <button key={place} type="button" role="radio" aria-checked={value === place} onClick={() => onChange(place)}>{words.options[place]}</button>
        ))}
      </div>
    </Row>
  );
}
