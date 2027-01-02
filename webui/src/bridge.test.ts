import { afterEach, expect, it, vi } from 'vitest';

const { spawnMock } = vi.hoisted(() => ({ spawnMock: vi.fn() }));
vi.mock('kernelsu', () => ({ moduleInfo: () => null, spawn: spawnMock }));

import { getBridge } from './bridge';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

it('stops forwarding native stdout chunks after abort', async () => {
  const handlers: { stdout?: (data: unknown) => void } = {};
  spawnMock.mockReturnValue({
    stdout: {
      on: (event: string, listener: (data: unknown) => void) => {
        if (event === 'data') handlers.stdout = listener;
      },
    },
    stderr: { on: vi.fn() },
    on: vi.fn(),
  });
  vi.stubGlobal('ksu', {});

  const controller = new AbortController();
  const chunks: unknown[] = [];
  const result = getBridge().run(['update', 'check'], {
    signal: controller.signal,
    onStdoutChunk: (chunk) => chunks.push(chunk),
  });

  handlers.stdout?.('before');
  controller.abort();
  await expect(result).resolves.toMatchObject({ code: 1, stdout: 'before' });
  handlers.stdout?.('after');

  expect(chunks).toEqual(['before']);
});
