const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);

export const API_PROVIDERS = ['anthropic', 'deepseek', 'openrouter', 'bedrock', 'custom'] as const;
export type ApiProvider = (typeof API_PROVIDERS)[number];

export const MODEL_ALIASES = ['opus', 'sonnet', 'haiku'] as const;
export type ModelAlias = (typeof MODEL_ALIASES)[number];
export type ApiModels = Record<ModelAlias, string>;

export interface AccountApi {
  provider: ApiProvider;
  url: string;
  region: string;
  models: ApiModels;
  budget: number;
}

interface Preset { url: string; models: ApiModels; key: 'apiKey' | 'token' | 'bedrock' }

const CLAUDE_MODELS: ApiModels = { opus: '', sonnet: '', haiku: '' };

export const PRESETS: Readonly<Record<ApiProvider, Preset>> = {
  anthropic: { url: '', models: CLAUDE_MODELS, key: 'apiKey' },
  deepseek: { url: 'https://api.deepseek.com/anthropic', models: { opus: 'deepseek-v4-pro', sonnet: 'deepseek-flash', haiku: 'deepseek-flash' }, key: 'token' },
  openrouter: { url: 'https://openrouter.ai/api', models: { opus: 'anthropic/claude-opus-5.5', sonnet: 'anthropic/claude-sonnet-5', haiku: 'anthropic/claude-haiku-5.5' }, key: 'token' },
  bedrock: { url: '', models: CLAUDE_MODELS, key: 'bedrock' },
  custom: { url: '', models: CLAUDE_MODELS, key: 'token' },
};

/**
 * The variable a program reads its key from, by provider: an agent asking for it (`os-secret ask DEEPSEEK_API_KEY`) is
 * offered the key of an account of that provider (server/secrets.ts). None for Bedrock (a bearer token) nor a custom endpoint.
 */
export const KEY_NAMES: Readonly<Partial<Record<ApiProvider, string>>> = { anthropic: 'ANTHROPIC_API_KEY', deepseek: 'DEEPSEEK_API_KEY', openrouter: 'OPENROUTER_API_KEY' };

export const runsClaude = (api: AccountApi | undefined) => !api || api.provider === 'anthropic' || api.provider === 'bedrock';

const MODEL = /^[A-Za-z0-9][A-Za-z0-9._:/@~[\]-]{0,119}$/;
const REGION = /^[a-z]{2}(?:-[a-z]+)+-\d$/;
export const MAX_BUDGET = 100_000;
export const MAX_KEY = 400;

export function isApiProvider(value: unknown): value is ApiProvider {
  return typeof value === 'string' && (API_PROVIDERS as readonly string[]).includes(value);
}

function isEndpoint(url: string): boolean {
  try {
    const parsed = new URL(url);
    return parsed.protocol === 'https:' || (parsed.protocol === 'http:' && ['localhost', '127.0.0.1', '[::1]'].includes(parsed.hostname));
  } catch {
    return false;
  }
}

export type ApiError = 'provider' | 'url' | 'region' | 'model' | 'budget';

export function parseAccountApi(raw: unknown): AccountApi | { error: ApiError } {
  if (!isRecord(raw) || !isApiProvider(raw.provider)) return { error: 'provider' };
  const provider = raw.provider;
  const preset = PRESETS[provider];
  const text = (value: unknown) => (typeof value === 'string' ? value.trim() : '');
  const url = provider === 'custom' ? text(raw.url).replace(/\/+$/, '') : preset.url;
  if (provider === 'custom' && !isEndpoint(url)) return { error: 'url' };
  const region = provider === 'bedrock' ? text(raw.region) || 'us-east-1' : '';
  if (region && !REGION.test(region)) return { error: 'region' };
  const given = isRecord(raw.models) ? raw.models : {};
  const models = { ...preset.models };
  for (const alias of MODEL_ALIASES) {
    const model = given[alias] === undefined ? preset.models[alias] : text(given[alias]);
    if (model && !MODEL.test(model)) return { error: 'model' };
    models[alias] = model;
  }
  const budget = raw.budget === undefined || raw.budget === '' ? 0 : Number(raw.budget);
  if (!Number.isFinite(budget) || budget < 0 || budget > MAX_BUDGET) return { error: 'budget' };
  return { provider, url, region, models, budget: Math.round(budget * 100) / 100 };
}

export function apiEnv(api: AccountApi, key: string): Record<string, string> {
  const preset = PRESETS[api.provider];
  const auth: Record<string, string> = preset.key === 'apiKey' ? { ANTHROPIC_API_KEY: key }
    : preset.key === 'bedrock' ? { CLAUDE_CODE_USE_BEDROCK: '1', AWS_BEARER_TOKEN_BEDROCK: key, AWS_REGION: api.region }
    : { ANTHROPIC_BASE_URL: api.url, ANTHROPIC_AUTH_TOKEN: key, ANTHROPIC_API_KEY: '' };
  const models: Record<string, string> = {};
  if (api.models.opus) Object.assign(models, { ANTHROPIC_DEFAULT_OPUS_MODEL: api.models.opus, ANTHROPIC_DEFAULT_FABLE_MODEL: api.models.opus });
  if (api.models.sonnet) models.ANTHROPIC_DEFAULT_SONNET_MODEL = api.models.sonnet;
  if (api.models.haiku) models.ANTHROPIC_DEFAULT_HAIKU_MODEL = api.models.haiku;
  return { ...auth, ...models };
}

export const monthOf = (at: number) => new Date(at).toISOString().slice(0, 7);
