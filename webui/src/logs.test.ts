import { describe, expect, it } from 'vitest';
import { classifyLogLine } from './logs';

describe('classifyLogLine', () => {
  it('classifies error levels and error= fields', () => {
    expect(classifyLogLine('2026-12-31 10:00:00 ERROR outbound failed')).toBe('error');
    expect(classifyLogLine('FATAL: runtime panic')).toBe('error');
    expect(classifyLogLine('panic: PANIC recovered')).toBe('error');
    expect(classifyLogLine('dial tcp failed error="connection refused"')).toBe('error');
    expect(classifyLogLine('level=ERROR msg="check failed"')).toBe('error');
  });

  it('classifies WARN before INFO and supports WARNING', () => {
    expect(classifyLogLine('WARN deprecated config field')).toBe('warn');
    expect(classifyLogLine('WARNING memory high')).toBe('warn');
  });

  it('classifies INFO, DEBUG and TRACE', () => {
    expect(classifyLogLine('[INFO] inbound started')).toBe('info');
    expect(classifyLogLine('DEBUG connection match rule-1')).toBe('debug');
    expect(classifyLogLine('TRACE packet bytes')).toBe('debug');
  });

  it('returns plain for lines without level tokens', () => {
    expect(classifyLogLine('')).toBe('plain');
    expect(classifyLogLine('sing-box started at 10:00:00')).toBe('plain');
    expect(classifyLogLine('informational notice')).toBe('plain');
  });
});
