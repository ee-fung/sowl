import { moduleInfo, spawn, toast as ksuToast } from 'kernelsu';
import type { CommandResult, RunOptions } from './types';

export interface TestBridgeResult {
  code?: number | null;
  stdout?: string;
  stderr?: string;
  chunks?: Array<string | { base64: string }>;
  chunkDelayMs?: number;
  delayMs?: number;
  beforeChunk?: (index: number) => Promise<void>;
}

export interface SowlTestBridge {
  handle?: (args: string[]) => TestBridgeResult | Promise<TestBridgeResult>;
  handlers?: Record<string, TestBridgeResult | TestBridgeResult[]>;
  toast?: (message: string) => void;
  moduleDir?: string;
}

export interface SowlBridge {
  run(args: string[], options?: RunOptions): Promise<CommandResult>;
  nativeToast(message: string): void;
}

declare global {
  interface Window {
    __SOWL_TEST_BRIDGE__?: SowlTestBridge;
  }
}

const DEFAULT_MODULE_DIR = '/data/adb/modules/sowl';
const COMMAND_TIMEOUT_MS = 180_000;

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) out[i] = bin.charCodeAt(i);
  return out;
}

function normalizeSpawnData(data: unknown, decoder: TextDecoder): string | Uint8Array {
  if (typeof data === 'string') return data;
  if (data instanceof Uint8Array) return data;
  if (data instanceof ArrayBuffer) return new Uint8Array(data);
  if (Array.isArray(data)) return new Uint8Array(data);
  return String(data ?? decoder.decode(new Uint8Array(0)));
}

function consumeHandlerEntry(
  entry: TestBridgeResult | TestBridgeResult[] | undefined,
): TestBridgeResult | undefined {
  if (!entry) return undefined;
  if (Array.isArray(entry)) {
    if (entry.length === 0) return undefined;
    return entry.length > 1 ? entry.shift() : entry[0];
  }
  return entry;
}

function createTestBridge(testBridge: SowlTestBridge): SowlBridge {
  return {
    async run(args, options) {
      let spec: TestBridgeResult | undefined;
      if (typeof testBridge.handle === 'function') {
        spec = await testBridge.handle(args);
      } else if (testBridge.handlers) {
        const key = args.join(' ');
        spec = consumeHandlerEntry(testBridge.handlers[key]);
      }
      if (!spec) {
        return {
          code: 1,
          stdout: '',
          stderr: `${JSON.stringify({ error: { code: 'unmocked', message: `未模拟的命令: ${args.join(' ')}` } })}\n`,
        };
      }

      const code = spec.code === undefined || spec.code === null ? 1 : spec.code;
      const stderr = spec.stderr ?? '';
      const signal = options?.signal;
      const emit = (chunk: string | Uint8Array) => {
        if (!signal?.aborted) options?.onStdoutChunk?.(chunk);
      };

      if (Array.isArray(spec.chunks) && spec.chunks.length > 0) {
        const delay = spec.chunkDelayMs ?? 12;
        let full = '';
        for (let index = 0; index < spec.chunks.length; index += 1) {
          if (signal?.aborted) break;
          if (spec.beforeChunk) await spec.beforeChunk(index);
          if (signal?.aborted) break;
          const item = spec.chunks[index];
          const part = typeof item === 'string' ? item : base64ToBytes(item.base64);
          if (typeof part === 'string') full += part;
          else full += new TextDecoder().decode(part);
          emit(part);
          if (delay > 0) await sleep(delay);
        }
        if (spec.delayMs) await sleep(spec.delayMs);
        return { code, stdout: full, stderr };
      }

      if (spec.delayMs) await sleep(spec.delayMs);
      const stdout = spec.stdout ?? '';
      if (stdout) emit(stdout);
      return { code, stdout, stderr };
    },
    nativeToast(message) {
      try {
        testBridge.toast?.(message);
      } catch {
        // Ignore test toast hook errors.
      }
    },
  };
}

let cachedSowlPath: string | null = null;

