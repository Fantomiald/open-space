// Runtime configuration, read from environment variables once at startup.
//   PORT                  bridge port (default 4848)
//   OFFICE_HOOKS_PORT     the port that only answers webhooks, for a tunnel (default: PORT + 1)
//   OFFICE_MODS_PORT      the port the mods' pages are served on, each under <mod>.localhost (default: PORT + 2)
//   OFFICE_ROOTS          folders sessions may run in, separated like PATH (default: the ones chosen in the page, settings.json)
//   OFFICE_DIR            where sessions and their logs are stored (default: ~/.open-space)
//   OFFICE_MAX_LIVE       maximum number of claude processes alive at once (default: the one chosen in the page, else 12)
//   OFFICE_IDLE_MINUTES   a waiting session releases its process after this long (default: 30)
//   OFFICE_ENV_PASSTHROUGH  extra environment variable names handed to claude (default: none)
import { existsSync } from 'node:fs';
import path from 'node:path';
import { expandHomePath } from './paths.ts';
import { DEFAULT_MAX_LIVE } from './places.ts';

/** Extra variable names the user explicitly lets through (OFFICE_ENV_PASSTHROUGH="GH_TOKEN,AWS_PROFILE"). */
export function parsePassthrough(raw: string | undefined): string[] {
  return (raw ?? '').split(',').map((name) => name.trim()).filter((name) => /^[A-Za-z_]\w*$/.test(name) && !name.startsWith('ANTHROPIC_'));
}

export interface Config {
  port: number;
  hooksPort: number;
  modsPort: number;
  /** the folders sessions may run in: OFFICE_ROOTS, or else the user's choice (set by index.ts from the settings) */
  roots: string[];
  /** set by OFFICE_ROOTS: the page cannot change them */
  rootsLocked: boolean;
  /** Snowkite's own folders where sessions may run too, never offered among the user's (the mods, server/src/mods/) */
  ownRoots?: string[];
  dataDir: string;
  /** read each time: index.ts changes it with the settings unless OFFICE_MAX_LIVE locks it */
  maxLive: number;
  /** set by OFFICE_MAX_LIVE: the page cannot change it */
  maxLiveLocked?: boolean;
  /** how long an automaton's run or a pipeline's agent waits for a place among the maxLive ones before it fails (server/flows/src/automation/triggers/seats.rs) */
  seatWaitMs: number;
  idleMs: number;
  passthrough: string[];
}

const positiveInteger = (raw: string | undefined, fallback: number) => {
  const value = Number(raw);
  return Number.isInteger(value) && value > 0 ? value : fallback;
};

export function loadConfig(env: NodeJS.ProcessEnv, home: string, exists: (folder: string) => boolean = existsSync): Config {
  const roots = (env.OFFICE_ROOTS ?? '').split(path.delimiter).map((root) => root.trim()).filter(Boolean).map((root) => path.resolve(expandHomePath(root, home))).filter(exists);
  const port = positiveInteger(env.PORT, 4848);
  return {
    port,
    hooksPort: positiveInteger(env.OFFICE_HOOKS_PORT, port + 1),
    modsPort: positiveInteger(env.OFFICE_MODS_PORT, port + 2),
    roots,
    rootsLocked: roots.length > 0,
    dataDir: path.resolve(expandHomePath(env.OFFICE_DIR ?? '~/.open-space', home)),
    maxLive: positiveInteger(env.OFFICE_MAX_LIVE, DEFAULT_MAX_LIVE),
    maxLiveLocked: positiveInteger(env.OFFICE_MAX_LIVE, 0) > 0,
    seatWaitMs: positiveInteger(env.OFFICE_SEAT_WAIT_MINUTES, 120) * 60_000,
    idleMs: positiveInteger(env.OFFICE_IDLE_MINUTES, 30) * 60_000,
    passthrough: parsePassthrough(env.OFFICE_ENV_PASSTHROUGH),
  };
}
