// Plan M6 "Done when": Playwright covers search, restore, Empty trash and Change
// folder (mocked), at the plan's four viewports. The browser preview runs on an
// in-memory folder; `window.shadowAgent` plays another app changing it, and the
// folder picker is pretend (`window.__shadowPick`). The index behind the phone's
// search is covered by cargo test (shadow-core search::, the app's store::).

import { test, expect, type Page } from '@playwright/test';

const twoPane = (page: Page) => (page.viewportSize()?.width ?? 0) >= 840;
const shot = (page: Page, name: string) => page.screenshot({ path: `../out/M6/playwright-${test.info().project.name}-${name}.png` });
const row = (page: Page, path: string) => page.locator(`.ph-home .ph-row[data-path="${path}"]`);
const result = (page: Page, path: string) => page.locator(`[data-test=results] .ph-row[data-path="${path}"]`);
const back = (page: Page) => page.evaluate(() => (window as unknown as { __shadowBack: () => boolean }).__shadowBack());

type Agent = { write(p: string, c: string): void; rename(a: string, b: string): void };
const agent = {
  write: (page: Page, p: string, c: string) => page.evaluate(([p, c]) => (window as unknown as { shadowAgent: Agent }).shadowAgent.write(p, c), [p, c]),
  rename: (page: Page, a: string, b: string) => page.evaluate(([a, b]) => (window as unknown as { shadowAgent: Agent }).shadowAgent.rename(a, b), [a, b]),
};

async function openHome(page: Page) {
  await page.goto('/?mobile&seed=demo');
  await expect(page.locator('.ph-home')).toBeVisible();
  await expect(row(page, 'Personal/Groceries.md')).toBeVisible();
}

async function search(page: Page, q: string) {
  const field = page.getByRole('searchbox', { name: 'Search notes' });
  if (!(await field.isVisible())) await page.locator('.ph-search-text').click();
  await expect(field).toBeFocused();
  await field.fill(q);
}

const results = (page: Page) => page.locator('[data-test=results] .ph-row').evaluateAll((els) => els.map((e) => (e as HTMLElement).dataset.path));

async function fromDrawer(page: Page, item: 'Trash' | 'Settings') {
  await page.locator('[data-test=menu]').click();
  await expect(page.locator('[data-test=drawer]')).toHaveClass(/open/);
  await page.waitForTimeout(300);
  await page.locator('[data-test=drawer]').getByRole('button', { name: item, exact: true }).click();
  await expect(page.locator(`[data-test=${item.toLowerCase()}]`)).toBeVisible();
  await page.waitForTimeout(300); // the drawer's scrim fading out
}

async function swipeRight(page: Page, path: string) {
  await row(page, path).scrollIntoViewIfNeeded();
  const box = (await row(page, path).boundingBox())!;
  const y = box.y + box.height / 2;
  await page.mouse.move(box.x + 40, y);
  await page.mouse.down();
  for (let i = 1; i <= 10; i++) await page.mouse.move(box.x + 40 + (box.width * 0.7 * i) / 10, y);
  await page.mouse.up();
  await expect(row(page, path)).toHaveCount(0);
  await expect(page.locator('.ph-snack')).toContainText('to Trash');
}

test('search: every word in the title or text, marked, title matches first; opens the note', async ({ page }) => {
  await openHome(page);
  await agent.write(page, 'Work/Q1 plan.md', '- the extension launch waits for the store review\n');
  await agent.write(page, 'Ideas/Launch checklist.md', 'Icon, screenshots, privacy policy, listing\n');
  await search(page, 'launch');
  await expect(page.locator('[data-test=count]')).toHaveText('3 notes');
  // Title matches first, then the most recently changed.
  await expect.poll(() => results(page)).toEqual(['Ideas/Launch checklist.md', 'Work/Q1 plan.md', 'Work/Client call Ramme site.md']);
  await expect(result(page, 'Ideas/Launch checklist.md').locator('.t b mark')).toHaveText('Launch');
  await expect(result(page, 'Work/Client call Ramme site.md').locator('.x')).toHaveText('Move launch to Friday. Hero copy needs another pass.');
  await expect(result(page, 'Work/Client call Ramme site.md').locator('.x mark')).toHaveText('launch');
  await expect(result(page, 'Work/Q1 plan.md').locator('.ph-tag')).toHaveText('Work');
  await shot(page, 'search');
  // Every word must match: in the title or the text.
  await search(page, 'LAUNCH friday');
  await expect(page.locator('[data-test=count]')).toHaveText('1 note');
  await expect(result(page, 'Work/Client call Ramme site.md').locator('mark')).toHaveText(['launch', 'Friday']);
  // A result opens the note: beside the results on wide screens, on its own otherwise.
  await result(page, 'Work/Client call Ramme site.md').click();
  await expect(page.locator('.ph-editor .title')).toHaveValue('Client call Ramme site');
  if (twoPane(page)) {
    await expect(page.locator('[data-test=search]')).toBeVisible();
    await expect(result(page, 'Work/Client call Ramme site.md')).toHaveClass(/sel/);
    await shot(page, 'search-open');
  } else {
    await expect(page.locator('[data-test=search]')).toHaveCount(0);
    // Back returns to the results, with the words kept.
    expect(await back(page)).toBe(true);
    await expect(page.getByRole('searchbox', { name: 'Search notes' })).toHaveValue('LAUNCH friday');
    await expect(page.locator('[data-test=count]')).toHaveText('1 note');
  }
  // Back closes search; Home is as it was.
  expect(await back(page)).toBe(true);
  await expect(page.locator('[data-test=search]')).toHaveCount(0);
  await expect(row(page, 'Personal/Groceries.md')).toBeVisible();
});

