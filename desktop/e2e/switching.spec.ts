import { expect, test, type Page } from '@playwright/test';

// Round 3, PR E: switching between All, a folder and All folders is calm. The chips
// keep their order while the app is open, a folder picked from All folders is added
// at the end and slid into view, and the list swaps in place keeping each folder's
// scroll.

const chipNames = (page: Page) => page.getByRole('tab').allInnerTexts();

test('chips keep their order while switching; one from All folders goes at the end', async ({ page }) => {
  await page.goto('/?mobile&seed=folders');
  await expect(page.locator('.ph-row').first()).toBeVisible();
  const first = await chipNames(page);
  expect(first.length).toBe(6); // All, Inbox and four recent
  // Tap through every folder chip and back to All: nothing moves.
  for (const name of first.slice(2)) {
    await page.getByRole('tab', { name, exact: true }).click();
    await expect(page.getByRole('tab', { name, exact: true })).toHaveAttribute('aria-selected', 'true');
    expect(await chipNames(page)).toEqual(first);
  }
  await page.getByRole('tab', { name: 'All', exact: true }).click();
  expect(await chipNames(page)).toEqual(first);
  // From All folders: Music joins at the end, in sight; the others stay where they were.
  await page.locator('[data-test=all-folders-chip]').click();
  await page.waitForTimeout(350);
  await page.locator('[data-test=folders] [data-folder="Music"]').click();
  const music = page.getByRole('tab', { name: 'Music', exact: true });
  await expect(music).toHaveAttribute('aria-selected', 'true');
  expect(await chipNames(page)).toEqual([...first, 'Music']);
  await expect(music).toBeInViewport();
  await page.screenshot({ path: `../out/polish/playwright-${test.info().project.name}-chips-after-all-folders.png` });
  // Going back to All keeps Music there, and the order is unchanged.
  await page.getByRole('tab', { name: 'All', exact: true }).click();
  expect(await chipNames(page)).toEqual([...first, 'Music']);
});

test('the list swaps in place and each folder keeps its scroll', async ({ page }) => {
  await page.setViewportSize({ width: 412, height: 500 });
  await page.goto('/?mobile&seed=folders');
  await expect(page.locator('.ph-row').first()).toBeVisible();
  const list = page.locator('[data-test=list]');
  await list.evaluate((el) => ((el as HTMLElement & { mark?: number }).mark = 1));
  await list.evaluate((el) => (el.scrollTop = 300));
  await page.waitForTimeout(100);
  const name = (await chipNames(page))[2];
  await page.getByRole('tab', { name, exact: true }).click();
  await expect(page.getByRole('tab', { name, exact: true })).toHaveAttribute('aria-selected', 'true');
  // Same list element (not a new one), at the top for this folder.
  expect(await list.evaluate((el) => (el as HTMLElement & { mark?: number }).mark)).toBe(1);
  expect(await list.evaluate((el) => el.scrollTop)).toBe(0);
  // Back to All: where it was.
  await page.getByRole('tab', { name: 'All', exact: true }).click();
  expect(await list.evaluate((el) => (el as HTMLElement & { mark?: number }).mark)).toBe(1);
  expect(await list.evaluate((el) => el.scrollTop)).toBe(300);
  // And its rows are drawn there, not a blank stretch.
  const drawn = await page.locator('.ph-slot').evaluateAll((els) => els.map((e) => parseFloat((e as HTMLElement).style.top)));
  expect(drawn.some((t) => t >= 300 && t < 800)).toBe(true);
});
