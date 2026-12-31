import { expect, test } from '@playwright/test';
import { expectNoHorizontalOverflow, installMockBridge, jsonLine, patchMock, saveScreenshot } from './helpers';

test.describe('首页服务状态与控制', () => {
  test('running status renders PID/uptime/version, stop works, failing start shows log dialog, restart recovers', async ({ page }) => {
    await installMockBridge(page, {
      status: { state: 'running', pid: 4321, uptime_secs: 3661 },
      version: '1.14.0',
    });
    await page.goto('/');

    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();
    await expect(page.getByText('PID 4321 · 已运行 1 小时 1 分钟')).toBeVisible();
    await expect(page.getByText(/核心版本/)).toHaveCount(0);
    const versionCallsOnHome = (await page.evaluate(() => (window as any).__SOWL_CALLS__ as string[][])).filter(
      (c) => c.join(' ') === 'update version',
    );
    expect(versionCallsOnHome.length).toBe(0);
    await expect(page.locator('.status-dot.dot-running')).toHaveCount(1);
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'home-running');

    await page.getByRole('button', { name: '停止', exact: true }).click();
    await expect(page.getByRole('heading', { name: '已停止' })).toBeVisible();
    await expect(page.locator('.toast').filter({ hasText: '已停止' })).toBeVisible();
    const stopCalls = (await page.evaluate(() => (window as any).__SOWL_CALLS__ as string[][])).filter((c) => c[0] === 'stop');
    expect(stopCalls.length).toBe(1);

    await patchMock(page, {
      startResponses: [
        {
          code: 1,
          stderr: jsonLine({ error: { code: 'config_invalid', message: 'sing-box configuration check failed' } }),
        },
      ],
      logsResponses: [
        {
          code: 0,
          stdout: jsonLine({
            content: '2026-12-31 09:00:00 INFO starting sing-box\n2026-12-31 09:00:01 ERROR config parse failed: bad inbound\n',
            truncated: false,
          }),
        },
      ],
    });

    await page.getByRole('button', { name: '启动', exact: true }).click();
    const failDialog = page.getByRole('dialog', { name: '启动失败' });
    await expect(failDialog).toBeVisible();
    await expect(failDialog.getByText('sing-box configuration check failed')).toBeVisible();
    await expect(failDialog.getByText(/config parse failed: bad inbound/)).toBeVisible();
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'start-failed-dialog');

    await failDialog.getByRole('button', { name: '关闭' }).click();
    await expect(failDialog).toHaveCount(0);

    // Graceful handling when startup log is missing on start failure.
    await patchMock(page, {
      logsResponses: [
        { code: 1, stderr: jsonLine({ error: { code: 'log_missing', message: 'startup log does not exist' } }) },
      ],
    });
    await page.getByRole('button', { name: '启动', exact: true }).click();
    await expect(page.getByRole('dialog', { name: '启动失败' })).toBeVisible();
    await expect(page.getByText('暂无启动日志：日志文件不存在')).toBeVisible();
    await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();

    // Recover with successful start, then restart failure dialog title, then restart success.
    await patchMock(page, { startResponses: null });
    await page.getByRole('button', { name: '启动', exact: true }).click();
    await expect(page.locator('.toast').filter({ hasText: '已启动' })).toBeVisible();
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();

    await patchMock(page, {
      restartResponses: [
        {
          code: 1,
          stderr: jsonLine({ error: { code: 'startup_timeout', message: 'sing-box startup timed out' } }),
        },
      ],
    });
    await page.getByRole('button', { name: '重启', exact: true }).click();
    const restartDialog = page.getByRole('dialog', { name: '重启失败' });
    await expect(restartDialog).toBeVisible();
    await expect(restartDialog.getByText('sing-box startup timed out')).toBeVisible();
    await restartDialog.getByRole('button', { name: '关闭' }).click();

    await patchMock(page, { restartResponses: null });
    await page.getByRole('button', { name: '重启', exact: true }).click();
    await expect(page.locator('.toast').filter({ hasText: '已重启' })).toBeVisible();
  });
});