test('no results: says so, and search sees changes made outside the app and renames', async ({ page }) => {
  await openHome(page);
  await search(page, 'saffron');
  await expect(page.locator('[data-test=no-results]')).toContainText('No notes match “saffron”');
  await expect(page.locator('[data-test=no-results]')).toContainText('Check the spelling, or try fewer words.');
  await shot(page, 'no-results');
  // Another app adds saffron to a note: the next search finds it.
  await agent.write(page, 'Personal/Groceries.md', '- [ ] Milk\n- [ ] Saffron\n');
  await search(page, '');
  await expect(page.locator('[data-test=search-idle]')).toBeVisible();
  await search(page, 'saffron');
  await expect.poll(() => results(page)).toEqual(['Personal/Groceries.md']);
  // And renames it: found under its new name only.
  await agent.rename(page, 'Personal/Groceries.md', 'Personal/Shopping.md');
  await search(page, 'saffro');
  await search(page, 'saffron');
  await expect.poll(() => results(page)).toEqual(['Personal/Shopping.md']);
  await expect(result(page, 'Personal/Shopping.md').locator('.t b')).toHaveText('Shopping');
  // Clear empties the field and keeps search open.
  await page.getByRole('button', { name: 'Clear' }).click();
  await expect(page.getByRole('searchbox', { name: 'Search notes' })).toHaveValue('');
  await expect(page.locator('[data-test=search-idle]')).toBeVisible();
});

test('restore: Trash lists what was deleted with the days left; Restore puts it back, Undo sends it back', async ({ page }) => {
  await openHome(page);
  await swipeRight(page, 'Personal/Groceries.md');
  await swipeRight(page, 'Inbox/How to price a SaaS product.md');
  await fromDrawer(page, 'Trash');
  const trash = page.locator('[data-test=trash]');
  await expect(trash).toContainText('Notes here are removed for good after 30 days.');
  const groceries = trash.locator('.ph-trow[data-original="Personal/Groceries.md"]');
  await expect(groceries.locator('b')).toHaveText('Groceries');
  await expect(groceries.locator('small')).toHaveText('Personal · 30 days left');
  await expect(trash.locator('.ph-trow')).toHaveCount(2);
  await shot(page, 'trash');
  await groceries.getByRole('button', { name: 'Restore Groceries' }).click();
  await expect(page.locator('.ph-snack')).toContainText('Note restored to Personal.');
  await expect(trash.locator('.ph-trow')).toHaveCount(1);
  await shot(page, 'restored');
  // Undo: back in Trash.
  await page.locator('.ph-snack').getByRole('button', { name: 'Undo' }).click();
  await expect(trash.locator('.ph-trow')).toHaveCount(2);
  await groceries.getByRole('button', { name: 'Restore Groceries' }).click();
  await expect(trash.locator('.ph-trow')).toHaveCount(1);
  // Home has it again, where it was.
  expect(await back(page)).toBe(true);
  await expect(page.locator('[data-test=trash]')).toHaveCount(0);
  await expect(row(page, 'Personal/Groceries.md')).toBeVisible();
  await expect(row(page, 'Inbox/How to price a SaaS product.md')).toHaveCount(0);
});

