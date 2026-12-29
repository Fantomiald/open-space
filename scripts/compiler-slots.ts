import { fileURLToPath } from 'node:url';

if (process.platform === 'darwin' && !process.env.CI) {
  process.env.RUSTC_WRAPPER ??= fileURLToPath(new URL('rustc-slot.sh', import.meta.url));
}
