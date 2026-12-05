import { test, expect, type Page } from '@playwright/test';

// Round 4: Home's spacing and a calm way back from Trash and Settings.

async function openHome(page: Page) {
  await page.goto('/?mobile&seed=demo');
  await expect(page.locator('.ph-home .ph-row').first()).toBeVisible();
}

async function fromDrawer(page: Page, item: 'Trash' | 'Settings') {
  await page.locator('[data-test=menu]').click();
  await expect(page.locator('[data-test=drawer]')).toHaveClass(/open/);
  await page.waitForTimeout(300);
  await page.locator('[data-test=drawer]').getByRole('button', { name: item, exact: true }).click();
  await expect(page.locator(`[data-test=${item.toLowerCase()}]`)).toBeVisible();
  await page.waitForTimeout(400);
}

for (const item of ['Trash', 'Settings'] as const) {
  test(`back from ${item}: the panel slides away whole, it never vanishes and comes back`, async ({ page }) => {
    await openHome(page);
    if (item === 'Trash') {
      // Something in the Trash, so its list has rows to keep while it slides.
      const row = page.locator('.ph-home .ph-row[data-path="Personal/Groceries.md"]');
      const box = (await row.boundingBox())!;
      await page.mouse.move(box.x + 40, box.y + box.height / 2);
      await page.mouse.down();
      for (let i = 1; i <= 8; i++) await page.mouse.move(box.x + 40 + i * 30, box.y + box.height / 2);
      await page.mouse.up();
      await expect(page.locator('.ph-snack')).toBeVisible();
    }
    await fromDrawer(page, item);
    // Watch every frame from the moment Back is pressed: the panel, its rows.
    await page.evaluate(() => {
      const w = window as unknown as { __frames: { panels: number; rows: number; t: number }[] };
      w.__frames = [];
      const t0 = performance.now();
      const tick = () => {
        const panels = document.querySelectorAll('.ph-panel').length;
        const rows = document.querySelectorAll('.ph-panel .ph-trow').length;
        w.__frames.push({ panels, rows, t: performance.now() - t0 });
        if (performance.now() - t0 < 600) requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
      (window as unknown as { __shadowBack: () => boolean }).__shadowBack();
    });
    await page.waitForTimeout(700);
    const frames = await page.evaluate(() => (window as unknown as { __frames: { panels: number; rows: number; t: number }[] }).__frames);
    // Once gone, it stays gone: no frame without the panel before one with it.
    const firstGone = frames.findIndex((f) => f.panels === 0);
    expect(firstGone).toBeGreaterThan(0);
    expect(frames.slice(firstGone).every((f) => f.panels === 0)).toBe(true);
    // And it was there for the slide (not cut short), with its rows all along.
    expect(frames[firstGone].t).toBeGreaterThan(150);
    if (item === 'Trash') expect(frames.slice(0, firstGone).every((f) => f.rows > 0)).toBe(true);
  });
}

test('Home has room: search bar, chips and list apart; the Note button a pill clear of the bottom', async ({ page }) => {
  await openHome(page);
  // Android's bars, as WebShell.kt sets them.
  await page.evaluate(() => {
    document.documentElement.classList.add('android');
    document.documentElement.style.setProperty('--inset-top', '32px');
    document.documentElement.style.setProperty('--inset-bottom', '24px');
  });
  const box = async (sel: string) => (await page.locator(sel).first().boundingBox())!;
  const search = await box('.ph-search');
  const chips = await box('.ph-chip');
  const list = await box('[data-test=list]');
  const app = await box('.ph');
  const fab = await box('.ph-fab');
  expect(chips.y - (search.y + search.height)).toBeGreaterThanOrEqual(16);
  expect(list.y - (chips.y + chips.height)).toBeGreaterThanOrEqual(14);
  expect(app.y + app.height - (fab.y + fab.height)).toBeGreaterThanOrEqual(32);
  const radius = await page.locator('.ph-fab').evaluate((e) => parseFloat(getComputedStyle(e).borderTopLeftRadius));
  expect(radius).toBe(fab.height / 2);
  // The list's end scrolls clear of the button.
  await page.locator('[data-test=list]').evaluate((e) => e.scrollTo(0, e.scrollHeight));
  await page.waitForTimeout(200);
  const last = await page.locator('[data-test=list] .ph-row').evaluateAll((els) => Math.max(...els.map((e) => e.getBoundingClientRect().bottom)));
  expect(last).toBeLessThanOrEqual(fab.y - 8);
  await page.locator('[data-test=list]').evaluate((e) => e.scrollTo(0, 0));
  await page.waitForTimeout(200);
  await page.screenshot({ path: `../out/round4/playwright-${test.info().project.name}-home.png` });
});
