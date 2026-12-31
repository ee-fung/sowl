import { expect, test } from '@playwright/test';
import { installMockBridge } from './helpers';

interface ColorAuditResult {
  referencedUndefined: string[];
  contrast: Record<string, number>;
  warningHexRgb: number[];
  accentHueCosine: number;
  dangerHueCosine: number;
}

async function auditTheme(page: import('@playwright/test').Page, theme: 'light' | 'dark', amoled: boolean): Promise<ColorAuditResult> {
  return page.evaluate(
    ({ theme, amoled }) => {
      const root = document.documentElement;
      root.dataset.theme = theme;
      root.dataset.amoled = amoled ? 'true' : 'false';
      root.style.transition = 'none';

      interface Rgba {
        r: number;
        g: number;
        b: number;
        a: number;
      }
      const parseColor = (str: string): Rgba => {
        const s = str.trim();
        if (s.startsWith('color(')) {
          const inner = s.slice(s.indexOf('(') + 1, -1);
          const parts = inner.split('/').map((p) => p.trim());
          const ch = parts[0].split(/\s+/).slice(1).map(Number);
          const a = parts.length > 1 ? Number(parts[1]) : 1;
          return { r: Math.round(ch[0] * 255), g: Math.round(ch[1] * 255), b: Math.round(ch[2] * 255), a };
        }
        const nums = (s.match(/-?[\d.]+/g) ?? []).map(Number);
        return { r: nums[0], g: nums[1], b: nums[2], a: nums.length > 3 ? nums[3] : 1 };
      };
      const blend = (fg: Rgba, bg: Rgba): Rgba => ({
        r: fg.a * fg.r + (1 - fg.a) * bg.r,
        g: fg.a * fg.g + (1 - fg.a) * bg.g,
        b: fg.a * fg.b + (1 - fg.a) * bg.b,
        a: 1,
      });
      const luminance = (c: Rgba) => {
        const f = (v: number) => {
          const x = v / 255;
          return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4;
        };
        return 0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b);
      };
      const contrastRatio = (c1: Rgba, c2: Rgba) => {
        const l1 = luminance(c1);
        const l2 = luminance(c2);
        return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
      };
      const resolveColor = (expr: string, bgExpr?: string): Rgba => {
        const el = document.createElement('div');
        if (bgExpr) el.style.backgroundColor = bgExpr;
        el.style.color = expr;
        el.style.display = 'inline-block';
        el.style.width = '1px';
        el.style.height = '1px';
        document.body.appendChild(el);
        const cs = getComputedStyle(el);
        const fg = parseColor(cs.color);
        const bg = bgExpr ? parseColor(cs.backgroundColor) : { r: 0, g: 0, b: 0, a: 0 };
        el.remove();
        return bgExpr ? blend(fg, bg) : fg;
      };
      const token = (name: string, bgToken?: string) =>
        resolveColor(`var(${name})`, bgToken ? `var(${bgToken})` : undefined);

      // 1. Every var(--token) referenced in stylesheets must be defined on <html>.
      const referenced = new Set<string>();
      for (const sheet of Array.from(document.styleSheets)) {
        let rules: CSSRuleList | undefined;
        try {
          rules = sheet.cssRules;
        } catch {
          continue;
        }
        if (!rules) continue;
        for (const rule of Array.from(rules)) {
          const text = rule.cssText;
          for (const m of text.matchAll(/var\(\s*(--[a-zA-Z0-9_-]+)/g)) referenced.add(m[1]);
        }
      }
      const rootCs = getComputedStyle(root);
      const referencedUndefined = [...referenced].filter((t) => rootCs.getPropertyValue(t).trim() === '');

      // 2. Contrast checks (soft backgrounds composited over --surface / --bg).
      const surface = token('--surface');
      const bg = token('--bg');
      const accentSoftOverSurface = token('--accent-soft', '--surface');
      const dangerSoftOverSurface = token('--danger-soft-bg', '--surface');
      const toastBgOverBg = token('--toast-bg', '--bg');

      const contrast: Record<string, number> = {
        'text on bg': contrastRatio(token('--text'), bg),
        'text on surface': contrastRatio(token('--text'), surface),
        'muted on bg': contrastRatio(token('--muted'), bg),
        'muted on surface': contrastRatio(token('--muted'), surface),
        'accent-text on surface': contrastRatio(token('--accent-text'), surface),
        'accent-text on accent-soft': contrastRatio(token('--accent-text'), accentSoftOverSurface),
        'danger-soft-text on surface': contrastRatio(token('--danger-soft-text'), surface),
        'danger-soft-text on danger-soft-bg': contrastRatio(token('--danger-soft-text'), dangerSoftOverSurface),
        'log-error on code-bg': contrastRatio(token('--log-error'), token('--code-bg')),
        'log-warn on code-bg': contrastRatio(token('--log-warn'), token('--code-bg')),
        'log-info on code-bg': contrastRatio(token('--log-info'), token('--code-bg')),
        'log-debug on code-bg': contrastRatio(token('--log-debug'), token('--code-bg')),
        'toast-text on toast-bg': contrastRatio(token('--toast-text'), toastBgOverBg),
        'on-primary on primary': contrastRatio(token('--on-primary'), token('--primary')),
        'on-primary on primary-hover': contrastRatio(token('--on-primary'), token('--primary-hover')),
        'on-danger on danger': contrastRatio(token('--on-danger'), token('--danger')),
        'on-danger on danger-hover': contrastRatio(token('--on-danger'), token('--danger-hover')),
        'on-warning on warning': contrastRatio(token('--on-warning'), token('--warning')),
        'on-warning on warning-hover': contrastRatio(token('--on-warning'), token('--warning-hover')),
      };

      // 3. Approved semantic palette anchors and hover behavior (darker for white text).
      const warningProbe = token('--warning');
      const accentDelta = {
        r: accentSoftOverSurface.r - surface.r,
        g: accentSoftOverSurface.g - surface.g,
        b: accentSoftOverSurface.b - surface.b,
      };
      const primaryColor = token('--primary');
      const primaryDelta = {
        r: primaryColor.r - surface.r,
        g: primaryColor.g - surface.g,
        b: primaryColor.b - surface.b,
      };
      const dangerDelta = {
        r: dangerSoftOverSurface.r - surface.r,
        g: dangerSoftOverSurface.g - surface.g,
        b: dangerSoftOverSurface.b - surface.b,
      };
      const dangerColor = token('--danger');
      const dangerMainDelta = {
        r: dangerColor.r - surface.r,
        g: dangerColor.g - surface.g,
        b: dangerColor.b - surface.b,
      };
      const cos = (u: { r: number; g: number; b: number }, v: { r: number; g: number; b: number }) => {
        const dot = u.r * v.r + u.g * v.g + u.b * v.b;
        const nu = Math.hypot(u.r, u.g, u.b);
        const nv = Math.hypot(v.r, v.g, v.b);
        return dot / (nu * nv);
      };

      return {
        referencedUndefined,
        contrast,
        warningHexRgb: [Math.round(warningProbe.r), Math.round(warningProbe.g), Math.round(warningProbe.b)],
        accentHueCosine: cos(accentDelta, primaryDelta),
        dangerHueCosine: cos(dangerDelta, dangerMainDelta),
      };
    },
    { theme, amoled },
  );
}

