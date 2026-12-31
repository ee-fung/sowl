import { describe, expect, it } from 'vitest';
import { formatUptime } from './format';

describe('formatUptime', () => {
  it('formats under 60 seconds as 少于 1 分钟', () => {
    expect(formatUptime(0)).toBe('少于 1 分钟');
    expect(formatUptime(1)).toBe('少于 1 分钟');
    expect(formatUptime(59.9)).toBe('少于 1 分钟');
    expect(formatUptime(-5)).toBe('少于 1 分钟');
    expect(formatUptime(Number.NaN)).toBe('少于 1 分钟');
  });

  it('formats exact minutes and compound hours', () => {
    expect(formatUptime(60)).toBe('1 分钟');
    expect(formatUptime(125)).toBe('2 分钟');
    expect(formatUptime(3600)).toBe('1 小时');
    expect(formatUptime(3720)).toBe('1 小时 2 分钟');
    expect(formatUptime(3661)).toBe('1 小时 1 分钟');
  });

  it('caps output at the two highest non-zero units', () => {
    expect(formatUptime(86400)).toBe('1 天');
    expect(formatUptime(90000)).toBe('1 天 1 小时');
    expect(formatUptime(90061)).toBe('1 天 1 小时');
    expect(formatUptime(2 * 86400 + 3 * 3600 + 4 * 60)).toBe('2 天 3 小时');
    expect(formatUptime(2 * 3600 + 0 * 60)).toBe('2 小时');
  });
});
