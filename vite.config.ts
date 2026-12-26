import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { pwa } from './scripts/pwa.ts';

const { version } = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')) as { version: string };

// In development, Vite serves the UI (port 5174) and hands the WebSocket, the /pair link, the sounds, the pictures sent with messages and the files of a machine to the server (PORT, 4848 by default).
const bridge = `127.0.0.1:${process.env.PORT ?? 4848}`;

export default defineConfig({
  // pwa: installable on a linked phone, with a service worker for when the computer is out of reach (scripts/pwa.ts)
  plugins: [react(), pwa(version)],
  // the version shown in the settings' About
  define: { __APP_VERSION__: JSON.stringify(version) },
  server: {
    port: 5174,
    strictPort: true,
    // thousands of files that cargo writes (and locks, on Windows): nothing the page is made of
    watch: { ignored: ['**/server/target/**'] },
    proxy: { '/ws': { target: `ws://${bridge}`, ws: true }, '/pair': { target: `http://${bridge}` }, '/sounds': { target: `http://${bridge}` }, '/attachments': { target: `http://${bridge}` }, '/upload': { target: `http://${bridge}` }, '/machines': { target: `http://${bridge}` }, '/transcribe': { target: `http://${bridge}` }, '/dictation': { target: `http://${bridge}` }, '/browser': { target: `http://${bridge}` }, '/computer': { target: `http://${bridge}` } },
  },
  // two pages: the app, and /link, the page a phone opens from the QR code of Settings > Devices (src/link/main.ts)
  build: {
    outDir: 'dist',
    chunkSizeWarningLimit: 1500,
    rollupOptions: { input: { main: fileURLToPath(new URL('./index.html', import.meta.url)), link: fileURLToPath(new URL('./link.html', import.meta.url)) } },
  },
});
