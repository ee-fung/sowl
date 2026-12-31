import { expect, test } from '@playwright/test';
import { expectNoHorizontalOverflow, installMockBridge, jsonLine, patchMock, saveScreenshot, setGate } from './helpers';

test.describe('首页过渡态与停止态截图覆盖', () => {
  test('已停止与正在启动 UI 状态断言并截图', async ({ page }) => {
    await installMockBridge(page, {
      status: { state: 'stopped' },
      version: '1.14.0',
      startResponses: [
        {
          code: 0,
          chunks: [jsonLine({ state: 'running', pid: 5555, uptime_secs: 0 })],
          chunkGates: ['release-start'],
        },
      ],
    });
    await page.goto('/');

    // 已停止：无副标题，按钮保持“启动”。
    await expect(page.getByRole('heading', { name: '已停止', exact: true })).toBeVisible();
    await expect(page.locator('.status-subtitle')).toHaveCount(0);
    await expect(page.locator('.status-dot.dot-stopped')).toHaveCount(1);
    const startBtn = page.getByRole('button', { name: '启动', exact: true });
    await expect(startBtn).toBeEnabled();
    const startColors = await startBtn.evaluate((el) => {
      const cs = getComputedStyle(el);
      const probe = document.createElement('div');
      probe.style.backgroundColor = 'var(--primary)';
      document.body.appendChild(probe);
      const expectedBg = getComputedStyle(probe).backgroundColor;
      probe.style.backgroundColor = 'var(--on-primary)';
      const expectedFg = getComputedStyle(probe).backgroundColor;
      probe.remove();
      return { bg: cs.backgroundColor, fg: cs.color, expectedBg, expectedFg };
    });
    expect(startColors.bg).toBe(startColors.expectedBg);
    expect(startColors.fg).toBe(startColors.expectedFg);
    await expect(page.getByRole('button', { name: '停止', exact: true })).toHaveCount(0);
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'home-stopped');

    // 正在启动：按钮文案仍为“启动”，仅置灰。
    await startBtn.click();
    await expect(page.getByRole('heading', { name: '正在启动', exact: true })).toBeVisible();
    await expect(page.locator('.status-subtitle')).toHaveCount(0);
    await expect(page.locator('.status-dot.dot-warn.pulse')).toHaveCount(1);
    await expect(startBtn).toBeDisabled();
    await expect(startBtn).toHaveText('启动');
    await expect(page.getByRole('button', { name: '正在启动', exact: true })).toHaveCount(0);
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'home-starting');

    await setGate(page, 'release-start', true);
    await expect(page.getByRole('heading', { name: '运行中', exact: true })).toBeVisible();
    await expect(page.locator('.status-subtitle')).toContainText('PID 5555');
    await expect(page.locator('.toast').filter({ hasText: '已启动' })).toBeVisible();
  });

  test('正在重启 UI 状态断言并截图', async ({ page }) => {
    await installMockBridge(page, {
      status: { state: 'running', pid: 4321, uptime_secs: 120 },
      version: '1.14.0',
      restartResponses: [
        {
          code: 0,
          chunks: [jsonLine({ state: 'running', pid: 4400, uptime_secs: 0 })],
          chunkGates: ['release-restart'],
        },
      ],
    });
    await page.goto('/');

    await expect(page.getByRole('heading', { name: '运行中', exact: true })).toBeVisible();
    await expect(page.locator('.status-subtitle')).toContainText('PID 4321');
    await expect(page.getByText(/核心版本/)).toHaveCount(0);

    const colors = await page.evaluate(() => {
      const resolveBg = (value: string) => {
        const el = document.createElement('div');
        el.style.backgroundColor = value;
        document.body.appendChild(el);
        const rgb = getComputedStyle(el).backgroundColor;
        el.remove();
        return rgb;
      };
      const restartBtn = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === '重启')!;
      const stopBtn = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === '停止')!;
      const rs = getComputedStyle(restartBtn);
      const ss = getComputedStyle(stopBtn);
      return {
        restartBg: rs.backgroundColor,
        restartColor: rs.color,
        expectedWarningBg: resolveBg('var(--warning)'),
        expectedWarningText: resolveBg('var(--on-warning)'),
        stopBg: ss.backgroundColor,
        stopColor: ss.color,
        expectedDangerBg: resolveBg('var(--danger)'),
        expectedWhite: resolveBg('var(--on-danger)'),
      };
    });
    expect(colors.restartBg).toBe(colors.expectedWarningBg);
    expect(colors.restartColor).toBe(colors.expectedWarningText);
    expect(colors.stopBg).toBe(colors.expectedDangerBg);
    expect(colors.stopColor).toBe(colors.expectedWhite);

    await page.getByRole('button', { name: '重启', exact: true }).click();

    await expect(page.getByRole('heading', { name: '正在重启', exact: true })).toBeVisible();
    await expect(page.locator('.status-subtitle')).toHaveCount(0);
    await expect(page.locator('.status-dot.dot-warn.pulse')).toHaveCount(1);
    const restartBtn = page.getByRole('button', { name: '重启', exact: true });
    const stopBtn = page.getByRole('button', { name: '停止', exact: true });
    await expect(restartBtn).toBeDisabled();
    await expect(restartBtn).toHaveText('重启');
    await expect(stopBtn).toBeDisabled();
    await expect(stopBtn).toHaveText('停止');
    await expect(page.getByRole('button', { name: '正在重启', exact: true })).toHaveCount(0);
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'home-restarting');

    await setGate(page, 'release-restart', true);
    await expect(page.getByRole('heading', { name: '运行中', exact: true })).toBeVisible();
    await expect(page.locator('.status-subtitle')).toContainText('PID');
    await expect(page.locator('.toast').filter({ hasText: '已重启' })).toBeVisible();
  });

  test('正在停止 UI 状态断言并截图', async ({ page }) => {
    await installMockBridge(page, {
      status: { state: 'running', pid: 4321, uptime_secs: 3661 },
      version: '1.14.0',
      stopResponses: [
        {
          code: 0,
          chunks: [jsonLine({ state: 'stopped' })],
          chunkGates: ['release-stop'],
        },
      ],
    });
    await page.goto('/');

    await expect(page.getByRole('heading', { name: '运行中', exact: true })).toBeVisible();
    await page.getByRole('button', { name: '停止', exact: true }).click();

    await expect(page.getByRole('heading', { name: '正在停止', exact: true })).toBeVisible();
    await expect(page.locator('.status-subtitle')).toHaveCount(0);
    await expect(page.locator('.status-dot.dot-warn.pulse')).toHaveCount(1);
    const stopBtn = page.getByRole('button', { name: '停止', exact: true });
    const restartBtn = page.getByRole('button', { name: '重启', exact: true });
    await expect(stopBtn).toBeDisabled();
    await expect(stopBtn).toHaveText('停止');
    await expect(restartBtn).toBeDisabled();
    await expect(restartBtn).toHaveText('重启');
    await expect(page.getByRole('button', { name: '正在停止', exact: true })).toHaveCount(0);
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'home-stopping');

    await setGate(page, 'release-stop', true);
    await expect(page.getByRole('heading', { name: '已停止', exact: true })).toBeVisible();
    await expect(page.locator('.status-subtitle')).toHaveCount(0);
    await expect(page.getByRole('button', { name: '启动', exact: true })).toBeEnabled();
  });

  test('服务端 starting / restarting 状态同样显示正在…且无副标题', async ({ page }) => {
    await installMockBridge(page, { status: { state: 'starting', pid: 100 } });
    await page.goto('/');
    await expect(page.getByRole('heading', { name: '正在启动', exact: true })).toBeVisible();
    await expect(page.locator('.status-subtitle')).toHaveCount(0);
    await expect(page.getByRole('button', { name: '启动', exact: true })).toBeDisabled();

    await patchMock(page, { status: { state: 'restarting', failures: 2, next_retry_secs: 4 } });
    await expect(page.getByRole('heading', { name: '正在重启', exact: true })).toBeVisible({ timeout: 5000 });
    await expect(page.locator('.status-subtitle')).toHaveCount(0);
    await expect(page.getByRole('button', { name: '启动', exact: true })).toBeDisabled();
  });
});
