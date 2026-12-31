import { createSignal } from 'solid-js';

export type Route = 'home' | 'settings' | 'logs' | 'dashboard';

const [route, setRouteSignal] = createSignal<Route>('home');
export { route };

let stack: Route[] = ['home'];
let initialized = false;
let suppressPop = 0;

function parseHistoryRoute(state: unknown): Route {
  if (state && typeof state === 'object') {
    const r = (state as { sowlRoute?: unknown }).sowlRoute;
    if (r === 'home' || r === 'settings' || r === 'logs' || r === 'dashboard') return r;
  }
  return 'home';
}

export function initRouter(): void {
  if (initialized || typeof window === 'undefined') return;
  initialized = true;
  history.replaceState({ sowlRoute: route() }, '');
  window.addEventListener('popstate', (ev: PopStateEvent) => {
    if (suppressPop > 0) {
      suppressPop -= 1;
      return;
    }
    const next = parseHistoryRoute(ev.state);
    const idx = stack.lastIndexOf(next);
    if (idx >= 0) stack = stack.slice(0, idx + 1);
    else stack = [...stack, next];
    setRouteSignal(next);
  });
}

export function navigate(next: Route): void {
  if (route() === next) return;
  stack.push(next);
  try {
    history.pushState({ sowlRoute: next }, '');
  } catch {
    // History API may be restricted in some WebViews.
  }
  setRouteSignal(next);
}

export function goBack(): void {
  if (stack.length > 1) {
    stack.pop();
    const prev = stack[stack.length - 1] ?? 'home';
    suppressPop += 1;
    try {
      history.back();
    } catch {
      suppressPop = Math.max(0, suppressPop - 1);
    }
    setRouteSignal(prev);
  } else {
    navigate('home');
  }
}
