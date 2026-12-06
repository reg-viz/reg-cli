import { defineConfig } from 'tsdown';

export default defineConfig({
  entry: [
    './src/index.ts',
    './src/cli.ts',
    './src/runner.ts',
    './src/wasm-memory.ts',
    './src/host-fs.ts',
  ],
  format: ['esm', 'cjs'],
  outputOptions: (options, format) => format === 'cjs' ? { ...options, exports: 'named' } : options,
  dts: true,
  outDir: 'dist',
  deps: {
    alwaysBundle: ['@tybys/wasm-util'],
  },
});
