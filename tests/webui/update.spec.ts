import { expect, test, type Page } from '@playwright/test';
import {
  expectNoHorizontalOverflow,
  installMockBridge,
  jsonLine,
  patchMock,
  saveScreenshot,
  setGate,
} from './helpers';

const row = (page: Page) => page.getByTestId('check-update-row');
const checkingToast = (page: Page) => page.locator('.toast').filter({ hasText: '正在检查更新' });
const versionValue = (page: Page) => page.getByTestId('installed-version');

test.describe('核心更新状态机与流式进度', () => {
  test('happy path: chunked NDJSON check -> cancel & re-check -> apply stages -> updated -> 完成 refreshes version', async ({ page }) => {
    const checkLine1 = jsonLine({ phase: 'checking' });
    const checkLine2 = jsonLine({ phase: 'update_available', installed: '1.14.0', latest: '1.14.12' });
    const combined = checkLine1 + checkLine2;
    const midTokenCuts = [4, 19, 22, 45, 67, combined.length];
    const chunks: string[] = [];
    let prev = 0;
    for (const cut of midTokenCuts) {
      chunks.push(combined.slice(prev, cut));
      prev = cut;
    }

    await installMockBridge(page, {
      version: '1.14.0',
      checkResponses: [
        {
          code: 0,
          chunks,
          chunkDelayMs: 5,
          chunkGates: ['', '', '', '', '', 'release_check_tail'],
        },
      ],
      applyResponses: [
        (() => {
          const a = jsonLine({ phase: 'downloading', target: '1.14.12' });
          const b = jsonLine({ phase: 'installing', target: '1.14.12' });
          const c = jsonLine({ phase: 'updated', version: '1.14.12' });
          return {
            code: 0,
            chunks: [a.slice(0, 17), a.slice(17), b.slice(0, 12), b.slice(12), c.slice(0, 30), c.slice(30)],
            chunkDelayMs: 5,
            chunkGates: ['', '', 'release_installing', '', 'release_updated', ''],
          };
        })(),
      ],
    });

    await page.goto('/');
    await page.getByRole('button', { name: '设置', exact: true }).click();

    await expect(page.getByRole('heading', { name: '核心', exact: true })).toBeVisible();
    await expect(page.getByText('已安装版本')).toHaveCount(0);
    await expect(page.getByRole('button', { name: '检查更新', exact: true })).toHaveCount(0);
    await expect(row(page)).toHaveText(/检查更新/);
    await expect(row(page).locator('.row-chevron svg')).toHaveCount(1);
    await expect(page.getByTestId('installed-version')).toHaveText('1.14.0');
    await expect(row(page)).not.toContainText('有新版本可用');

    await row(page).click();
    await expect(checkingToast(page)).toBeVisible();
    await expect(row(page)).toBeDisabled();
    await expectNoHorizontalOverflow(page);

    await setGate(page, 'release_check_tail');
    const dialog = page.getByRole('dialog', { name: '发现新版本' });
    await expect(dialog).toBeVisible();
    await expect(checkingToast(page)).toHaveCount(0);
    await expect(dialog.getByText('1.14.0', { exact: true })).toBeVisible();
    await expect(dialog.getByText('1.14.12', { exact: true })).toBeVisible();
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'settings-update-available');

    await dialog.getByRole('button', { name: '取消', exact: true }).click();
    await expect(dialog).toHaveCount(0);
    await expect(row(page)).toBeEnabled();
    await expect(versionValue(page)).toHaveText('有新版本可用');
    await expect(row(page)).not.toContainText('1.14.0');
    await expect(page.getByTestId('update-available-dot')).toHaveCount(0);
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'settings-core-row-update-status');

    await page.getByRole('button', { name: '首页', exact: true }).click();
    await page.getByRole('button', { name: '设置', exact: true }).click();
    await expect(versionValue(page)).toHaveText('有新版本可用');

    await row(page).click();
    await expect(page.getByRole('dialog', { name: '发现新版本' })).toBeVisible();
    await page.getByRole('button', { name: '立即升级', exact: true }).click();

    const progressDialog = page.getByRole('dialog', { name: '正在更新' });
    await expect(progressDialog.getByText('下载中…', { exact: true })).toBeVisible();
    await expect(progressDialog.getByRole('button')).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(progressDialog).toBeVisible();

    await setGate(page, 'release_installing');
    await expect(progressDialog.getByText('更新中…', { exact: true })).toBeVisible();

    await setGate(page, 'release_updated');
    const successDialog = page.getByRole('dialog', { name: '更新成功' });
    await expect(successDialog).toBeVisible();
    await expect(successDialog.getByText('1.14.12', { exact: true })).toBeVisible();

    await successDialog.getByRole('button', { name: '完成', exact: true }).click();
    await expect(successDialog).toHaveCount(0);
    await expect(page.getByTestId('installed-version')).toHaveText('1.14.12');
    await expect(row(page)).not.toContainText('有新版本可用');
  });

  test('install failure -> details expand -> rollback success; pre-flight update_busy shows toast and re-enables row', async ({ page }) => {
    await installMockBridge(page, {
      version: '1.14.0',
      checkResponses: [
        {
          code: 0,
          stdout:
            jsonLine({ phase: 'checking' }) +
            jsonLine({ phase: 'update_available', installed: '1.14.0', latest: '1.14.12' }),
        },
      ],
      applyResponses: [
        {
          code: 1,
          chunks: [
            jsonLine({ phase: 'downloading', target: '1.14.12' }),
            jsonLine({ phase: 'installing', target: '1.14.12' }),
            jsonLine({ phase: 'failed', stage: 'install', error: { code: 'package_invalid', message: 'package version mismatch' } }),
          ],
          chunkDelayMs: 10,
        },
      ],
      rollbackResponses: [
        {
          code: 0,
          chunks: [
            jsonLine({ phase: 'rolling_back' }),
            jsonLine({ phase: 'rolled_back', version: '1.14.0' }),
          ],
          chunkDelayMs: 5,
          chunkGates: ['', 'release_rollback_done'],
        },
      ],
    });

    await page.goto('/');
    await page.getByRole('button', { name: '设置', exact: true }).click();
    await row(page).click();
    await page.getByRole('button', { name: '立即升级', exact: true }).click();

    const failDialog = page.getByRole('dialog', { name: '更新失败' });
    await expect(failDialog).toBeVisible();
    await failDialog.locator('summary').click();
    await expect(failDialog.getByText('package_invalid')).toBeVisible();
    await expect(failDialog.getByText('package version mismatch')).toBeVisible();

    await failDialog.getByRole('button', { name: '回滚旧核心', exact: true }).click();
    await expect(page.getByText('回滚中…', { exact: true })).toBeVisible();
    await setGate(page, 'release_rollback_done');
    await expect(page.getByText('已回滚到 1.14.0', { exact: true })).toBeVisible();
    await page.getByRole('dialog').getByRole('button', { name: '关闭', exact: true }).click();
    await expect(page.getByTestId('installed-version')).toHaveText('1.14.0');

    await patchMock(page, {
      checkResponses: [
        {
          code: 1,
          stdout: '',
          stderr: jsonLine({ error: { code: 'update_busy', message: 'another update is already running' } }),
        },
      ],
    });
    await row(page).click();
    await expect(page.locator('.toast').filter({ hasText: 'another update is already running' })).toBeVisible();
    await expect(checkingToast(page)).toHaveCount(0);
    await expect(row(page)).toBeEnabled();
    await expect(page.getByRole('dialog')).toHaveCount(0);
  });

  test('up_to_date toast and download-stage failure title 下载失败', async ({ page }) => {
    await installMockBridge(page, {
      version: '1.14.12',
      checkResponses: [
        {
          code: 0,
          stdout:
            jsonLine({ phase: 'checking' }) +
            jsonLine({ phase: 'up_to_date', installed: '1.14.12', latest: '1.14.12' }),
        },
      ],
    });
    await page.goto('/');
    await page.getByRole('button', { name: '设置', exact: true }).click();
    await row(page).click();
    await expect(checkingToast(page)).toHaveCount(0);
    await expect(page.locator('.toast').filter({ hasText: '已是最新版本' })).toBeVisible();
    await expect(versionValue(page)).toHaveText('已是最新版本');
    await expect(row(page)).not.toContainText('1.14.12');
    await expect(row(page)).toBeEnabled();

    await patchMock(page, {
      checkResponses: [
        {
          code: 0,
          stdout: jsonLine({ phase: 'update_available', installed: '1.14.12', latest: '1.15.0' }),
        },
      ],
      applyResponses: [
        {
          code: 1,
          stdout:
            jsonLine({ phase: 'downloading', target: '1.15.0' }) +
            jsonLine({ phase: 'failed', stage: 'download', error: { code: 'download_failed', message: 'HTTP 502 from GitHub' } }),
        },
      ],
    });
    await row(page).click();
    await page.getByRole('button', { name: '立即升级', exact: true }).click();
    const dlFail = page.getByRole('dialog', { name: '下载失败' });
    await expect(dlFail).toBeVisible();
    await dlFail.getByRole('button', { name: '关闭', exact: true }).click();
    await expect(dlFail).toHaveCount(0);
  });

  test('status texts refresh on re-check, persist in session, and reset when WebUI reopens', async ({ page }) => {
    await installMockBridge(page, {
      version: '1.14.0',
      checkResponses: [{ code: 0, stdout: jsonLine({ phase: 'update_available', installed: '1.14.0', latest: '1.14.12' }) }],
    });
    await page.goto('/');
    await page.getByRole('button', { name: '设置', exact: true }).click();
    await row(page).click();
    const dialog = page.getByRole('dialog', { name: '发现新版本' });
    await expect(dialog).toBeVisible();
    await dialog.getByRole('button', { name: '取消', exact: true }).click();
    await expect(versionValue(page)).toHaveText('有新版本可用');

    await patchMock(page, {
      version: '1.14.12',
      checkResponses: [
        { code: 0, stdout: jsonLine({ phase: 'up_to_date', installed: '1.14.12', latest: '1.14.12' }) },
      ],
    });
    await row(page).click();
    await expect(page.locator('.toast').filter({ hasText: '已是最新版本' })).toBeVisible();
    await expect(versionValue(page)).toHaveText('已是最新版本');
    await expect(row(page)).not.toContainText('1.14.12');

    await page.getByRole('button', { name: '首页', exact: true }).click();
    await page.getByRole('button', { name: '设置', exact: true }).click();
    await expect(versionValue(page)).toHaveText('已是最新版本');

    await page.reload();
    await page.getByRole('button', { name: '设置', exact: true }).click();
    await expect(versionValue(page)).toHaveText('1.14.0');
    await expect(row(page)).not.toContainText('已是最新版本');

    await patchMock(page, {
      version: '1.14.12',
      checkResponses: [
        { code: 0, stdout: jsonLine({ phase: 'up_to_date', installed: '1.14.12', latest: '1.14.12' }) },
      ],
    });
    await row(page).click();
    await expect(versionValue(page)).toHaveText('已是最新版本');
    await patchMock(page, {
      version: '1.14.12',
      checkResponses: [
        { code: 0, stdout: jsonLine({ phase: 'update_available', installed: '1.14.12', latest: '1.15.0' }) },
      ],
    });
    await row(page).click();
    await page.getByRole('dialog', { name: '发现新版本' }).getByRole('button', { name: '取消', exact: true }).click();
    await expect(versionValue(page)).toHaveText('有新版本可用');
  });

  test('KernelSU-style line events without trailing newlines still produce results', async ({ page }) => {
    const s = (obj: unknown) => JSON.stringify(obj);
    await installMockBridge(page, {
      version: '1.14.10',
      checkResponses: [
        {
          code: 0,
          chunks: [
            s({ phase: 'checking' }),
            s({ phase: 'update_available', installed: '1.14.10', latest: '1.14.13' }),
          ],
          chunkDelayMs: 5,
        },
      ],
    });
    await page.goto('/');
    await page.getByRole('button', { name: '设置', exact: true }).click();
    await row(page).click();
    const dialog = page.getByRole('dialog', { name: '发现新版本' });
    await expect(dialog).toBeVisible();
    await expect(dialog.getByText('1.14.13', { exact: true })).toBeVisible();
    await dialog.getByRole('button', { name: '取消', exact: true }).click();
    await expect(versionValue(page)).toHaveText('有新版本可用');

    await patchMock(page, {
      version: '1.14.13',
      checkResponses: [
        {
          code: 0,
          chunks: [
            s({ phase: 'checking' }),
            s({ phase: 'up_to_date', installed: '1.14.13', latest: '1.14.13' }),
          ],
          chunkDelayMs: 5,
        },
      ],
    });
    await row(page).click();
    await expect(page.locator('.toast').filter({ hasText: '已是最新版本' })).toBeVisible();
    await expect(versionValue(page)).toHaveText('已是最新版本');
  });
});

