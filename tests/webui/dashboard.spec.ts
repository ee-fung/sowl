import { expect, test } from '@playwright/test';
import { expectNoHorizontalOverflow, installMockBridge, saveScreenshot } from './helpers';

const DASHBOARD_ROUTE = 'http://127.0.0.1:9090/dashboard/';
const PANEL_HTML = '<html><head><title>面板标题</title></head><body>ok</body></html>';

test.describe('仪表盘子视图', () => {
  test('mounts iframe only after reachability and uses page title, returns home cleanly and reloads on revisit', async ({ page }) => {
    await installMockBridge(page);
    await page.route(DASHBOARD_ROUTE, (route) =>
      route.fulfill({ status: 200, contentType: 'text/html', body: PANEL_HTML }),
    );
    await page.goto('/');

    await page.getByRole('button', { name: /仪表盘/ }).click();
    const iframe = page.locator('iframe');
    await expect(iframe).toBeVisible();
    await expect(page.getByRole('navigation', { name: '主导航' })).toHaveCount(0);
    await expect(iframe).toHaveAttribute('title', '面板标题');
    await expect(page.frameLocator('iframe').locator('body')).toContainText('ok');
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'dashboard');

    await page.getByRole('button', { name: '返回', exact: true }).click();
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();
    await expect(page.getByRole('navigation', { name: '主导航' })).toBeVisible();
    await expect(page.locator('iframe')).toHaveCount(0);

    await page.getByRole('button', { name: /仪表盘/ }).click();
    await expect(page.locator('iframe')).toHaveAttribute('title', '面板标题');
    await page.getByRole('button', { name: '返回', exact: true }).click();
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();
  });

  test('aborted route shows error without iframe, retry after re-route succeeds', async ({ page }) => {
    await installMockBridge(page);
    await page.route(DASHBOARD_ROUTE, (route) => route.abort());
    await page.goto('/');

    await page.getByRole('button', { name: /仪表盘/ }).click();
    await expect(page.getByText('加载失败：仪表盘没有响应')).toBeVisible();
    await expect(page.getByRole('navigation', { name: '主导航' })).toHaveCount(0);
    await expect(page.locator('iframe')).toHaveCount(0);
    await expectNoHorizontalOverflow(page);

    await page.unroute(DASHBOARD_ROUTE);
    await page.route(DASHBOARD_ROUTE, (route) =>
      route.fulfill({ status: 200, contentType: 'text/html', body: PANEL_HTML }),
    );
    await page.getByRole('button', { name: '重试', exact: true }).click();
    await expect(page.locator('iframe')).toHaveAttribute('title', '面板标题');
    await expect(page.frameLocator('iframe').locator('body')).toContainText('ok');

    await page.getByRole('button', { name: '返回', exact: true }).click();
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();
  });
});
