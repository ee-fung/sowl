import { expect, test } from '@playwright/test';
import { expectNoHorizontalOverflow, installMockBridge, saveScreenshot } from './helpers';

test.describe('外观主题与 AMOLED', () => {
  test('dark theme persistence, AMOLED pure black with contrast, system theme media changes, 360px no overflow', async ({ page }) => {
    await installMockBridge(page);
    await page.goto('/');
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();

    await page.getByRole('button', { name: '设置', exact: true }).click();
    await expect(page.getByRole('heading', { name: '设置' })).toBeVisible();

    await page.getByRole('radio', { name: '深色', exact: true }).click();
    expect(await page.evaluate(() => document.documentElement.dataset.theme)).toBe('dark');
    expect(await page.evaluate(() => localStorage.getItem('sowl.theme'))).toBe('dark');

    await page.getByRole('switch', { name: /AMOLED/ }).click();
    expect(await page.evaluate(() => document.documentElement.dataset.amoled)).toBe('true');
    expect(await page.evaluate(() => localStorage.getItem('sowl.amoled'))).toBe('true');
    await expect
      .poll(() => page.evaluate(() => getComputedStyle(document.body).backgroundColor))
      .toBe('rgb(0, 0, 0)');

    // WCAG contrast ratio of primary text and muted text on pure black exceeds 4.5:1.
    const ratios = await page.evaluate(() => {
      const parseRgb = (s: string) => s.match(/\d+/g)!.map(Number).slice(0, 3);
      const lum = (rgb: number[]) =>
        rgb
          .map((v) => {
            const c = v / 255;
            return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
          })
          .reduce((acc, v, i) => acc + v * [0.2126, 0.7152, 0.0722][i], 0);
      const bgLum = lum(parseRgb(getComputedStyle(document.body).backgroundColor));
      const labelLum = lum(parseRgb(getComputedStyle(document.querySelector('.setting-label')!).color));
      const mutedLum = lum(parseRgb(getComputedStyle(document.querySelector('.setting-desc')!).color));
      return {
        label: (labelLum + 0.05) / (bgLum + 0.05),
        muted: (mutedLum + 0.05) / (bgLum + 0.05),
      };
    });
    expect(ratios.label).toBeGreaterThan(7);
    expect(ratios.muted).toBeGreaterThan(4.5);
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'amoled-dark-settings');

    // Persists across reload.
    await page.reload();
    expect(await page.evaluate(() => document.documentElement.dataset.theme)).toBe('dark');
    expect(await page.evaluate(() => document.documentElement.dataset.amoled)).toBe('true');
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'amoled-dark');

    // Home buttons on dark/AMOLED surfaces.
    await page.getByRole('button', { name: '首页', exact: true }).click();
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();
    await expectNoHorizontalOverflow(page);
    await saveScreenshot(page, 'home-amoled-dark');

    // System theme reacts to prefers-color-scheme changes.
    await page.getByRole('button', { name: '设置', exact: true }).click();
    await page.emulateMedia({ colorScheme: 'dark' });
    await page.getByRole('radio', { name: '跟随系统', exact: true }).click();
    expect(await page.evaluate(() => document.documentElement.dataset.theme)).toBe('dark');
    await page.emulateMedia({ colorScheme: 'light' });
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');

    // Turn AMOLED off and switch light theme back on.
    await page.getByRole('switch', { name: /AMOLED/ }).click();
    expect(await page.evaluate(() => document.documentElement.dataset.amoled)).toBe('false');
    await page.getByRole('radio', { name: '浅色', exact: true }).click();
    expect(await page.evaluate(() => document.documentElement.dataset.theme)).toBe('light');
    await saveScreenshot(page, 'settings-light');

    // 360px narrow phone width has no horizontal overflow on home or settings.
    await page.setViewportSize({ width: 360, height: 740 });
    await expectNoHorizontalOverflow(page);
    await page.getByRole('button', { name: '首页', exact: true }).click();
    await expectNoHorizontalOverflow(page);
  });
});
