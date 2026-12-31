import { createSignal, onCleanup, onMount, Show } from 'solid-js';
import { ChevronLeftIcon } from '../icons';
import { goBack } from '../router';

const DASHBOARD_URL = 'http://127.0.0.1:9090/dashboard/';

export async function probeDashboard(signal: AbortSignal): Promise<{ ok: boolean; title: string }> {
  try {
    const res = await fetch(DASHBOARD_URL, { cache: 'no-store', signal });
    if (!res.ok) return { ok: false, title: 'WebUI' };
    let title = 'WebUI';
    try {
      const html = await res.text();
      const doc = new DOMParser().parseFromString(html, 'text/html');
      const rawTitle = doc.querySelector('title')?.textContent?.trim();
      if (rawTitle) title = rawTitle;
    } catch {
      // Keep fallback title if body cannot be read.
    }
    return { ok: true, title };
  } catch (err) {
    if (signal.aborted) return { ok: false, title: 'WebUI' };
    if (err instanceof TypeError) {
      try {
        await fetch(DASHBOARD_URL, { mode: 'no-cors', cache: 'no-store', signal });
        if (signal.aborted) return { ok: false, title: 'WebUI' };
        return { ok: true, title: 'WebUI' };
      } catch {
        return { ok: false, title: 'WebUI' };
      }
    }
    return { ok: false, title: 'WebUI' };
  }
}

export function DashboardView() {
  const [state, setState] = createSignal<'loading' | 'ready' | 'error'>('loading');
  const [frameTitle, setFrameTitle] = createSignal('WebUI');
  let controller: AbortController | null = null;

  async function load() {
    controller?.abort();
    const ctrl = new AbortController();
    controller = ctrl;
    setState('loading');
    const result = await probeDashboard(ctrl.signal);
    if (ctrl.signal.aborted || controller !== ctrl) return;
    if (result.ok) {
      setFrameTitle(result.title);
      setState('ready');
    } else {
      setState('error');
    }
  }

  onMount(() => {
    void load();
  });

  onCleanup(() => {
    controller?.abort();
  });

  return (
    <div class="page subpage dashboard-page">
      <header class="sub-header">
        <button type="button" class="icon-btn" aria-label="返回" onClick={() => goBack()}>
          <ChevronLeftIcon />
        </button>
        <h1 class="sub-title">仪表盘</h1>
        <span class="sub-header-spacer" />
      </header>

      <Show when={state() === 'loading'}>
        <div class="card empty-state" aria-busy="true" role="status">
          <p>正在连接仪表盘…</p>
        </div>
      </Show>

      <Show when={state() === 'error'}>
        <div class="card empty-state error-state" role="alert">
          <p class="dashboard-error-text">加载失败：仪表盘没有响应</p>
          <p class="muted small">请确认 sing-box 已启动且外部控制器监听在 127.0.0.1:9090</p>
          <button type="button" class="btn btn-primary" onClick={() => void load()}>重试</button>
        </div>
      </Show>

      <Show when={state() === 'ready'}>
        <div class="card dashboard-frame-card">
          <iframe
            src={DASHBOARD_URL}
            title={frameTitle()}
            class="dashboard-iframe"
            allow="clipboard-read; clipboard-write"
          />
        </div>
      </Show>
    </div>
  );
}
