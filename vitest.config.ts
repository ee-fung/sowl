import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    environment: 'node',
    include: ['webui/src/**/*.test.ts'],
  },
});
