import { describe, expect, it } from 'vitest';
import { initialUpdateState, reduceUpdateState, type UpdateAction, type UpdateState } from './update-machine';

function runSeq(actions: UpdateAction[]): UpdateState {
  return actions.reduce(reduceUpdateState, initialUpdateState);
}

describe('reduceUpdateState', () => {
  it('progresses through check -> update_available -> apply stages -> updated -> idle', () => {
    const state = runSeq([
      { type: 'start_check' },
      { type: 'event', event: { phase: 'checking' } },
      { type: 'event', event: { phase: 'update_available', installed: '1.14.0', latest: '1.14.12' } },
      { type: 'start_apply', target: '1.14.12' },
      { type: 'event', event: { phase: 'downloading', target: '1.14.12' } },
      { type: 'event', event: { phase: 'installing', target: '1.14.12' } },
      { type: 'event', event: { phase: 'updated', version: '1.14.12' } },
    ]);
    expect(state).toEqual({ kind: 'updated', version: '1.14.12' });
    expect(reduceUpdateState(state, { type: 'dismiss' })).toEqual({ kind: 'idle' });
  });

  it('transitions up_to_date and allows dismiss back to idle', () => {
    const st = runSeq([
      { type: 'start_check' },
      { type: 'event', event: { phase: 'up_to_date', installed: '1.14.12', latest: '1.14.12' } },
    ]);
    expect(st).toEqual({ kind: 'up_to_date', installed: '1.14.12', latest: '1.14.12' });
    expect(reduceUpdateState(st, { type: 'dismiss' })).toEqual({ kind: 'idle' });
  });

  it('supports cancelling update_available and re-checking', () => {
    const st = runSeq([
      { type: 'start_check' },
      { type: 'event', event: { phase: 'update_available', installed: null, latest: '1.14.12' } },
    ]);
    expect(st.kind).toBe('update_available');
    const cancelled = reduceUpdateState(st, { type: 'dismiss' });
    expect(cancelled).toEqual({ kind: 'idle' });
    expect(reduceUpdateState(cancelled, { type: 'start_check' })).toEqual({ kind: 'checking' });
  });

  it('ignores dismiss while applying and blocks starting apply from unrelated states', () => {
    const applying = runSeq([
      { type: 'start_check' },
      { type: 'event', event: { phase: 'update_available', installed: '1.0.0', latest: '1.1.0' } },
      { type: 'start_apply', target: '1.1.0' },
    ]);
    expect(applying).toEqual({ kind: 'applying', step: 'downloading', target: '1.1.0' });
    expect(reduceUpdateState(applying, { type: 'dismiss' })).toEqual(applying);
    expect(reduceUpdateState({ kind: 'checking' }, { type: 'start_apply', target: '1.1.0' })).toEqual({ kind: 'checking' });
  });

  it('handles download/install failure -> rollback -> rolled_back and rollback_failed', () => {
    const failed = runSeq([
      { type: 'start_check' },
      { type: 'event', event: { phase: 'update_available', installed: '1.14.0', latest: '1.14.12' } },
      { type: 'start_apply', target: '1.14.12' },
      { type: 'event', event: { phase: 'downloading', target: '1.14.12' } },
      { type: 'event', event: { phase: 'failed', stage: 'install', error: { code: 'package_invalid', message: 'bad zip' } } },
    ]);
    expect(failed).toEqual({ kind: 'failed', stage: 'install', code: 'package_invalid', message: 'bad zip' });

    const rolledBack = reduceUpdateState(reduceUpdateState(failed, { type: 'start_rollback' }), {
      type: 'event',
      event: { phase: 'rolled_back', version: '1.14.0' },
    });
    expect(rolledBack).toEqual({ kind: 'rolled_back', version: '1.14.0' });

    const rollbackFailed = reduceUpdateState(reduceUpdateState(failed, { type: 'start_rollback' }), {
      type: 'event',
      event: { phase: 'failed', stage: 'rollback', error: { code: 'backup_missing', message: 'no backup' } },
    });
    expect(rollbackFailed).toEqual({ kind: 'rollback_failed', code: 'backup_missing', message: 'no backup' });
  });

  it('resets to idle on pre-flight errors so the UI stays usable', () => {
    const checking: UpdateState = { kind: 'checking' };
    expect(reduceUpdateState(checking, { type: 'preflight_error', error: { code: 'update_busy', message: 'busy' } })).toEqual({ kind: 'idle' });
  });
});
