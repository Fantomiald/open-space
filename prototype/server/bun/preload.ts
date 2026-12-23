// Loaded before the server (bun --preload): where it asks for node-pty, it gets pty.ts. No server file is changed.
import { plugin } from 'bun';
import { spawn } from './pty.ts';

plugin({
  name: 'node-pty on Bun',
  setup(build) {
    build.module('node-pty', () => ({ exports: { spawn, default: { spawn } }, loader: 'object' }));
  },
});
