import { createSignal } from 'solid-js';
import { getBridge } from './bridge';

export interface ToastItem {
  id: number;
  text: string;
}

const [toasts, setToasts] = createSignal<ToastItem[]>([]);
export { toasts };

let nextId = 1;

/** `durationMs <= 0` keeps the toast on screen until `hideToast(id)` is called. */
export function showToast(text: string, durationMs = 3200): number {
  const id = nextId++;
  try {
    getBridge().nativeToast(text);
  } catch {
    // Never let toast bridge failures break UI flows.
  }
  if (typeof window !== 'undefined') {
    const w = window as unknown as { __SOWL_TOASTS__?: string[] };
    w.__SOWL_TOASTS__ = [...(w.__SOWL_TOASTS__ ?? []), text];
  }
  setToasts((prev) => [...prev.slice(-2), { id, text }]);
  if (durationMs > 0) {
    setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, durationMs);
  }
  return id;
}

export function hideToast(id: number): void {
  setToasts((prev) => prev.filter((item) => item.id !== id));
}
