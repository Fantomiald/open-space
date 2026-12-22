// What a webhook call may pick for the run it starts: the model, effort and account of some agents of the trigger's
// pipeline, read from a `members` list in its JSON body, only when the trigger allows it (Trigger.launchChoices). Pure:
// the caller resolves accounts and checks the names against the pipeline.

import type { AccountInfo } from '../shared/protocol.ts';
import type { LaunchChoice } from '../shared/teams.ts';
import type { Trigger } from '../shared/triggers.ts';
import { st } from './i18n/index.ts';
import { asArray, asString, isJson } from './json.ts';
import { findAccount } from './mcp.ts';

/**
 * The choices a webhook body holds: none when it is not JSON, an object without `members`, or the call is not for a
 * pipeline; an error (and so nothing started) when `members` is there but does not fit, or an account is unknown or signed out.
 */
function parsedChoices(body: string, accounts: readonly AccountInfo[]): { choices: LaunchChoice[] } | { error: string } {
  let parsed: unknown;
  try { parsed = JSON.parse(body); } catch { return { choices: [] }; }
  if (!isJson(parsed) || parsed.members === undefined) return { choices: [] };
  if (!Array.isArray(parsed.members)) return { error: st.triggers.hookChoices.members };
  const choices: LaunchChoice[] = [];
  for (const [index, entry] of asArray(parsed.members).entries()) {
    const choice = choiceOf(entry, index, accounts);
    if ('error' in choice) return choice;
    choices.push(choice);
  }
  return { choices };
}

/** One entry of `members`: a name and, as text, an optional model, effort and account (which must be known and signed in). */
function choiceOf(entry: unknown, index: number, accounts: readonly AccountInfo[]): LaunchChoice | { error: string } {
  const texts = isJson(entry) ? [entry.name, entry.model, entry.effort, entry.account] : [];
  if (!isJson(entry) || !asString(entry.name).trim() || texts.some((value) => value !== undefined && typeof value !== 'string')) return { error: st.triggers.hookChoices.choice(index + 1) };
  const account = entry.account === undefined || entry.account === '' ? undefined : findAccount(accounts, entry.account);
  if (account && 'error' in account) return { error: account.error };
  return {
    name: asString(entry.name),
    ...(entry.model !== undefined ? { model: asString(entry.model) } : {}),
    ...(entry.effort !== undefined ? { effort: asString(entry.effort) as LaunchChoice['effort'] } : {}),
    ...(account ? { account: account.id || 'main' } : {}),
  };
}

/**
 * What a webhook call picks for the run of `trigger`: nothing unless it starts a pipeline and allows launch choices,
 * else what its body says, checked against the pipeline (`unfit`: why they do not fit it, null when they do). A refusal
 * means nothing starts.
 */
export function hookChoices(
  trigger: Pick<Trigger, 'team' | 'launchChoices'>, body: string, accounts: readonly AccountInfo[], unfit: (team: string, choices: readonly LaunchChoice[]) => string | null,
): { choices: LaunchChoice[] } | { refused: string } {
  if (!trigger.team || !trigger.launchChoices) return { choices: [] };
  const picked = parsedChoices(body, accounts);
  if ('error' in picked) return { refused: picked.error };
  const reason = picked.choices.length ? unfit(trigger.team, picked.choices) : null;
  return reason ? { refused: reason } : picked;
}
