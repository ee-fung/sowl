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
      if (line) this.pushParsed(line, events);
      idx = this.buffer.indexOf('\n');
    }
    // KernelSU's spawn streams one stdout line per event without the trailing
    // newline, so also consume complete JSON values that lack a separator.
    this.consumeCompleteValues(events);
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

  private pushParsed(raw: string, events: unknown[]): void {
    try {
      events.push(JSON.parse(raw));
    } catch {
      // Ignore malformed lines rather than aborting the whole stream.
    }
  }

  private consumeCompleteValues(events: unknown[]): void {
    for (;;) {
      let start = 0;
      while (start < this.buffer.length && /\s/.test(this.buffer[start])) start += 1;
      if (start >= this.buffer.length) {
        this.buffer = '';
        return;
      }
      const end = completeJsonValueEnd(this.buffer, start);
      if (end === -1) return;
      const raw = this.buffer.slice(start, end);
      this.buffer = this.buffer.slice(end);
      this.pushParsed(raw, events);
    }
  }
}

function completeJsonValueEnd(text: string, start: number): number {
  const open = text[start];
  if (open !== '{' && open !== '[') return -1;
  let depth = 0;
  let inString = false;
  let escaped = false;
  for (let i = start; i < text.length; i += 1) {
    const ch = text[i];
    if (inString) {
      if (escaped) escaped = false;
      else if (ch === '\\') escaped = true;
      else if (ch === '"') inString = false;
      continue;
    }
    if (ch === '"') {
      inString = true;
    } else if (ch === '{' || ch === '[') {
      depth += 1;
    } else if (ch === '}' || ch === ']') {
      depth -= 1;
      if (depth === 0) return i + 1;
    }
  }
  return -1;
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
