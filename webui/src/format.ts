export function formatUptime(secs: number): string {
  if (!Number.isFinite(secs) || secs < 60) return '少于 1 分钟';
  const total = Math.floor(secs);
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const units: string[] = [];
  if (days > 0) units.push(`${days} 天`);
  if (hours > 0) units.push(`${hours} 小时`);
  if (minutes > 0) units.push(`${minutes} 分钟`);
  return units.slice(0, 2).join(' ') || '少于 1 分钟';
}
