import { describe, expect, it } from 'vitest';
import { NdjsonParser, parseUpdateEvent } from './ndjson';

describe('NdjsonParser', () => {
  it('reassembles JSON lines split across arbitrary string chunks', () => {
    const parser = new NdjsonParser();
    const line1 = '{"phase":"checking"}\n';
    const line2 = '{"phase":"update_available","installed":"1.14.0","latest":"1.14.12"}\n';
    const full = line1 + line2;

    const out: unknown[] = [];
    const cuts = [3, 11, 12, 19, 40, 47, 63, full.length - 2];
    let prev = 0;
    for (const cut of cuts) {
      out.push(...parser.push(full.slice(prev, cut)));
      prev = cut;
    }
    out.push(...parser.push(full.slice(prev)));
    out.push(...parser.flush());

    expect(out).toEqual([
      { phase: 'checking' },
      { phase: 'update_available', installed: '1.14.0', latest: '1.14.12' },
    ]);
  });

  it('decodes multibyte UTF-8 split across byte chunks using streaming TextDecoder', () => {
    const parser = new NdjsonParser();
    const json = '{"phase":"failed","stage":"download","error":{"code":"download_failed","message":"下载核心失败：网络错误"}}\n';
    const bytes = new TextEncoder().encode(json);
    // Find a 3-byte Chinese character's interior byte boundaries.
    const firstCnByte = bytes.indexOf(0xe4);
    expect(firstCnByte).toBeGreaterThan(0);

    const a = bytes.slice(0, firstCnByte + 1);
    const b = bytes.slice(firstCnByte + 1, firstCnByte + 2);
    const c = bytes.slice(firstCnByte + 2, firstCnByte + 5);
    const d = bytes.slice(firstCnByte + 5);

    const collected: Array<Record<string, unknown>> = [];
    for (const part of [a, b, c, d]) {
      for (const item of parser.push(part)) collected.push(item as Record<string, unknown>);
    }
    for (const item of parser.flush()) collected.push(item as Record<string, unknown>);

    expect(collected).toHaveLength(1);
    expect((collected[0].error as { message: string }).message).toBe('下载核心失败：网络错误');
    expect(JSON.stringify(collected[0])).not.toContain('\uFFFD');
  });

  it('handles string chunks split between UTF-16 surrogate halves and CRLF endings', () => {
    const parser = new NdjsonParser();
    const text = '{"phase":"rolled_back","version":"1.0🚀"}\r\n';
    const emojiIdx = text.indexOf('🚀');
    const high = text.slice(0, emojiIdx + 1);
    const low = text.slice(emojiIdx + 1);
    const out = [...parser.push(high), ...parser.push(low), ...parser.flush()];
    expect(out).toEqual([{ phase: 'rolled_back', version: '1.0🚀' }]);
  });

  it('emits a final line without trailing newline and skips malformed lines', () => {
    const parser = new NdjsonParser();
    expect(parser.push('not-json\n{"phase":"checking"}\n{"phase":"upda')).toEqual([{ phase: 'checking' }]);
    expect(parser.flush()).toEqual([]);
    expect(parser.push('{"phase":"rolled_back","version":null}')).toEqual([
      { phase: 'rolled_back', version: null },
    ]);
    expect(parser.flush()).toEqual([]);
  });

  it('handles KernelSU line events emitted without trailing newlines', () => {
    const parser = new NdjsonParser();
    expect(parser.push('{"phase":"checking"}')).toEqual([{ phase: 'checking' }]);
    expect(parser.push('{"phase":"update_available","installed":"1.14.10","latest":"1.14.13"}')).toEqual([
      { phase: 'update_available', installed: '1.14.10', latest: '1.14.13' },
    ]);
    expect(parser.flush()).toEqual([]);
  });

  it('handles complete JSON values split across newline-less chunks and concatenated values', () => {
    const parser = new NdjsonParser();
    expect(parser.push('{"phase":"chec')).toEqual([]);
    expect(parser.push('king"}{"phase":"up_to_date","installed":"1.14.13","latest":"1.14.13"}')).toEqual([
      { phase: 'checking' },
      { phase: 'up_to_date', installed: '1.14.13', latest: '1.14.13' },
    ]);
    expect(parser.push('{"error":"brace } in string","nested":{"a":1}}')).toEqual([
      { error: 'brace } in string', nested: { a: 1 } },
    ]);
    expect(parser.flush()).toEqual([]);
  });

  it('parseUpdateEvent validates and normalizes event shapes', () => {
    expect(parseUpdateEvent({ phase: 'checking' })).toEqual({ phase: 'checking' });
    expect(parseUpdateEvent({ phase: 'update_available', installed: null, latest: '1.14.12' })).toEqual({
      phase: 'update_available',
      installed: null,
      latest: '1.14.12',
    });
    expect(parseUpdateEvent({ phase: 'failed', stage: 'install', error: { code: 'config_invalid', message: 'bad cfg' } })).toEqual({
      phase: 'failed',
      stage: 'install',
      error: { code: 'config_invalid', message: 'bad cfg' },
    });
    expect(parseUpdateEvent({ phase: 'mystery' })).toBeNull();
    expect(parseUpdateEvent('raw string')).toBeNull();
    expect(parseUpdateEvent(null)).toBeNull();
  });
});