test.describe('触摸设备检查更新悬停状态', () => {
  test.use({ hasTouch: true, isMobile: true });

  test('tap does not leave a sticky hover background', async ({ page }) => {
    await installMockBridge(page, {
      version: '1.14.12',
      checkResponses: [
        {
          code: 0,
          delayMs: 500,
          stdout: jsonLine({ phase: 'up_to_date', installed: '1.14.12', latest: '1.14.12' }),
        },
      ],
    });
    await page.goto('/');
    await page.getByRole('button', { name: '设置', exact: true }).tap();

    expect(await page.evaluate(() => matchMedia('(hover: hover)').matches)).toBe(false);
    await row(page).tap();

    await expect(page.locator('.toast').filter({ hasText: '已是最新版本' })).toBeVisible();
    await expect(versionValue(page)).toHaveText('已是最新版本');
    await expect(row(page)).toBeEnabled();

    // WebView may keep :hover stuck after a touch tap; force that state to verify hover gating.
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('DOM.enable');
    await cdp.send('CSS.enable');
    const { root } = await cdp.send('DOM.getDocument');
    const { nodeId } = await cdp.send('DOM.querySelector', {
      nodeId: root.nodeId,
      selector: '[data-testid="check-update-row"]',
    });
    await cdp.send('CSS.forcePseudoState', { nodeId, forcedPseudoClasses: ['hover'] });

    await expect.poll(() => row(page).evaluate((el) => getComputedStyle(el).backgroundColor)).toBe('rgba(0, 0, 0, 0)');
  });
});
