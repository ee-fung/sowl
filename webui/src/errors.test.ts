import { describe, expect, it } from 'vitest';
import { parseErrorEnvelope } from './errors';

describe('parseErrorEnvelope', () => {
  it('parses the compact stderr error envelope', () => {
    const stderr = '{"error":{"code":"config_invalid","message":"sing-box configuration check failed"}}\n';
    expect(parseErrorEnvelope(stderr)).toEqual({
      code: 'config_invalid',
      message: 'sing-box configuration check failed',
    });
  });

  it('parses error JSON line among other stderr noise lines', () => {
    const stderr = 'noise\n{"error":{"code":"update_busy","message":"another update is running"}}\n';
    expect(parseErrorEnvelope(stderr)).toEqual({
      code: 'update_busy',
      message: 'another update is running',
    });
  });

  it('falls back to raw stderr when not JSON', () => {
    expect(parseErrorEnvelope('  permission denied  \n')).toEqual({
      code: 'unknown',
      message: 'permission denied',
    });
  });

  it('falls back to stdout or default message when stderr is empty', () => {
    expect(parseErrorEnvelope('', 'unexpected stdout')).toEqual({
      code: 'unknown',
      message: 'unexpected stdout',
    });
    expect(parseErrorEnvelope('', '')).toEqual({
      code: 'unknown',
      message: '命令执行失败',
    });
  });
});
