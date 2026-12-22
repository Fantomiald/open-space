import { useState } from 'react';
import { DEFAULT_SCRIPT_MINUTES, MAX_SCRIPT_COMMAND, MAX_SCRIPT_KEYS, MAX_SCRIPT_MINUTES, type Script, type ScriptOutcome } from '../../shared/scripts.ts';
import { isSecretName } from '../../shared/secrets.ts';
import { t } from '../i18n/index.ts';
import { formatDuration } from '../lib/format.ts';
import { LinesField } from './AutomataDialog.tsx';
import { TerminalIcon } from './Icons.tsx';

// a number field holds a number or nothing: nothing is the default, a number is brought within the bounds
const minutesOf = (typed: string) => (typed === '' ? DEFAULT_SCRIPT_MINUTES : Math.min(Math.max(Math.round(Number(typed)), 1), MAX_SCRIPT_MINUTES));

/**
 * A script's command, time and keys; whatever else `value` holds is given back as it was. The keys are typed in a
 * LinesField, which reads them once: give this a `key` when it can change to another script.
 */
export function ScriptFields<T extends Script>({ value, onChange }: { value: T; onChange: (value: T) => void }) {
  // the minutes as typed, empty or out of range for a moment, while what is saved stays within them
  const [typed, setTyped] = useState<string | null>(null);
  const words = t.common.script;
  const badKey = value.keys.find((name) => !isSecretName(name));
  return (
    <div className="cp-script">
      <label>
        <span><TerminalIcon />{words.command}</span>
        <textarea rows={3} spellCheck={false} autoComplete="off" maxLength={MAX_SCRIPT_COMMAND} value={value.command} placeholder="npm test" onChange={(e) => onChange({ ...value, command: e.target.value })} />
      </label>
      <label>
        <span>{words.minutes}</span>
        <input type="number" autoComplete="off" min={1} max={MAX_SCRIPT_MINUTES} inputMode="numeric" value={typed ?? value.minutes} onChange={(e) => { setTyped(e.target.value); onChange({ ...value, minutes: minutesOf(e.target.value) }); }} onBlur={() => setTyped(null)} />
      </label>
      <div className="cp-script__field cp-flow__field">
        <span>{words.keys}</span>
        <LinesField value={value.keys} label={words.keys} placeholder="GITHUB_TOKEN" onChange={(keys) => onChange({ ...value, keys })} />
      </div>
      {badKey && <p className="cp-script__error" role="alert">{words.badKey(badKey)}</p>}
      {new Set(value.keys).size > MAX_SCRIPT_KEYS && <p className="cp-script__error" role="alert">{words.tooManyKeys(MAX_SCRIPT_KEYS)}</p>}
      <p>{words.note}</p>
    </div>
  );
}

function endOf({ code, timedOut, stopped }: ScriptOutcome): string {
  const words = t.common.script;
  if (timedOut) return words.timedOut;
  if (stopped) return words.stopped;
  // no code: killed by a signal, or never started; the outcome does not say which
  return code === null ? words.noCode : words.exitCode(code);
}

/** How a run of a script ended and what it wrote, as plain text: a script's output is never read as markdown. */
export function ScriptResult({ outcome }: { outcome: ScriptOutcome }) {
  const words = t.common.script;
  return (
    <div className="cp-script">
      <dl>
        <div>
          <dt><TerminalIcon />{words.result}</dt>
          <dd>{endOf(outcome)}</dd>
        </div>
        <div>
          <dt>{words.duration}</dt>
          <dd>{formatDuration(outcome.ms)}</dd>
        </div>
      </dl>
      <span>{words.output}</span>
      <pre>{outcome.output || words.noOutput}</pre>
    </div>
  );
}
