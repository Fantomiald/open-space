import { defineConfig } from 'vite';

// The app's main process (npm run app), bundled into one file with its dependencies, in out/ beside the UI (out/dist),
// which the app's server ships and serves: the live dist/ of npm start is left alone.
export default defineConfig({
  publicDir: false,
  build: {
    ssr: true,
    outDir: 'out',
    emptyOutDir: false,
    target: 'node24',
    rollupOptions: {
      input: { 'desktop/main': 'desktop/main.ts' },
      output: { format: 'es', entryFileNames: '[name].js', chunkFileNames: 'chunks/[name].js' },
    },
  },
  ssr: { noExternal: true, external: ['electron'] },
});
