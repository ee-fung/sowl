import fs from 'node:fs';
import path from 'node:path';
import { expect, test, type Page } from '@playwright/test';

export interface MockResponseSpec {
  code?: number;
  stdout?: string;
  stderr?: string;
  chunks?: string[];
  chunkDelayMs?: number;
  delayMs?: number;
  chunkGates?: string[];
}

export interface MockInit {
  status?: Record<string, unknown>;
  version?: string | null;
  statusResponses?: MockResponseSpec[] | null;
  startResponses?: MockResponseSpec[] | null;
  restartResponses?: MockResponseSpec[] | null;
  stopResponses?: MockResponseSpec[] | null;
  logsResponses?: MockResponseSpec[] | null;
  checkResponses?: MockResponseSpec[] | null;
  applyResponses?: MockResponseSpec[] | null;
  rollbackResponses?: MockResponseSpec[] | null;
}

export async function installMockBridge(page: Page, init: MockInit = {}): Promise<void> {
  await page.addInitScript((cfg: MockInit) => {
    const w = window as any;
    const state: any = {
      status: cfg.status ?? { state: 'running', pid: 1234, uptime_secs: 3661 },
      version: cfg.version === undefined ? '1.14.0' : cfg.version,
      statusResponses: cfg.statusResponses ?? null,
      startResponses: cfg.startResponses ?? null,
      restartResponses: cfg.restartResponses ?? null,
      stopResponses: cfg.stopResponses ?? null,
      logsResponses: cfg.logsResponses ?? null,
      checkResponses: cfg.checkResponses ?? null,
      applyResponses: cfg.applyResponses ?? null,
      rollbackResponses: cfg.rollbackResponses ?? null,
      gates: {},
    };
    w.__SOWL_MOCK__ = state;
    w.__SOWL_CALLS__ = [];
    w.__SOWL_TOASTS__ = [];

    const take = (list: MockResponseSpec[] | null | undefined): MockResponseSpec | undefined => {
      if (!Array.isArray(list) || list.length === 0) return undefined;
      return list.length > 1 ? list.shift() : list[0];
    };

    const okJson = (obj: unknown): MockResponseSpec => ({
      code: 0,
      stdout: `${JSON.stringify(obj)}\n`,
    });

    const withGates = (spec: MockResponseSpec): MockResponseSpec => {
      const copy: any = { ...spec };
      if (spec.chunkGates && spec.chunkGates.some(Boolean)) {
        const gates = spec.chunkGates;
        copy.beforeChunk = async (index: number) => {
          const gate = gates[index];
          if (!gate) return;
          while (!state.gates[gate]) {
            await new Promise((resolve) => setTimeout(resolve, 10));
          }
        };
      }
      return copy;
    };

    const fullText = (spec: MockResponseSpec): string =>
      Array.isArray(spec.chunks) ? spec.chunks.join('') : spec.stdout ?? '';

    w.__SOWL_TEST_BRIDGE__ = {
      toast(msg: string) {
        w.__SOWL_TOASTS__.push(msg);
      },
      async handle(args: string[]) {
        w.__SOWL_CALLS__.push([...args]);
        const key = args.join(' ');
        let spec: MockResponseSpec | undefined;

        if (key === 'status') {
          spec = take(state.statusResponses) ?? okJson(state.status);
        } else if (key === 'start') {
          spec = take(state.startResponses) ?? okJson({ state: 'running', pid: 1234, uptime_secs: 0 });
          const parsed = tryJson(fullText(spec));
          if ((spec.code ?? 0) === 0 && parsed && parsed.state) state.status = parsed;
        } else if (key === 'restart') {
          spec = take(state.restartResponses) ?? okJson({ state: 'running', pid: 1234, uptime_secs: 0 });
          const parsed = tryJson(fullText(spec));
          if ((spec.code ?? 0) === 0 && parsed && parsed.state) state.status = parsed;
        } else if (key === 'stop') {
          spec = take(state.stopResponses) ?? okJson({ state: 'stopped' });
          const parsed = tryJson(fullText(spec));
          if ((spec.code ?? 0) === 0 && parsed && parsed.state) state.status = parsed;
        } else if (key === 'logs') {
          spec = take(state.logsResponses) ?? okJson({ content: '', truncated: false });
        } else if (key === 'update version') {
          spec = okJson({ version: state.version });
        } else if (key === 'update check') {
          spec = take(state.checkResponses) ?? okJsonPhase({ phase: 'up_to_date', installed: state.version, latest: state.version });
        } else if (args[0] === 'update' && args[1] === 'apply') {
          spec = take(state.applyResponses) ?? { code: 1, stderr: '{"error":{"code":"unmocked_apply","message":"no apply mock"}}\n' };
          const txt = fullText(spec);
          const m = txt.match(/"phase"\s*:\s*"updated"\s*,\s*"version"\s*:\s*"([^"]+)"/);
          if (m) state.version = m[1];
        } else if (key === 'update rollback') {
          spec = take(state.rollbackResponses) ?? { code: 1, stderr: '{"error":{"code":"backup_missing","message":"no backup"}}\n' };
          const m = fullText(spec).match(/"phase"\s*:\s*"rolled_back"\s*,\s*"version"\s*:\s*(null|"[^"]*")/);
          if (m) state.version = m[1] === 'null' ? null : JSON.parse(m[1]);
        } else {
          spec = { code: 1, stderr: JSON.stringify({ error: { code: 'unknown_cmd', message: key } }) + '\n' };
        }

        return withGates(spec);
      },
    };

    function tryJson(text: string): any {
      try {
        return JSON.parse(text);
      } catch {
        return null;
      }
    }

    function okJsonPhase(obj: unknown): MockResponseSpec {
      return okJson(obj);
    }
  }, init);
}

export async function patchMock(page: Page, patch: Partial<MockInit> & { gates?: Record<string, boolean> }): Promise<void> {
  await page.evaluate((p) => {
    Object.assign((window as any).__SOWL_MOCK__, p);
  }, patch);
}

export async function setGate(page: Page, gate: string, value = true): Promise<void> {
  await page.evaluate(({ g, v }) => {
    (window as any).__SOWL_MOCK__.gates[g] = v;
  }, { g: gate, v: value });
}

export async function getCalls(page: Page, firstArg?: string): Promise<string[][]> {
  return page.evaluate((fa) => {
    const all: string[][] = (window as any).__SOWL_CALLS__ ?? [];
    return fa ? all.filter((c) => c[0] === fa) : all;
  }, firstArg);
}

export async function expectNoHorizontalOverflow(page: Page): Promise<void> {
  const { scrollWidth, innerWidth } = await page.evaluate(() => ({
    scrollWidth: document.documentElement.scrollWidth,
    innerWidth: window.innerWidth,
  }));
  expect(scrollWidth).toBeLessThanOrEqual(innerWidth);
}

export async function saveScreenshot(page: Page, name: string): Promise<string> {
  const suffix = test.info().project.name;
  const dir = path.resolve(process.cwd(), 'test-results/screenshots');
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${suffix}-${name}.png`);
  await page.screenshot({ path: file, animations: 'disabled' });
  return file;
}

export function jsonLine(obj: unknown): string {
  return `${JSON.stringify(obj)}\n`;
}
