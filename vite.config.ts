import path from 'node:path';
import { defineConfig } from 'vite';
import solid from 'vite-plugin-solid';

export default defineConfig({
  root: 'webui',
  base: './',
  plugins: [solid()],
  build: {
    outDir: path.resolve(__dirname, 'target/webui-dist'),
    emptyOutDir: true,
  },
});
