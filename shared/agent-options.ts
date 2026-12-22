import { EFFORTS, type Effort } from './protocol.ts';

export interface WorkerOptionValue { id: string; name: string; description?: string }
export interface WorkerOption { id: string; name: string; category?: string; current: string; values: WorkerOptionValue[] }

export const MAX_OPTIONS = 12;
export const MAX_OPTION_VALUES = 40;
export const OPTION_ID = /^[\w.:/@+ -]{1,80}$/;

const GOVERNS_PERMISSIONS = /mode|approv|permission|sandbox|trust|access|polic/i;
const OFF_VALUES = ['off', 'false', 'none', 'disabled', 'no', 'standard', 'default', 'normal'];

const TUNING_CATEGORIES = ['thought_level', 'speed', 'model_config'];

export const governsPermissions = (option: { id: string; name: string; category?: string }): boolean =>
  !TUNING_CATEGORIES.includes(option.category ?? '') && [option.id, option.name, option.category ?? ''].some((text) => GOVERNS_PERMISSIONS.test(text));

export const isEffortOption = (option: WorkerOption): boolean => option.category === 'thought_level';
export const isSpeedOption = (option: WorkerOption): boolean => option.category === 'speed';

export function switchOf(option: WorkerOption): { off: string; on: string } | null {
  if (option.values.length !== 2) return null;
  const off = option.values.find((value) => OFF_VALUES.includes(value.id.toLowerCase()));
  const on = option.values.find((value) => value !== off);
  return off && on ? { off: off.id, on: on.id } : null;
}

export const effortOption = (options: readonly WorkerOption[]): WorkerOption | undefined => options.find(isEffortOption);
export const speedOption = (options: readonly WorkerOption[]): WorkerOption | undefined => options.find((option) => isSpeedOption(option) && switchOf(option));

export const effortsOf = (options: readonly WorkerOption[]): Effort[] => {
  const offered = effortOption(options)?.values.map((value) => value.id) ?? [];
  return EFFORTS.filter((effort) => offered.includes(effort));
};

export function storedChoices(raw: unknown): Record<string, string> | undefined {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return undefined;
  const kept = Object.entries(raw).filter(([id, value]) => OPTION_ID.test(id) && typeof value === 'string' && OPTION_ID.test(value)).slice(0, MAX_OPTIONS);
  return kept.length ? Object.fromEntries(kept) as Record<string, string> : undefined;
}

export function storedOptions(raw: unknown): WorkerOption[] {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((each): WorkerOption[] => {
    if (!each || typeof each !== 'object') return [];
    const { id, name, category, current, values } = each as Record<string, unknown>;
    if (typeof id !== 'string' || !OPTION_ID.test(id) || !Array.isArray(values)) return [];
    const kept = values.flatMap((value): WorkerOptionValue[] => {
      const entry = value as Record<string, unknown> | null;
      return entry && typeof entry.id === 'string' && OPTION_ID.test(entry.id)
        ? [{ id: entry.id, name: typeof entry.name === 'string' && entry.name ? entry.name.slice(0, 80) : entry.id, ...(typeof entry.description === 'string' && entry.description ? { description: entry.description.slice(0, 200) } : {}) }]
        : [];
    }).slice(0, MAX_OPTION_VALUES);
    if (kept.length < 2) return [];
    return [{ id, name: typeof name === 'string' && name ? name.slice(0, 60) : id, ...(typeof category === 'string' && category ? { category: category.slice(0, 40) } : {}), current: typeof current === 'string' ? current : '', values: kept }];
  }).slice(0, MAX_OPTIONS);
}

export function choiceChanges(raw: unknown): Record<string, string> | null | undefined {
  if (raw === undefined) return undefined;
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const entries = Object.entries(raw);
  if (!entries.length || entries.length > MAX_OPTIONS) return null;
  return entries.every(([id, value]) => OPTION_ID.test(id) && typeof value === 'string' && (value === '' || OPTION_ID.test(value))) ? Object.fromEntries(entries) as Record<string, string> : null;
}
