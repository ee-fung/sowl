export type ServiceStatus =
  | { state: 'stopped' }
  | { state: 'starting'; pid: number | null }
  | { state: 'running'; pid: number; uptime_secs: number }
  | { state: 'restarting'; failures: number; next_retry_secs: number }
  | { state: 'failed'; error: string };

export interface LogsResult {
  content: string;
  truncated: boolean;
}

export interface ErrorDetail {
  code: string;
  message: string;
}

export interface CommandResult {
  code: number;
  stdout: string;
  stderr: string;
}

export interface RunOptions {
  onStdoutChunk?: (chunk: string | Uint8Array) => void;
  signal?: AbortSignal;
}

export type UpdateEvent =
  | { phase: 'checking' }
  | { phase: 'update_available'; installed: string | null; latest: string }
  | { phase: 'up_to_date'; installed: string | null; latest: string }
  | { phase: 'downloading'; target: string }
  | { phase: 'installing'; target: string }
  | { phase: 'updated'; version: string }
  | { phase: 'rolling_back' }
  | { phase: 'rolled_back'; version: string | null }
  | { phase: 'failed'; stage: string; error: { code: string; message: string } };
