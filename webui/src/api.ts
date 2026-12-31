import { getBridge } from './bridge';
import { parseErrorEnvelope } from './errors';
import { NdjsonParser, parseUpdateEvent } from './ndjson';
import type { ErrorDetail, LogsResult, ServiceStatus, UpdateEvent } from './types';

export class SowlCommandError extends Error {
  code: string;
  detail: ErrorDetail;

  constructor(detail: ErrorDetail) {
    super(detail.message);
    this.name = 'SowlCommandError';
    this.code = detail.code;
    this.detail = detail;
  }
}

async function runJson<T>(args: string[]): Promise<T> {
  const result = await getBridge().run(args);
  if (result.code !== 0) {
    throw new SowlCommandError(parseErrorEnvelope(result.stderr, result.stdout));
  }
  try {
    return JSON.parse(result.stdout.trim()) as T;
  } catch {
    throw new SowlCommandError({ code: 'invalid_output', message: result.stdout.trim() || '无效输出' });
  }
}

export function getStatus(): Promise<ServiceStatus> {
  return runJson<ServiceStatus>(['status']);
}

export function startService(): Promise<ServiceStatus> {
  return runJson<ServiceStatus>(['start']);
}

export function restartService(): Promise<ServiceStatus> {
  return runJson<ServiceStatus>(['restart']);
}

export function stopService(): Promise<ServiceStatus> {
  return runJson<ServiceStatus>(['stop']);
}

export function getLogs(): Promise<LogsResult> {
  return runJson<LogsResult>(['logs']);
}

export async function getCoreVersion(): Promise<string | null> {
  try {
    const res = await runJson<{ version: string | null }>(['update', 'version']);
    return typeof res.version === 'string' && res.version ? res.version : null;
  } catch {
    return null;
  }
}

export interface StreamUpdateOutcome {
  code: number;
  preflightError?: ErrorDetail;
}

export async function streamUpdate(
  args: string[],
  onEvent: (event: UpdateEvent) => void,
  signal?: AbortSignal,
): Promise<StreamUpdateOutcome> {
  const parser = new NdjsonParser();
  let sawFailedTerminal = false;

  const handleRaw = (raw: unknown) => {
    const ev = parseUpdateEvent(raw);
    if (!ev) return;
    if (ev.phase === 'failed') sawFailedTerminal = true;
    onEvent(ev);
  };

  let result;
  try {
    result = await getBridge().run(args, {
      signal,
      onStdoutChunk: (chunk) => {
        for (const raw of parser.push(chunk)) handleRaw(raw);
      },
    });
    for (const raw of parser.flush()) handleRaw(raw);
  } catch (err) {
    const detail = err instanceof Error ? err.message : String(err);
    return { code: 1, preflightError: { code: 'bridge_error', message: detail } };
  }

  if (result.code !== 0 && !sawFailedTerminal) {
    return {
      code: result.code,
      preflightError: parseErrorEnvelope(result.stderr, result.stdout),
    };
  }
  return { code: result.code };
}
