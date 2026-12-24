import { defineConfig } from 'vite';

// The server as the app ships it (npm run server:build): bundled into one file with its dependencies (but node-pty,
// native: scripts/package-native.ts lays it beside), in out/ beside the page (out/dist). It serves out/dist, so the live
// dist/ of npm start is left alone.
export default defineConfig({
  publicDir: false,
  build: {
    ssr: true,
    outDir: 'out',
    emptyOutDir: false,
    target: 'node24',
    rollupOptions: {
      input: { 'server/index': 'server/index.ts' },
      output: { format: 'es', entryFileNames: '[name].js', chunkFileNames: 'chunks/[name].js' },
    },
  },
  ssr: { noExternal: true, external: ['node-pty'] },
});
