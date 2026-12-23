import type { ComputerState } from '../../shared/computer.ts';
import { t } from '../i18n/index.ts';
import { phaseWord } from '../state/computer.ts';

/** Where the agent stands, in a word, with a dot in the colour of the state. */
export function ComputerPhase({ state }: { state: ComputerState }) {
  const phase = phaseWord(state);
  return <span className="cp-computer-phase" data-phase={phase} role="status">{t.computer.phases[phase]}</span>;
}
