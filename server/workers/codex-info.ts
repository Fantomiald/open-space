import { open, readdir, readFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { join } from 'node:path';
import type { WorkerDetails, WorkerLimit, WorkerModel } from '../../shared/protocol.ts';

const TAIL_BYTES = 256 * 1024;

const record = (value: unknown): Record<string, unknown> => (value && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : {});

export const codexHome = (env: NodeJS.ProcessEnv) => env.CODEX_HOME || join(homedir(), '.codex');

export function parseCodexModels(text: string): WorkerModel[] {
  try {
    const models = record(JSON.parse(text)).models;
    if (!Array.isArray(models)) return [];
    return models
      .map(record)
      .filter((model) => model.visibility === 'list' && typeof model.slug === 'string')
      .sort((a, b) => Number(a.priority ?? 0) - Number(b.priority ?? 0))
      .map((model) => ({ id: model.slug as string, name: typeof model.display_name === 'string' ? model.display_name : (model.slug as string) }));
  } catch {
    return [];
  }
}

function limitOf(value: unknown): WorkerLimit | null {
  const window = record(value);
  const percent = Number(window.used_percent);
  const minutes = Number(window.window_minutes);
  const resets = Number(window.resets_at);
  if (!Number.isFinite(percent) || !Number.isFinite(minutes) || !Number.isFinite(resets)) return null;
  return { percent: Math.min(100, Math.max(0, percent)), windowMinutes: minutes, resetsAt: resets * 1000 };
}

export function parseCodexLimits(text: string): Pick<WorkerDetails, 'limits' | 'plan'> | null {
  const lines = text.split('\n');
  for (let index = lines.length - 1; index >= 0; index--) {
    const line = lines[index]!;
    if (!line.includes('"rate_limits"')) continue;
    try {
      const limits = record(record(record(JSON.parse(line)).payload).rate_limits);
      const found = [limitOf(limits.primary), limitOf(limits.secondary)].filter((limit): limit is WorkerLimit => limit !== null);
      return { limits: found, ...(typeof limits.plan_type === 'string' ? { plan: limits.plan_type } : {}) };
    } catch {}
  }
  return null;
}

async function newest(dir: string, depth: number): Promise<string | null> {
  const names = (await readdir(dir).catch(() => [] as string[])).filter((name) => !name.startsWith('.')).sort().reverse();
  for (const name of names) {
    if (depth === 0) {
      if (name.endsWith('.jsonl')) return join(dir, name);
      continue;
    }
    const found = await newest(join(dir, name), depth - 1);
    if (found) return found;
  }
  return null;
}

async function tail(file: string): Promise<string> {
  const handle = await open(file, 'r');
  try {
    const { size } = await handle.stat();
    const length = Math.min(size, TAIL_BYTES);
    const buffer = Buffer.alloc(length);
    await handle.read(buffer, 0, length, size - length);
    return buffer.toString('utf8');
  } finally {
    await handle.close();
  }
}

export async function readCodexDetails(home: string): Promise<WorkerDetails> {
  const models = parseCodexModels(await readFile(join(home, 'models_cache.json'), 'utf8').catch(() => ''));
  const session = await newest(join(home, 'sessions'), 3);
  const usage = session ? parseCodexLimits(await tail(session).catch(() => '')) : null;
  return { models, limits: usage?.limits ?? [], ...(usage?.plan ? { plan: usage.plan } : {}) };
}
