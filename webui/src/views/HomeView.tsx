import { createSignal, onCleanup, onMount, Show } from 'solid-js';
import { getLogs, getStatus, restartService, SowlCommandError, startService, stopService } from '../api';
import { formatUptime } from '../format';
import { LayoutDashboardIcon, FileTextIcon, ShieldCheckIcon } from '../icons';
import { Modal } from '../components/Modal';
import { navigate } from '../router';
import { showToast } from '../toast';
import type { ServiceStatus } from '../types';

interface FailureDialogData {
  title: string;
  message: string;
  logText: string;
  logNote: string;
}

const STATUS_LABELS: Record<string, string> = {
  running: '运行中',
  stopped: '已停止',
  starting: '正在启动',
  restarting: '正在重启',
  failed: '异常停止',
};

const BUSY_LABELS: Record<'start' | 'restart' | 'stop', string> = {
  start: '正在启动',
  restart: '正在重启',
  stop: '正在停止',
};

export function HomeView() {
  const [status, setStatus] = createSignal<ServiceStatus | null>(null);
  const [busyAction, setBusyAction] = createSignal<'start' | 'restart' | 'stop' | null>(null);
  const [failure, setFailure] = createSignal<FailureDialogData | null>(null);
  let pollInFlight = false;

  async function refreshStatus() {
    if (pollInFlight) return;
    pollInFlight = true;
    try {
      const s = await getStatus();
      setStatus(s);
    } catch {
      // Keep last known status; null initial state renders 状态未知.
    } finally {
      pollInFlight = false;
    }
  }

  onMount(() => {
    void refreshStatus();
    const timer = setInterval(() => {
      if (busyAction()) return;
      void refreshStatus();
    }, 3000);
    onCleanup(() => clearInterval(timer));
  });

  const stateName = () => status()?.state ?? 'unknown';
  const statusLabel = () => {
    const b = busyAction();
    return b ? BUSY_LABELS[b] : (STATUS_LABELS[stateName()] ?? '状态未知');
  };
  const dotClass = () => {
    if (busyAction()) return 'status-dot dot-warn pulse';
    const s = stateName();
    if (s === 'running') return 'status-dot dot-running';
    if (s === 'stopped') return 'status-dot dot-stopped';
    if (s === 'starting' || s === 'restarting') return 'status-dot dot-warn pulse';
    if (s === 'failed') return 'status-dot dot-failed';
    return 'status-dot dot-stopped';
  };

  const subtitle = () => {
    const s = status();
    if (busyAction() || !s || s.state !== 'running') return null;
    return `PID ${s.pid} · 已运行 ${formatUptime(s.uptime_secs)}`;
  };

  function describeError(err: unknown): string {
    if (err instanceof SowlCommandError) return err.detail.message;
    if (err instanceof Error) return err.message;
    return String(err ?? '未知错误');
  }

  async function runControl(kind: 'start' | 'restart' | 'stop') {
    if (busyAction()) return;
    setBusyAction(kind);
    try {
      if (kind === 'start') {
        await startService();
        showToast('已启动');
      } else if (kind === 'restart') {
        await restartService();
        showToast('已重启');
      } else {
        await stopService();
        showToast('已停止');
      }
    } catch (err) {
      if (kind === 'stop') {
        showToast(describeError(err));
      } else {
        const message = describeError(err);
        let logText = '';
        let logNote = '';
        try {
          const logs = await getLogs();
          logText = logs.content;
          if (!logText) logNote = '（日志为空）';
        } catch (logErr) {
          if (logErr instanceof SowlCommandError && logErr.code === 'log_missing') {
            logNote = '暂无启动日志：日志文件不存在';
          } else {
            logNote = '无法读取启动日志';
          }
        }
        setFailure({
          title: kind === 'restart' ? '重启失败' : '启动失败',
          message,
          logText,
          logNote,
        });
      }
    } finally {
      setBusyAction(null);
      void refreshStatus();
    }
  }

  const isRunning = () => stateName() === 'running';

  return (
    <div class="page home-page">
      <header class="brand-header">
        <div class="brand-mark"><ShieldCheckIcon /></div>
        <div>
          <h1 class="brand-title">Sowl</h1>
          <p class="brand-subtitle">sing-box 透明代理</p>
        </div>
      </header>

      <section class="card status-card" data-testid="status-card" aria-label="服务状态">
        <div class="status-heading">
          <span class={dotClass()} aria-hidden="true" />
          <h2 class="status-label">{statusLabel()}</h2>
        </div>
        <Show when={subtitle()}>
          {(text) => <p class="status-subtitle">{text()}</p>}
        </Show>

        <div class="action-row">
          <Show
            when={isRunning()}
            fallback={
              <button
                type="button"
                class="btn btn-primary btn-lg btn-flex"
                disabled={busyAction() !== null || stateName() === 'starting' || stateName() === 'restarting'}
                onClick={() => void runControl('start')}
              >
                启动
              </button>
            }
          >
            <button
              type="button"
              class="btn btn-warning btn-lg btn-flex"
              disabled={busyAction() !== null}
              onClick={() => void runControl('restart')}
            >
              重启
            </button>
            <button
              type="button"
              class="btn btn-danger btn-lg btn-flex"
              disabled={busyAction() !== null}
              onClick={() => void runControl('stop')}
            >
              停止
            </button>
          </Show>
        </div>
      </section>

      <div class="nav-grid">
        <button type="button" class="card nav-card" onClick={() => navigate('dashboard')}>
          <span class="nav-card-icon"><LayoutDashboardIcon /></span>
          <span class="nav-card-text">
            <strong>仪表盘</strong>
            <small>连接与流量面板</small>
          </span>
        </button>
        <button type="button" class="card nav-card" onClick={() => navigate('logs')}>
          <span class="nav-card-icon"><FileTextIcon /></span>
          <span class="nav-card-text">
            <strong>查看日志</strong>
            <small>启动与运行记录</small>
          </span>
        </button>
      </div>

      <Show when={failure()}>
        {(f) => (
          <Modal
            title={f().title}
            onClose={() => setFailure(null)}
            actions={<button type="button" class="btn btn-primary" onClick={() => setFailure(null)}>关闭</button>}
          >
            <p class="failure-message">{f().message}</p>
            <div class="log-preview-block">
              <div class="log-preview-label">最近启动日志</div>
              {f().logText
                ? <pre class="log-preview">{f().logText}</pre>
                : <p class="muted small">{f().logNote || '暂无日志'}</p>}
            </div>
          </Modal>
        )}
      </Show>
    </div>
  );
}
