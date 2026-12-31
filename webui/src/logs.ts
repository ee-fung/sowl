export type LogLevel = 'error' | 'warn' | 'info' | 'debug' | 'plain';

export function classifyLogLine(line: string): LogLevel {
  const upper = line.toUpperCase();
  if (/\b(ERROR|FATAL|PANIC)\b/.test(upper) || upper.includes('ERROR=')) return 'error';
  if (/\bWARN(?:ING)?\b/.test(upper)) return 'warn';
  if (/\bINFO\b/.test(upper)) return 'info';
  if (/\b(DEBUG|TRACE)\b/.test(upper)) return 'debug';
  return 'plain';
}
