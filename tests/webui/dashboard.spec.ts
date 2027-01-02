import { expect, test } from '@playwright/test';
import { expectNoHorizontalOverflow, installMockBridge, saveScreenshot } from './helpers';

const DASHBOARD_ROUTE = 'http://127.0.0.1:9090/dashboard/';
const PANEL_HTML =
  '<html><head><title>面板标题</title></head><body style="margin:0;border:6px solid rgb(20, 40, 80);background:rgb(250, 251, 252);box-sizing:border-box;min-height:100vh">ok</body></html>';

async function waitForSubpageAnimation(page: import('@playwright/test').Page): Promise<void> {
  await page.locator('.subpage').evaluate((el) => Promise.all(el.getAnimations().map((a) => a.finished)));
}

async function expectNoDocumentVerticalScroll(page: import('@playwright/test').Page): Promise<void> {
  const { scrollHeight, clientHeight } = await page.evaluate(() => ({
    scrollHeight: document.documentElement.scrollHeight,
    clientHeight: document.documentElement.clientHeight,
  }));
  expect(scrollHeight).toBeLessThanOrEqual(clientHeight);
}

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
    await expect(page.getByRole('heading', { name: '仪表盘' })).toBeVisible();
    await expect(page.getByRole('button', { name: '返回', exact: true })).toBeVisible();
    await waitForSubpageAnimation(page);

    const headerBox = (await page.locator('.sub-header').boundingBox())!;
    const frameCardBox = (await page.locator('.dashboard-frame-card').boundingBox())!;
    const iframeBox = (await iframe.boundingBox())!;
    expect(Math.abs(headerBox.y)).toBeLessThanOrEqual(1);
    for (const box of [frameCardBox, iframeBox]) {
      expect(Math.abs(box.x)).toBeLessThanOrEqual(1);
      expect(Math.abs(box.width - page.viewportSize()!.width)).toBeLessThanOrEqual(1);
      expect(Math.abs(box.y - (headerBox.y + headerBox.height))).toBeLessThanOrEqual(1);
      expect(Math.abs(box.y + box.height - page.viewportSize()!.height)).toBeLessThanOrEqual(1);
    }

    const panelBody = page.frameLocator('iframe').locator('body');
    await expect(panelBody).toHaveCSS('border-top-width', '6px');
    await expect(panelBody).toHaveCSS('background-color', 'rgb(250, 251, 252)');
    await expectNoHorizontalOverflow(page);
    await expectNoDocumentVerticalScroll(page);
    await saveScreenshot(page, 'dashboard');

    await page.getByRole('button', { name: '返回', exact: true }).click();
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();
    await expect(page.getByRole('navigation', { name: '主导航' })).toBeVisible();
    await expect(page.locator('iframe')).toHaveCount(0);
    await expect(page.locator('.app-main')).toHaveCSS('max-width', '760px');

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
    await expectNoDocumentVerticalScroll(page);
    const errorCardBox = (await page.locator('.dashboard-page > .empty-state').boundingBox())!;
    expect(errorCardBox.height).toBeGreaterThan(page.viewportSize()!.height / 2);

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
