import type { UpdateEvent } from './types';

export class NdjsonParser {
  private decoder = new TextDecoder('utf-8');
  private buffer = '';

  push(chunk: string | Uint8Array): unknown[] {
    this.buffer += typeof chunk === 'string' ? chunk : this.decoder.decode(chunk, { stream: true });
    return this.drain(false);
  }

  flush(): unknown[] {
    this.buffer += this.decoder.decode();
    return this.drain(true);
  }

  private drain(flushTail: boolean): unknown[] {
    const events: unknown[] = [];
    let idx = this.buffer.indexOf('\n');
    while (idx !== -1) {
      const line = this.buffer.slice(0, idx).trim();
      this.buffer = this.buffer.slice(idx + 1);
      if (line) {
        try {
          events.push(JSON.parse(line));
        } catch {
          // Ignore malformed NDJSON lines rather than aborting the whole stream.
        }
      }
      idx = this.buffer.indexOf('\n');
    }
    if (flushTail) {
      const tail = this.buffer.trim();
      this.buffer = '';
      if (tail) {
        try {
          events.push(JSON.parse(tail));
        } catch {
          // Ignore trailing partial line.
        }
      }
    }
    return events;
  }
}

function asNullableString(value: unknown): string | null {
  return typeof value === 'string' ? value : null;
}

export function parseUpdateEvent(raw: unknown): UpdateEvent | null {
  if (!raw || typeof raw !== 'object') return null;
  const obj = raw as Record<string, unknown>;
  switch (obj.phase) {
    case 'checking':
      return { phase: 'checking' };
    case 'update_available':
      return {
        phase: 'update_available',
        installed: asNullableString(obj.installed),
        latest: String(obj.latest ?? ''),
      };
    case 'up_to_date':
      return {
        phase: 'up_to_date',
        installed: asNullableString(obj.installed),
        latest: String(obj.latest ?? ''),
      };
    case 'downloading':
      return { phase: 'downloading', target: String(obj.target ?? '') };
    case 'installing':
      return { phase: 'installing', target: String(obj.target ?? '') };
    case 'updated':
      return { phase: 'updated', version: String(obj.version ?? '') };
    case 'rolling_back':
      return { phase: 'rolling_back' };
    case 'rolled_back':
      return { phase: 'rolled_back', version: asNullableString(obj.version) };
    case 'failed': {
      const err = (obj.error && typeof obj.error === 'object' ? obj.error : {}) as Record<string, unknown>;
      return {
        phase: 'failed',
        stage: String(obj.stage ?? 'unknown'),
        error: {
          code: String(err.code ?? 'unknown'),
          message: String(err.message ?? '未知错误'),
        },
      };
    }
    default:
      return null;
  }
}
