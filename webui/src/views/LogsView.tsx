import { createMemo, createSignal, For, onMount, Show } from 'solid-js';
import { getLogs, SowlCommandError } from '../api';
import { ChevronLeftIcon, RefreshCwIcon } from '../icons';
import { classifyLogLine } from '../logs';
import { goBack } from '../router';
import type { ErrorDetail, LogsResult } from '../types';

export function LogsView() {
  const [data, setData] = createSignal<LogsResult | null>(null);
  const [error, setError] = createSignal<ErrorDetail | null>(null);
  const [loading, setLoading] = createSignal(false);
  let viewerRef: HTMLDivElement | undefined;
  let autoScrolled = false;

  async function load() {
    if (loading()) return;
    setLoading(true);
    try {
      const res = await getLogs();
      setData(res);
      setError(null);
      if (!autoScrolled) {
        autoScrolled = true;
        requestAnimationFrame(() => {
          if (viewerRef) viewerRef.scrollTop = viewerRef.scrollHeight;
        });
      }
    } catch (err) {
      if (err instanceof SowlCommandError) {
        setError(err.detail);
      } else {
        setError({ code: 'unknown', message: err instanceof Error ? err.message : String(err) });
      }
    } finally {
      setLoading(false);
    }
  }

  onMount(() => {
    void load();
  });

  const lines = createMemo(() => {
    const content = data()?.content ?? '';
    if (!content) return [];
    const parts = content.split('\n');
    if (parts[parts.length - 1] === '') parts.pop();
    return parts;
  });

  return (
    <div class="page subpage logs-page">
      <header class="sub-header">
        <button type="button" class="icon-btn" aria-label="返回" onClick={() => goBack()}>
          <ChevronLeftIcon />
        </button>
        <h1 class="sub-title">日志</h1>
        <button
          type="button"
          class="btn btn-ghost btn-sm"
          disabled={loading()}
          onClick={() => void load()}
        >
          <RefreshCwIcon size={16} />
          <span>刷新</span>
        </button>
      </header>

      <div class="logs-content" aria-busy={loading()}>
        <Show when={loading()}>
          <div class="loading-bar" role="status">加载中…</div>
        </Show>

        <Show when={!loading() && error()?.code === 'log_missing'}>
          <div class="card empty-state" role="status">
            <p>日志文件不存在：还没启动过，或启动日志已被删除</p>
          </div>
        </Show>

        <Show when={!loading() && error() && error()?.code !== 'log_missing'}>
          <div class="card empty-state error-state" role="alert">
            <p>日志加载失败</p>
            <p class="muted small">{error()?.message}</p>
            <button type="button" class="btn btn-secondary" onClick={() => void load()}>重试</button>
          </div>
        </Show>

        <Show when={data() && !error()}>
          <Show when={data()?.truncated}>
            <div class="banner banner-warn">日志过长，仅显示末尾 64 KiB</div>
          </Show>
          <Show
            when={lines().length > 0}
            fallback={<div class="card empty-state"><p>空空如也</p></div>}
          >
            <div class="card log-card">
              <div class="log-viewer" ref={viewerRef} data-testid="log-viewer">
                <For each={lines()}>
                  {(line) => <div class={`log-line log-${classifyLogLine(line)}`}>{line || ' '}</div>}
                </For>
              </div>
            </div>
          </Show>
        </Show>
      </div>
    </div>
  );
}
