import type { ErrorDetail, UpdateEvent } from './types';

export type UpdateState =
  | { kind: 'idle' }
  | { kind: 'checking' }
  | { kind: 'up_to_date'; installed: string | null; latest: string }
  | { kind: 'update_available'; installed: string | null; latest: string }
  | { kind: 'applying'; step: 'downloading' | 'installing'; target: string }
  | { kind: 'updated'; version: string }
  | { kind: 'failed'; stage: string; code: string; message: string }
  | { kind: 'rolling_back' }
  | { kind: 'rolled_back'; version: string | null }
  | { kind: 'rollback_failed'; code: string; message: string };

export type UpdateAction =
  | { type: 'start_check' }
  | { type: 'start_apply'; target: string }
  | { type: 'start_rollback' }
  | { type: 'event'; event: UpdateEvent }
  | { type: 'preflight_error'; error: ErrorDetail }
  | { type: 'dismiss' };

export const initialUpdateState: UpdateState = { kind: 'idle' };

export function reduceUpdateState(state: UpdateState, action: UpdateAction): UpdateState {
  switch (action.type) {
    case 'start_check':
      return state.kind === 'applying' || state.kind === 'rolling_back'
        ? state
        : { kind: 'checking' };
    case 'start_apply':
      return state.kind === 'update_available' || state.kind === 'idle'
        ? { kind: 'applying', step: 'downloading', target: action.target }
        : state;
    case 'start_rollback':
      return state.kind === 'failed' || state.kind === 'rollback_failed'
        ? { kind: 'rolling_back' }
        : state;
    case 'preflight_error':
      return { kind: 'idle' };
    case 'dismiss':
      return state.kind === 'applying' || state.kind === 'checking' || state.kind === 'rolling_back'
        ? state
        : { kind: 'idle' };
    case 'event': {
      const ev = action.event;
      switch (ev.phase) {
        case 'checking':
          return { kind: 'checking' };
        case 'update_available':
          return { kind: 'update_available', installed: ev.installed, latest: ev.latest };
        case 'up_to_date':
          return { kind: 'up_to_date', installed: ev.installed, latest: ev.latest };
        case 'downloading':
          return { kind: 'applying', step: 'downloading', target: ev.target };
        case 'installing':
          return {
            kind: 'applying',
            step: 'installing',
            target: ev.target || (state.kind === 'applying' ? state.target : ''),
          };
        case 'updated':
          return { kind: 'updated', version: ev.version };
        case 'rolling_back':
          return { kind: 'rolling_back' };
        case 'rolled_back':
          return { kind: 'rolled_back', version: ev.version };
        case 'failed':
          if (state.kind === 'rolling_back' || ev.stage === 'rollback') {
            return { kind: 'rollback_failed', code: ev.error.code, message: ev.error.message };
          }
          return {
            kind: 'failed',
            stage: ev.stage,
            code: ev.error.code,
            message: ev.error.message,
          };
      }
    }
  }
}
