import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { viteSingleFile } from 'vite-plugin-singlefile';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

export default defineConfig({
  plugins: [react(), viteSingleFile()],
  define: {
    __PREFIXLENS_SINGLEFILE__: JSON.stringify(true),
  },
  resolve: {
    alias: [
      {
        find: /.*\/engine\/wasmClient(?:\.ts)?$/,
        replacement: path.resolve(__dirname, 'src/engine/embeddedClient.ts'),
      },
      {
        find: /^\.\/engine\/wasmClient$/,
        replacement: path.resolve(__dirname, 'src/engine/embeddedClient.ts'),
      },
      {
        find: /^\.\.\/engine\/wasmClient$/,
        replacement: path.resolve(__dirname, 'src/engine/embeddedClient.ts'),
      },
    ],
  },
  build: {
    outDir: 'dist-single',
    target: 'es2020',
    emptyOutDir: true,
    cssCodeSplit: false,
    assetsInlineLimit: 100000000,
  },
});
