import { expect, test } from '@playwright/test';
import { expectNoHorizontalOverflow, getCalls, installMockBridge, jsonLine, patchMock, saveScreenshot } from './helpers';

async function waitForSubpageAnimation(page: import('@playwright/test').Page): Promise<void> {
  await page.locator('.subpage').evaluate((el) => Promise.all(el.getAnimations().map((a) => a.finished)));
}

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
    await expect(page.getByRole('button', { name: '刷新', exact: true })).toBeVisible();
    await waitForSubpageAnimation(page);

    const headerBox = (await page.locator('.sub-header').boundingBox())!;
    const viewerBox = (await page.getByTestId('log-viewer').boundingBox())!;
    expect(viewerBox.x).toBeLessThanOrEqual(1);
    expect(Math.abs(viewerBox.width - page.viewportSize()!.width)).toBeLessThanOrEqual(2);
    expect(Math.abs(viewerBox.y - (headerBox.y + headerBox.height))).toBeLessThanOrEqual(2);
    expect(Math.abs(viewerBox.y + viewerBox.height - page.viewportSize()!.height)).toBeLessThanOrEqual(2);
    await expectNoHorizontalOverflow(page);
    const docScrollHeight = await page.evaluate(() => document.documentElement.scrollHeight);
    expect(docScrollHeight).toBeLessThanOrEqual(page.viewportSize()!.height);

    const longLogs = Array.from({ length: 300 }, (_, i) => `2026-12-31 10:00:00 INFO line ${i}`).join('\n');
    await patchMock(page, {
      logsResponses: [{ code: 0, stdout: jsonLine({ content: longLogs, truncated: false }) }],
    });
    await page.getByRole('button', { name: '刷新', exact: true }).click();
    await expect(page.locator('.log-line')).toHaveCount(300);
    const metrics = await page.getByTestId('log-viewer').evaluate((el) => {
      el.scrollTop = 0;
      const before = el.scrollTop;
      el.scrollTop = 200;
      return { scrollHeight: el.scrollHeight, clientHeight: el.clientHeight, before, after: el.scrollTop, winY: window.scrollY };
    });
    expect(metrics.scrollHeight).toBeGreaterThan(metrics.clientHeight);
    expect(metrics.after).toBeGreaterThan(metrics.before);
    expect(metrics.winY).toBe(0);

    await patchMock(page, {
      logsResponses: [{ code: 0, stdout: jsonLine({ content: initialLogs, truncated: false }) }],
    });
    await page.getByRole('button', { name: '刷新', exact: true }).click();
    await expect(page.locator('.log-line')).toHaveCount(5);
    await saveScreenshot(page, 'logs');

    const statusCallsBefore = (await getCalls(page, 'status')).length;
    await page.waitForTimeout(3300);
    expect((await getCalls(page, 'status')).length).toBe(statusCallsBefore);

    await patchMock(page, {
      logsResponses: [{ code: 0, stdout: jsonLine({ content: 'INFO tail line only\n', truncated: true }) }],
    });
    await page.getByRole('button', { name: '刷新', exact: true }).click();
    await expect(page.locator('.banner')).toHaveCount(0);
    await expect(page.locator('.log-line')).toHaveCount(1);

    await patchMock(page, {
      logsResponses: [{ code: 0, stdout: jsonLine({ content: '', truncated: false }) }],
    });
    await page.getByRole('button', { name: '刷新', exact: true }).click();
    await expect(page.getByText('空空如也')).toBeVisible();

    await patchMock(page, {
      logsResponses: [{ code: 1, stderr: jsonLine({ error: { code: 'log_missing', message: 'startup log does not exist' } }) }],
    });
    await page.getByRole('button', { name: '刷新', exact: true }).click();
    await expect(page.getByText('日志文件不存在：还没启动过，或启动日志已被删除')).toBeVisible();

    await page.getByRole('button', { name: '返回', exact: true }).click();
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();
    await expect(page.getByRole('navigation', { name: '主导航' })).toBeVisible();
    await expect(page.locator('.app-main')).toHaveCSS('max-width', '760px');
    const afterBack = (await getCalls(page, 'status')).length;
    await page.waitForTimeout(3400);
    const delta = (await getCalls(page, 'status')).length - afterBack;
    expect(delta).toBeGreaterThanOrEqual(1);
    expect(delta).toBeLessThanOrEqual(2);
  });

  test('refresh loading overlay keeps existing log viewer geometry stable', async ({ page }) => {
    await installMockBridge(page, {
      logsResponses: [{ code: 0, stdout: jsonLine({ content: 'INFO initial line\n', truncated: false }) }],
    });
    await page.goto('/');
    await page.getByRole('button', { name: /查看日志/ }).click();
    await expect(page.getByText('INFO initial line')).toBeVisible();
    await expect(page.locator('.logs-content')).toHaveAttribute('aria-busy', 'false');
    await waitForSubpageAnimation(page);

    const viewerBefore = (await page.getByTestId('log-viewer').boundingBox())!;
    const cardBefore = (await page.locator('.log-card').boundingBox())!;

    await patchMock(page, {
      logsResponses: [{ code: 0, delayMs: 800, stdout: jsonLine({ content: 'INFO refreshed line\n', truncated: false }) }],
    });
    await page.getByRole('button', { name: '刷新', exact: true }).click();
    await expect(page.locator('.loading-bar')).toBeVisible();
    await expect(page.locator('.logs-content')).toHaveAttribute('aria-busy', 'true');

    const viewerDuring = (await page.getByTestId('log-viewer').boundingBox())!;
    const cardDuring = (await page.locator('.log-card').boundingBox())!;
    for (const [during, before] of [[viewerDuring, viewerBefore], [cardDuring, cardBefore]] as const) {
      expect(Math.abs(during.y - before.y)).toBeLessThanOrEqual(2);
      expect(Math.abs(during.height - before.height)).toBeLessThanOrEqual(2);
    }
    const docScrollHeight = await page.evaluate(() => document.documentElement.scrollHeight);
    expect(docScrollHeight).toBeLessThanOrEqual(page.viewportSize()!.height);
    await expectNoHorizontalOverflow(page);

    await expect(page.getByText('INFO refreshed line')).toBeVisible();
    await expect(page.locator('.loading-bar')).toHaveCount(0);
    await expect(page.locator('.logs-content')).toHaveAttribute('aria-busy', 'false');
  });
});