test.describe('Token 色板契约', () => {
  test('浅色、深色、AMOLED 三套主题对比度、派生色同步与引用完整性', async ({ page }) => {
    await installMockBridge(page);
    await page.goto('/');
    await expect(page.getByRole('heading', { name: '运行中' })).toBeVisible();

    const configs: Array<{ name: string; theme: 'light' | 'dark'; amoled: boolean; expectedWarning: number[] }> = [
      { name: '浅色', theme: 'light', amoled: false, expectedWarning: [238, 157, 0] },
      { name: '深色', theme: 'dark', amoled: false, expectedWarning: [230, 144, 0] },
      { name: 'AMOLED', theme: 'dark', amoled: true, expectedWarning: [230, 144, 0] },
    ];

    for (const cfg of configs) {
      const r = await auditTheme(page, cfg.theme, cfg.amoled);
      expect(r.referencedUndefined, `${cfg.name} 存在未定义 token`).toEqual([]);
      expect(r.contrast['text on bg'], `${cfg.name} text/bg`).toBeGreaterThanOrEqual(7);
      expect(r.contrast['text on surface'], `${cfg.name} text/surface`).toBeGreaterThanOrEqual(7);
      expect(r.contrast['muted on bg'], `${cfg.name} muted/bg`).toBeGreaterThanOrEqual(4.5);
      expect(r.contrast['muted on surface'], `${cfg.name} muted/surface`).toBeGreaterThanOrEqual(4.5);

      for (const key of [
        'accent-text on surface',
        'accent-text on accent-soft',
        'danger-soft-text on surface',
        'danger-soft-text on danger-soft-bg',
        'log-error on code-bg',
        'log-warn on code-bg',
        'log-info on code-bg',
        'log-debug on code-bg',
        'toast-text on toast-bg',
        'on-primary on primary',
        'on-primary on primary-hover',
        'on-danger on danger',
        'on-danger on danger-hover',
      ]) {
        expect(r.contrast[key], `${cfg.name} ${key}=${r.contrast[key].toFixed(2)}`).toBeGreaterThanOrEqual(4.5);
      }

      // Hover darkens -> white text contrast must be higher on hover than normal.
      expect(r.contrast['on-primary on primary-hover']).toBeGreaterThan(r.contrast['on-primary on primary']);
      expect(r.contrast['on-danger on danger-hover']).toBeGreaterThan(r.contrast['on-danger on danger']);
      expect(r.contrast['on-warning on warning-hover']).toBeGreaterThan(r.contrast['on-warning on warning']);

      // 黄色按钮锚定方案 A 的精确色值，hover 白字仍可读（色相约束下已取最优深度）。
      expect(r.warningHexRgb, `${cfg.name} --warning`).toEqual(cfg.expectedWarning);
      expect(r.contrast['on-warning on warning']).toBeGreaterThanOrEqual(2.2);

      // 派生 soft 色与主色方向一致（余弦相似度验证色相未漂移）。
      expect(r.accentHueCosine).toBeGreaterThan(0.98);
      expect(r.dangerHueCosine).toBeGreaterThan(0.98);
    }
  });

  test('浏览器顶栏 theme-color 与色板 --bg 保持同步', async ({ page }) => {
    await installMockBridge(page);

    const cases: Array<{ mode: string; amoled: boolean }> = [
      { mode: 'light', amoled: false },
      { mode: 'dark', amoled: false },
      { mode: 'dark', amoled: true },
    ];
    for (const c of cases) {
      await page.goto('/');
      await page.evaluate(({ mode, amoled }) => {
        localStorage.setItem('sowl.theme', mode);
        localStorage.setItem('sowl.amoled', amoled ? 'true' : 'false');
      }, c);
      await page.reload();
      const info = await page.evaluate(() => {
        const meta = document.querySelector('meta[name="theme-color"]')?.getAttribute('content') ?? '';
        const bg = getComputedStyle(document.documentElement).getPropertyValue('--bg').trim();
        return { meta, bg };
      });
      expect(info.meta.toLowerCase()).toBe(info.bg.toLowerCase());
    }
  });
});