export function resolveSowlPath(): string {
  if (cachedSowlPath) return cachedSowlPath;
  let moduleDir = DEFAULT_MODULE_DIR;
  try {
    const raw = moduleInfo();
    if (raw) {
      const parsed = JSON.parse(raw) as { moduleDir?: unknown };
      if (parsed && typeof parsed.moduleDir === 'string' && parsed.moduleDir.trim()) {
        moduleDir = parsed.moduleDir.trim();
      }
    }
  } catch {
    moduleDir = DEFAULT_MODULE_DIR;
  }
  const cleanDir = moduleDir.replace(/\/+$/, '') || DEFAULT_MODULE_DIR;
  cachedSowlPath = `${cleanDir}/bin/sowl`;
  return cachedSowlPath;
}

function hasNativeKsu(): boolean {
  return typeof (globalThis as { ksu?: unknown }).ksu !== 'undefined';
}

function createKernelSuBridge(): SowlBridge {
  return {
    run(args, options) {
      return new Promise<CommandResult>((resolve) => {
        let settled = false;
        const stdoutDecoder = new TextDecoder('utf-8');
        const stderrDecoder = new TextDecoder('utf-8');
        let stdout = '';
        let stderr = '';
        let timer: ReturnType<typeof setTimeout> | undefined;

        const finish = (code: number, extraStderr = '') => {
          if (settled) return;
          settled = true;
          if (timer !== undefined) clearTimeout(timer);
          stdout += stdoutDecoder.decode();
          stderr += stderrDecoder.decode();
          if (extraStderr) stderr += extraStderr;
          resolve({ code: Number.isFinite(code) ? code : 1, stdout, stderr });
        };

        if (!hasNativeKsu()) {
          finish(1, JSON.stringify({ error: { code: 'bridge_unavailable', message: 'KernelSU bridge is unavailable' } }) + '\n');
          return;
        }

        timer = setTimeout(() => {
          finish(1, JSON.stringify({ error: { code: 'command_timeout', message: '命令执行超时' } }) + '\n');
        }, COMMAND_TIMEOUT_MS);

        try {
          const child = spawn(resolveSowlPath(), [...args]);
          child.stdout.on('data', (data: unknown) => {
            const normalized = normalizeSpawnData(data, stdoutDecoder);
            if (typeof normalized === 'string') stdout += normalized;
            else stdout += stdoutDecoder.decode(normalized, { stream: true });
            options?.onStdoutChunk?.(normalized);
          });
          child.stderr.on('data', (data: unknown) => {
            const normalized = normalizeSpawnData(data, stderrDecoder);
            stderr += typeof normalized === 'string' ? normalized : stderrDecoder.decode(normalized, { stream: true });
          });
          child.on('error', (err: unknown) => {
            const message = err instanceof Error ? err.message : String(err ?? 'spawn failed');
            finish(1, JSON.stringify({ error: { code: 'spawn_error', message } }) + '\n');
          });
          child.on('exit', (code: number | null) => {
            finish(typeof code === 'number' ? code : 1);
          });
          if (options?.signal) {
            options.signal.addEventListener('abort', () => {
              // We cannot kill remote child via kernelsu API, but stop forwarding chunks.
              finish(1);
            }, { once: true });
          }
        } catch (err) {
          const message = err instanceof Error ? err.message : String(err ?? 'spawn failed');
          finish(1, JSON.stringify({ error: { code: 'spawn_error', message } }) + '\n');
        }
      });
    },
    nativeToast(message) {
      try {
        ksuToast(message);
      } catch {
        // Toast bridge is unavailable outside KernelSU WebUI.
      }
    },
  };
}

let kernelBridge: SowlBridge | null = null;

export function getBridge(): SowlBridge {
  if (typeof window !== 'undefined' && window.__SOWL_TEST_BRIDGE__) {
    return createTestBridge(window.__SOWL_TEST_BRIDGE__);
  }
  if (!kernelBridge) kernelBridge = createKernelSuBridge();
  return kernelBridge;
}