test('Empty trash: asks first, Cancel keeps everything, then Trash is empty for good', async ({ page }) => {
  await openHome(page);
  await fromDrawer(page, 'Trash');
  await expect(page.locator('[data-test=trash-empty]')).toContainText('Trash is empty');
  await expect(page.locator('[data-test=empty-trash]')).toHaveCount(0);
  await shot(page, 'trash-empty');
  expect(await back(page)).toBe(true);
  await swipeRight(page, 'Personal/Groceries.md');
  await swipeRight(page, 'Inbox/How to price a SaaS product.md');
  await fromDrawer(page, 'Trash');
  await expect(page.locator('[data-test=trash] .ph-trow')).toHaveCount(2);
  await page.locator('[data-test=empty-trash]').click();
  const sheet = page.locator('.ph-sheet');
  await expect(sheet).toContainText('Empty Trash?');
  await expect(sheet).toContainText("Everything in Trash is deleted for good. This can't be undone.");
  await shot(page, 'empty-trash-ask');
  await sheet.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.locator('[data-test=trash] .ph-trow')).toHaveCount(2);
  await page.locator('[data-test=empty-trash]').click();
  await page.locator('.ph-sheet').getByRole('button', { name: 'Empty Trash' }).click();
  await expect(page.locator('[data-test=trash-empty]')).toBeVisible();
  await expect(page.locator('.ph-snack')).toContainText('Trash emptied.');
  // Gone for good: not on Home either.
  expect(await back(page)).toBe(true);
  await expect(row(page, 'Personal/Groceries.md')).toHaveCount(0);
  await expect(row(page, 'Inbox/How to price a SaaS product.md')).toHaveCount(0);
});

test('Change folder (mocked): a cancelled pick keeps the folder; another folder is listed instead', async ({ page }) => {
  await openHome(page);
  await fromDrawer(page, 'Settings');
  const settings = page.locator('[data-test=settings]');
  await expect(settings.locator('[data-test=folder]')).toContainText('in-memory preview');
  await expect(settings.locator('[data-test=version]')).toHaveText(/^\d+\.\d+\.\d+$/);
  await shot(page, 'settings');
  await page.evaluate(() => ((window as unknown as { __shadowPick?: string }).__shadowPick = 'cancelled'));
  await settings.locator('[data-test=change-folder]').click();
  await expect(page.locator('.ph-snack')).toContainText('Notes folder not changed.');
  await page.evaluate(() => ((window as unknown as { __shadowPick?: string }).__shadowPick = 'same'));
  await settings.locator('[data-test=change-folder]').click();
  await expect(page.locator('.ph-snack')).toContainText('That is already your notes folder.');
  await page.evaluate(() => delete (window as unknown as { __shadowPick?: string }).__shadowPick);
  await settings.locator('[data-test=change-folder]').click();
  await expect(page.locator('.ph-snack')).toContainText('Notes folder changed.');
  await expect(settings.locator('[data-test=folder]')).toHaveText('Documents/Synced notes');
  await shot(page, 'folder-changed');
  expect(await back(page)).toBe(true);
  await expect(row(page, 'Inbox/From the PC.md')).toBeVisible();
  await expect(row(page, 'Garden/Seeds to order.md')).toBeVisible();
  await expect(row(page, 'Personal/Groceries.md')).toHaveCount(0);
  await expect(page.getByRole('tab', { name: 'Garden' })).toBeVisible();
  // Search reads the new folder.
  await search(page, 'basil');
  await expect.poll(() => results(page)).toEqual(['Garden/Seeds to order.md']);
});

test('theme: System, Light and Dark, remembered', async ({ page }) => {
  await openHome(page);
  await fromDrawer(page, 'Settings');
  const theme = page.getByRole('radiogroup', { name: 'Theme' });
  await expect(theme.getByRole('radio', { name: 'System' })).toHaveAttribute('aria-checked', 'true');
  await theme.getByRole('radio', { name: 'Dark' }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await shot(page, 'settings-dark');
  await page.reload();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await fromDrawer(page, 'Settings');
  await expect(theme.getByRole('radio', { name: 'Dark' })).toHaveAttribute('aria-checked', 'true');
  await theme.getByRole('radio', { name: 'Light' }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await theme.getByRole('radio', { name: 'System' }).click();
  await expect(page.locator('html')).not.toHaveAttribute('data-theme', /./);
  expect(await page.evaluate(() => localStorage.getItem('shadow.theme'))).toBeNull();
});

test('Check for updates: tapped only, says when the app is up to date or offers the download', async ({ page }) => {
  await openHome(page);
  await fromDrawer(page, 'Settings');
  const settings = page.locator('[data-test=settings]');
  await expect(settings.locator('[data-test=update-note]')).toHaveText('Asks GitHub for the newest release');
  await settings.locator('[data-test=check-update]').click();
  await expect(settings.locator('[data-test=update-note]')).toHaveText('You have the latest version');
  await shot(page, 'update-latest');
  await page.evaluate(() => ((window as unknown as { __shadowUpdate?: string }).__shadowUpdate = '9.9.9'));
  await settings.locator('[data-test=check-update]').click();
  await expect(settings.locator('[data-test=update-note]')).toHaveText('Version 9.9.9 is available');
  await expect(settings.locator('[data-test=update-download]')).toBeVisible();
  await shot(page, 'update-available');
});
