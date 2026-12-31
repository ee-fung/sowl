import { createSignal } from 'solid-js';

export type ThemeMode = 'system' | 'light' | 'dark';

const THEME_KEY = 'sowl.theme';
const AMOLED_KEY = 'sowl.amoled';

function readInitialMode(): ThemeMode {
  try {
    const raw = localStorage.getItem(THEME_KEY);
    if (raw === 'light' || raw === 'dark' || raw === 'system') return raw;
  } catch {
    // Storage unavailable.
  }
  return 'system';
}

function readInitialAmoled(): boolean {
  try {
    return localStorage.getItem(AMOLED_KEY) === 'true';
  } catch {
    return false;
  }
}

const [themeMode, setThemeModeSignal] = createSignal<ThemeMode>(readInitialMode());
const [amoled, setAmoledSignal] = createSignal<boolean>(readInitialAmoled());
const [systemDark, setSystemDark] = createSignal<boolean>(false);

export { themeMode, amoled };

export const resolvedTheme = () => (themeMode() === 'system' ? (systemDark() ? 'dark' : 'light') : themeMode());

function applyDomTheme() {
  if (typeof document === 'undefined') return;
  const resolved = resolvedTheme();
  const isAmoled = amoled();
  document.documentElement.dataset.theme = resolved;
  document.documentElement.dataset.amoled = isAmoled ? 'true' : 'false';
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) {
    const bgToken = getComputedStyle(document.documentElement).getPropertyValue('--bg').trim();
    meta.setAttribute('content', bgToken || '#f2f4f9');
  }
}

let initialized = false;

export function initTheme(): void {
  applyDomTheme();
  if (initialized || typeof window === 'undefined') return;
  initialized = true;

  const media = window.matchMedia('(prefers-color-scheme: dark)');
  setSystemDark(media.matches);
  applyDomTheme();
  const onMediaChange = (ev: MediaQueryListEvent) => {
    setSystemDark(ev.matches);
    applyDomTheme();
  };
  if (typeof media.addEventListener === 'function') media.addEventListener('change', onMediaChange);
  else (media as unknown as { addListener?: (fn: (ev: MediaQueryListEvent) => void) => void }).addListener?.(onMediaChange);
}

export function setThemeMode(mode: ThemeMode): void {
  try {
    localStorage.setItem(THEME_KEY, mode);
  } catch {
    // Ignore storage failures.
  }
  setThemeModeSignal(mode);
  applyDomTheme();
}

export function setAmoled(enabled: boolean): void {
  try {
    localStorage.setItem(AMOLED_KEY, String(enabled));
  } catch {
    // Ignore storage failures.
  }
  setAmoledSignal(enabled);
  applyDomTheme();
}
