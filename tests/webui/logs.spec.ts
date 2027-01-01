import { expect, test } from '@playwright/test';
import { expectNoHorizontalOverflow, getCalls, installMockBridge, jsonLine, patchMock, saveScreenshot } from './helpers';

test.describe('日志子视图', () => {
  test('colored log lines, refresh with truncation, missing/empty states, back stops/resumes polling cleanly', async ({ page }) => {
    const initialLogs = [
      '2026-12-31 10:00:00 INFO inbound/tun started',
      '2026-12-31 10:00:01 WARN outbound latency high',
      '2026-12-31 10:00:02 ERROR connection reset by peer',
      '2026-12-31 10:00:03 DEBUG match rule geoip-cn',
      'plain banner line without level',
      '',
    ].join('\n');

    await installMockBridge(page, {
      status: { state: 'running', pid: 888, uptime_secs: 120 },
      logsResponses: [{ code: 0, stdout: jsonLine({ content: initialLogs, truncated: false }) }],
    });
    await page.goto('/');
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();

    await page.getByRole('button', { name: /查看日志/ }).click();
    await expect(page.getByRole('heading', { name: '日志' })).toBeVisible();
    await expect(page.getByRole('navigation', { name: '主导航' })).toHaveCount(0);
    await expect(page.locator('.logs-content')).toHaveAttribute('aria-busy', 'false');

    await expect(page.locator('.log-line.log-info')).toHaveText('2026-12-31 10:00:00 INFO inbound/tun started');
    await expect(page.locator('.log-line.log-warn')).toContainText('WARN outbound');
    await expect(page.locator('.log-line.log-error')).toContainText('ERROR connection reset');
    await expect(page.locator('.log-line.log-debug')).toContainText('DEBUG match');
    await expect(page.locator('.log-line.log-plain')).toHaveText('plain banner line without level');
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'logs');

    // Polling is paused while logs sub-view is active.
    const statusCallsBefore = (await getCalls(page, 'status')).length;
    await page.waitForTimeout(3300);
    expect((await getCalls(page, 'status')).length).toBe(statusCallsBefore);

    // Refresh with truncated log content shows the tail without a size warning.
    await patchMock(page, {
      logsResponses: [{ code: 0, stdout: jsonLine({ content: 'INFO tail line only\n', truncated: true }) }],
    });
    await page.getByRole('button', { name: '刷新', exact: true }).click();
    await expect(page.locator('.banner')).toHaveCount(0);
    await expect(page.locator('.log-line')).toHaveCount(1);

    // Empty log content.
    await patchMock(page, {
      logsResponses: [{ code: 0, stdout: jsonLine({ content: '', truncated: false }) }],
    });
    await page.getByRole('button', { name: '刷新', exact: true }).click();
    await expect(page.getByText('空空如也')).toBeVisible();

    // Missing log friendly note.
    await patchMock(page, {
      logsResponses: [{ code: 1, stderr: jsonLine({ error: { code: 'log_missing', message: 'startup log does not exist' } }) }],
    });
    await page.getByRole('button', { name: '刷新', exact: true }).click();
    await expect(page.getByText('日志文件不存在：还没启动过，或启动日志已被删除')).toBeVisible();

    // Back to home resumes polling with a single interval timer.
    await page.getByRole('button', { name: '返回', exact: true }).click();
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();
    await expect(page.getByRole('navigation', { name: '主导航' })).toBeVisible();
    const afterBack = (await getCalls(page, 'status')).length;
    await page.waitForTimeout(3400);
    const delta = (await getCalls(page, 'status')).length - afterBack;
    expect(delta).toBeGreaterThanOrEqual(1);
    expect(delta).toBeLessThanOrEqual(2);
  });
});
