#!/usr/bin/env node
// The stand-in (fake-claude.ts), after writing in the session's folder what it was started with: the tests of the HTTP
// addresses read there the keys a session is given, rather than work them out as the server does.
import { renameSync, writeFileSync } from 'node:fs';

const args = process.argv.slice(2);
if (args.includes('--session-id') || args.includes('--resume')) {
  writeFileSync('.claude-got.part', JSON.stringify({ args, env: process.env }));
  renameSync('.claude-got.part', '.claude-got.json');
}
await import('./fake-claude.ts');
