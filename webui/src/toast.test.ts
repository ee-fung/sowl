import { afterEach, describe, expect, it, vi } from 'vitest';
import { hideToast, showToast, toasts } from './toast';

describe('toast', () => {
  afterEach(() => {
    vi.useRealTimers();
    for (const item of toasts()) hideToast(item.id);
  });

  it('auto-removes a timed toast after its duration', () => {
    vi.useFakeTimers();
    showToast('已是最新版本', 1000);
    expect(toasts()).toHaveLength(1);
    vi.advanceTimersByTime(999);
    expect(toasts()).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(toasts()).toHaveLength(0);
  });

  it('keeps a toast with non-positive duration until hideToast', () => {
    vi.useFakeTimers();
    const id = showToast('正在检查更新', 0);
    vi.advanceTimersByTime(60_000);
    expect(toasts().map((item) => item.text)).toEqual(['正在检查更新']);
    hideToast(id);
    expect(toasts()).toHaveLength(0);
  });

  it('hideToast only removes the matching toast', () => {
    const first = showToast('a', 0);
    showToast('b', 0);
    hideToast(first);
    expect(toasts().map((item) => item.text)).toEqual(['b']);
  });
});
