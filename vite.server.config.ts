import { defineConfig } from 'vite';

// The server as the app ships it (npm run server:build): it and the processes of the simulators and of the dictation,
// bundled with their dependencies (but node-pty, serve-sim and sherpa-onnx-node, native: scripts/package-native.ts lays
// them beside), in out/ beside the page (out/dist). It serves out/dist, so the live
// dist/ of npm start is left alone.
export default defineConfig({
  publicDir: false,
  build: {
    ssr: true,
    outDir: 'out',
    emptyOutDir: false,
    target: 'node24',
    rollupOptions: {
      input: { 'server/index': 'server/index.ts', 'server/simulator-host': 'server/simulator-host.ts', 'server/dictation-host': 'server/dictation-host.ts' },
      output: { format: 'es', entryFileNames: '[name].js', chunkFileNames: 'chunks/[name].js' },
    },
  },
  ssr: { noExternal: true, external: ['node-pty', 'serve-sim/middleware', 'sherpa-onnx-node'] },
});
