import type { ErrorDetail } from './types';

function extractEnvelope(text: string): ErrorDetail | null {
  try {
    const parsed = JSON.parse(text) as unknown;
    if (parsed && typeof parsed === 'object') {
      const err = (parsed as { error?: unknown }).error;
      if (err && typeof err === 'object') {
        const code = (err as { code?: unknown }).code;
        const message = (err as { message?: unknown }).message;
        if (typeof message === 'string' && message.length > 0) {
          return {
            code: typeof code === 'string' && code.length > 0 ? code : 'unknown',
            message,
          };
        }
      }
    }
  } catch {
    // Not a JSON object.
  }
  return null;
}

export function parseErrorEnvelope(stderr: string, stdout = ''): ErrorDetail {
  const trimmed = stderr.trim();
  if (trimmed) {
    const direct = extractEnvelope(trimmed);
    if (direct) return direct;
    const lines = trimmed.split('\n').map((line) => line.trim()).filter(Boolean);
    for (let i = lines.length - 1; i >= 0; i -= 1) {
      const fromLine = extractEnvelope(lines[i]);
      if (fromLine) return fromLine;
    }
  }
  return {
    code: 'unknown',
    message: trimmed || stdout.trim() || '命令执行失败',
  };
}
