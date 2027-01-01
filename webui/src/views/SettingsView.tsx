import { createEffect, createSignal, onCleanup, onMount, Show } from 'solid-js';
import { getCoreVersion, streamUpdate } from '../api';
import { Modal } from '../components/Modal';
import { ArrowRightIcon, ChevronRightIcon } from '../icons';
import { setAmoled, setThemeMode, themeMode, type ThemeMode, amoled } from '../theme';
import { hideToast, showToast } from '../toast';
import { initialUpdateState, reduceUpdateState, type UpdateState } from '../update-machine';
import { updateStatusHint, setUpdateStatusHint } from '../update-notice';

const THEME_OPTIONS: Array<{ value: ThemeMode; label: string }> = [
  { value: 'system', label: '跟随系统' },
  { value: 'light', label: '浅色' },
  { value: 'dark', label: '深色' },
];

export function SettingsView() {
  const [installedVersion, setInstalledVersion] = createSignal<string | null>(null);
  const [uState, setUState] = createSignal<UpdateState>(initialUpdateState);
  const lifetimeAbort = new AbortController();

  const dispatch = (action: Parameters<typeof reduceUpdateState>[1]) => {
    setUState((prev) => reduceUpdateState(prev, action));
  };

  onCleanup(() => {
    lifetimeAbort.abort();
  });

  async function refreshVersion() {
    const v = await getCoreVersion();
    setInstalledVersion(v);
  }

  onMount(() => {
    void refreshVersion();
  });

  createEffect(() => {
    const s = uState();
    // Sync the session-wide hint before the dismiss below resets the state.
    if (s.kind === 'update_available') setUpdateStatusHint('available');
    if (s.kind === 'up_to_date') setUpdateStatusHint('up_to_date');
    if (s.kind === 'applying' || s.kind === 'rolling_back' || s.kind === 'updated') {
      setUpdateStatusHint(null);
    }
    if (s.kind === 'up_to_date') {
      setInstalledVersion(s.installed ?? s.latest);
      showToast('已是最新版本');
      dispatch({ type: 'dismiss' });
    }
  });

  const statusText = () => {
    const hint = updateStatusHint();
    if (hint === 'available') return '有新版本可用';
    if (hint === 'up_to_date') return '已是最新版本';
    return null;
  };

  const updateBusy = () => {
    const k = uState().kind;
    return k === 'checking' || k === 'applying' || k === 'rolling_back';
  };

  async function runCheck() {
    if (updateBusy()) return;
    dispatch({ type: 'start_check' });
    const toastId = showToast('正在检查更新', 0);
    try {
      const outcome = await streamUpdate(
        ['update', 'check'],
        (ev) => dispatch({ type: 'event', event: ev }),
        lifetimeAbort.signal,
      );
      if (outcome.preflightError) {
        dispatch({ type: 'preflight_error', error: outcome.preflightError });
        if (!lifetimeAbort.signal.aborted) showToast(outcome.preflightError.message);
      }
    } finally {
      hideToast(toastId);
    }
  }

  async function runApply(latest: string) {
    dispatch({ type: 'start_apply', target: latest });
    const outcome = await streamUpdate(
      ['update', 'apply', '--version', latest],
      (ev) => {
        dispatch({ type: 'event', event: ev });
        if (ev.phase === 'updated') setInstalledVersion(ev.version);
      },
      lifetimeAbort.signal,
    );
    if (outcome.preflightError) {
      dispatch({
        type: 'event',
        event: { phase: 'failed', stage: 'install', error: outcome.preflightError },
      });
      if (!lifetimeAbort.signal.aborted) showToast(outcome.preflightError.message);
    }
  }

  async function runRollback() {
    dispatch({ type: 'start_rollback' });
    const outcome = await streamUpdate(
      ['update', 'rollback'],
      (ev) => {
        dispatch({ type: 'event', event: ev });
        if (ev.phase === 'rolled_back') setInstalledVersion(ev.version);
      },
      lifetimeAbort.signal,
    );
    if (outcome.preflightError) {
      dispatch({
        type: 'event',
        event: { phase: 'failed', stage: 'rollback', error: outcome.preflightError },
      });
      if (!lifetimeAbort.signal.aborted) showToast(outcome.preflightError.message);
    }
  }

  async function finishUpdated(fallbackVersion: string) {
    dispatch({ type: 'dismiss' });
    const v = await getCoreVersion();
    setInstalledVersion(v ?? fallbackVersion);
  }

  async function finishRolledBack() {
    dispatch({ type: 'dismiss' });
    await refreshVersion();
  }

  const availableInfo = () => {
    const s = uState();
    return s.kind === 'update_available' ? s : null;
  };
  const applyInfo = () => {
    const s = uState();
    return s.kind === 'applying' ? s : null;
  };
  const updatedInfo = () => {
    const s = uState();
    return s.kind === 'updated' ? s : null;
  };
  const failedInfo = () => {
    const s = uState();
    return s.kind === 'failed' ? s : null;
  };
  const rolledBackInfo = () => {
    const s = uState();
    return s.kind === 'rolled_back' ? s : null;
  };
  const rollbackFailedInfo = () => {
    const s = uState();
    return s.kind === 'rollback_failed' ? s : null;
  };

  return (
    <div class="page settings-page">
      <h1 class="page-title">设置</h1>

      <section class="card settings-card" aria-labelledby="appearance-heading">
        <h2 class="section-title" id="appearance-heading">外观</h2>

        <div class="setting-block">
          <div class="setting-label">主题</div>
          <div class="segmented" role="radiogroup" aria-label="主题">
            {THEME_OPTIONS.map((opt) => (
              <button
                type="button"
                role="radio"
                aria-checked={themeMode() === opt.value}
                class={`segment-btn ${themeMode() === opt.value ? 'active' : ''}`}
                onClick={() => setThemeMode(opt.value)}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-text">
            <div class="setting-label">AMOLED 纯黑</div>
            <div class="setting-desc">深色模式下使用纯黑背景，降低 OLED 屏幕功耗</div>
          </div>
          <label class="switch">
            <input
              type="checkbox"
              role="switch"
              aria-label="AMOLED 纯黑"
              checked={amoled()}
              onInput={(ev) => setAmoled(ev.currentTarget.checked)}
            />
            <span class="switch-track" aria-hidden="true"><span class="switch-thumb" /></span>
          </label>
        </div>
      </section>

      <section class="card settings-card" aria-labelledby="core-heading">
        <h2 class="section-title" id="core-heading">核心</h2>
        <button
          type="button"
          class="setting-row setting-row-button"
          data-testid="check-update-row"
          disabled={updateBusy()}
          onClick={() => void runCheck()}
        >
          <span class="setting-label">检查更新</span>
          <span class="setting-trailing">
            <span class="version-value" data-testid="installed-version">{statusText() ?? installedVersion() ?? '未知'}</span>
            <span class="row-chevron" aria-hidden="true"><ChevronRightIcon size={18} /></span>
          </span>
        </button>
      </section>

      <Show when={availableInfo()}>
        {(info) => (
          <Modal
            title="发现新版本"
            onClose={() => dispatch({ type: 'dismiss' })}
            actions={
              <>
                <button type="button" class="btn btn-secondary" onClick={() => dispatch({ type: 'dismiss' })}>取消</button>
                <button type="button" class="btn btn-primary" onClick={() => void runApply(info().latest)}>立即升级</button>
              </>
            }
          >
            <div class="version-compare">
              <div class="version-box">
                <span class="version-caption">当前版本</span>
                <strong>{info().installed ?? '未安装'}</strong>
              </div>
              <span class="version-arrow" aria-hidden="true"><ArrowRightIcon size={18} /></span>
              <div class="version-box highlight">
                <span class="version-caption">最新版本</span>
                <strong>{info().latest}</strong>
              </div>
            </div>
          </Modal>
        )}
      </Show>

      <Show when={applyInfo()}>
        {(info) => (
          <Modal title="正在更新" dismissible={false}>
            <div class="progress-body">
              <span class="spinner" aria-hidden="true" />
              <p class="progress-label">{info().step === 'downloading' ? '下载中…' : '更新中…'}</p>
              <p class="muted small">目标版本 {info().target}，请勿关闭或重启设备</p>
            </div>
          </Modal>
        )}
      </Show>

      <Show when={updatedInfo()}>
        {(info) => (
          <Modal
            title="更新成功"
            onClose={() => void finishUpdated(info().version)}
            actions={
              <button type="button" class="btn btn-primary" onClick={() => void finishUpdated(info().version)}>完成</button>
            }
          >
            <p>核心已成功更新至 <strong>{info().version}</strong></p>
          </Modal>
        )}
      </Show>

      <Show when={failedInfo()}>
        {(info) => (
          <Modal
            title={info().stage === 'download' ? '下载失败' : '更新失败'}
            onClose={() => dispatch({ type: 'dismiss' })}
            actions={
              <>
                <button type="button" class="btn btn-secondary" onClick={() => dispatch({ type: 'dismiss' })}>关闭</button>
                <button type="button" class="btn btn-danger" onClick={() => void runRollback()}>回滚旧核心</button>
              </>
            }
          >
            <p class="failure-message">
              {info().stage === 'download' ? '新版本下载未完成，当前核心未受影响。' : '更新过程中断，核心可能处于不可用状态。'}
            </p>
            <details class="error-details">
              <summary>错误详情</summary>
              <div class="error-detail-body">
                <p class="error-code">代码：{info().code}</p>
                <p class="error-message">{info().message}</p>
              </div>
            </details>
          </Modal>
        )}
      </Show>

      <Show when={uState().kind === 'rolling_back'}>
        <Modal title="回滚旧核心" dismissible={false}>
          <div class="progress-body">
            <span class="spinner" aria-hidden="true" />
            <p class="progress-label">回滚中…</p>
          </div>
        </Modal>
      </Show>

      <Show when={rolledBackInfo()}>
        {(info) => (
          <Modal
            title="回滚完成"
            onClose={() => void finishRolledBack()}
            actions={<button type="button" class="btn btn-primary" onClick={() => void finishRolledBack()}>关闭</button>}
          >
            <p>{`已回滚到 ${info().version ?? '未知版本'}`}</p>
          </Modal>
        )}
      </Show>

      <Show when={rollbackFailedInfo()}>
        {(info) => (
          <Modal
            title="回滚失败"
            onClose={() => dispatch({ type: 'dismiss' })}
            actions={<button type="button" class="btn btn-primary" onClick={() => dispatch({ type: 'dismiss' })}>关闭</button>}
          >
            <p class="failure-message">{info().message}</p>
            <p class="muted small">错误代码：{info().code}</p>
          </Modal>
        )}
      </Show>
    </div>
  );
}
