// Plan M4 "Done when": Playwright at all four viewports covers grouping, two-pane
// selection, the empty state, Undo and folder delete. Each test runs in every
// project of playwright.config.ts and checks what that window width should show
// (plan W4: under 600 one pane, 600-839 one centred column, 840 and up two panes).

import { test, expect, type Page } from '@playwright/test';

const twoPane = (page: Page) => (page.viewportSize()?.width ?? 0) >= 840;

async function openHome(page: Page, seed = 'demo') {
  await page.goto(`/?mobile&seed=${seed}`);
  await expect(page.locator('.ph-home')).toBeVisible();
}

/**
 * The list's headings and notes, top to bottom, as "# Heading" and paths. The list
 * only draws what is near the screen, so this scrolls through it.
 */
async function listOrder(page: Page): Promise<string[]> {
  const seen = new Map<number, string>();
  const list = page.locator('[data-test=list]');
  const { scrollHeight, clientHeight } = await list.evaluate((el) => ({ scrollHeight: el.scrollHeight, clientHeight: el.clientHeight }));
  for (let top = 0; ; top += clientHeight) {
    await list.evaluate((el, t) => (el.scrollTop = t), top);
    await page.waitForTimeout(60);
    const got = await page.evaluate(() =>
      [...document.querySelectorAll<HTMLElement>('.ph-group, .ph-slot')].map((el) => [
        parseFloat(el.style.top),
        el.classList.contains('ph-group') ? `# ${el.textContent}` : el.querySelector<HTMLElement>('.ph-row')!.dataset.path!,
      ] as const),
    );
    for (const [t, what] of got) seen.set(t, what);
    if (top + clientHeight >= scrollHeight) break;
  }
  await list.evaluate((el) => (el.scrollTop = 0));
  await page.waitForTimeout(60);
  return [...seen.entries()].sort((a, b) => a[0] - b[0]).map(([, w]) => w);
}

const row = (page: Page, path: string) => page.locator(`.ph-row[data-path="${path}"]`);

async function swipeRight(page: Page, path: string) {
  const box = (await row(page, path).boundingBox())!;
  const y = box.y + box.height / 2;
  await page.mouse.move(box.x + 40, y);
  await page.mouse.down();
  for (let i = 1; i <= 10; i++) await page.mouse.move(box.x + 40 + (box.width * 0.7 * i) / 10, y);
  await page.mouse.up();
}

async function pressAndHold(page: Page, path: string) {
  await row(page, path).scrollIntoViewIfNeeded();
  const box = (await row(page, path).boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(700);
  await page.mouse.up();
}

test('grouping: notes newest first under Today, Yesterday, This week, then months', async ({ page }) => {
  await openHome(page);
  const order = await listOrder(page);
  const headings = order.filter((x) => x.startsWith('# '));
  expect(headings.slice(0, 3)).toEqual(['# Today', '# Yesterday', '# This week']);
  expect(headings.length).toBeGreaterThanOrEqual(5);
  expect(new Set(headings).size).toBe(headings.length);
  const under = (heading: string) => {
    const i = order.indexOf(`# ${heading}`);
    const next = order.findIndex((x, j) => j > i && x.startsWith('# '));
    return order.slice(i + 1, next < 0 ? undefined : next);
  };
  expect(under('Today')).toEqual(['Personal/Groceries.md', 'Inbox/How to price a SaaS product.md']);
  expect(under('Yesterday')).toEqual(['Work/Client call Ramme site.md', 'Ideas/Book ideas.md']);
  expect(under('This week')).toEqual(['Welcome to shadow notes.md', 'Inbox/Podcast to try.md']);
  expect(order.slice(-1)).toEqual(['Work/Old plan.md']);
  // Each row: title, time, a line of its text, and its folder.
  const groceries = row(page, 'Personal/Groceries.md');
  await expect(groceries.locator('.t b')).toHaveText('Groceries');
  await expect(groceries.locator('.x')).toHaveText('Milk, Eggs, Coffee beans, Basil');
  await expect(groceries.locator('.ph-tag')).toHaveText('Personal');
  // The agent files are not listed.
  await expect(page.locator('.ph-row[data-path="AGENTS.md"]')).toHaveCount(0);
  // A chip shows one folder, without the folder tags.
  await page.getByRole('tab', { name: 'Work' }).click();
  expect((await listOrder(page)).filter((x) => !x.startsWith('# '))).toEqual(['Work/Client call Ramme site.md', 'Work/Roadmap.md', 'Work/Old plan.md']);
  await expect(page.locator('.ph-tag')).toHaveCount(0);
  await page.screenshot({ path: `../out/M4/playwright-${test.info().project.name}-home.png` });
});

test('two-pane selection: the note opens beside the list from 840dp, else on its own', async ({ page }) => {
  await openHome(page);
  const w = page.viewportSize()!.width;
  if (twoPane(page)) {
    await expect(page.locator('[data-test=select]')).toHaveText('Select a note or start a new one.');
    await row(page, 'Ideas/Book ideas.md').click();
    await expect(page.locator('.ph-pane-note .title')).toHaveValue('Book ideas');
    await expect(row(page, 'Ideas/Book ideas.md')).toHaveClass(/sel/);
    await expect(page.locator('.ph-pane-list .ph-home')).toBeVisible();
    // Another note replaces it; the list stays.
    await row(page, 'Work/Roadmap.md').click();
    await expect(page.locator('.ph-pane-note .title')).toHaveValue('Roadmap');
    await expect(row(page, 'Work/Roadmap.md')).toHaveClass(/sel/);
    await expect(row(page, 'Ideas/Book ideas.md')).not.toHaveClass(/sel/);
    // Back never clears the note in two panes: it leaves the app instead.
    expect(await page.evaluate(() => (window as unknown as { __shadowBack: () => boolean }).__shadowBack())).toBe(false);
    await expect(page.locator('.ph-pane-note .title')).toHaveValue('Roadmap');
  } else {
    await expect(page.locator('[data-test=select]')).toHaveCount(0);
    await row(page, 'Ideas/Book ideas.md').click();
    await expect(page.locator('.title')).toHaveValue('Book ideas');
    await expect(page.locator('.ph-home')).toHaveCount(0);
    if (w >= 600) {
      // One centred column, at most 640 wide.
      const col = (await page.locator('.ph-col').boundingBox())!;
      expect(col.width).toBeLessThanOrEqual(641);
      expect(Math.abs(col.x - (w - col.width) / 2)).toBeLessThan(2);
    }
    // Back: to Home.
    expect(await page.evaluate(() => (window as unknown as { __shadowBack: () => boolean }).__shadowBack())).toBe(true);
    await expect(page.locator('.ph-home')).toBeVisible();
    expect(await page.evaluate(() => (window as unknown as { __shadowBack: () => boolean }).__shadowBack())).toBe(false);
  }
  await page.screenshot({ path: `../out/M4/playwright-${test.info().project.name}-selection.png` });
});

test('empty state: no notes, and an empty folder', async ({ page }) => {
  await openHome(page, 'empty');
  await expect(page.locator('[data-test=empty]')).toContainText('No notes yet');
  await expect(page.locator('.ph-row')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'New note' })).toBeVisible();
  await page.screenshot({ path: `../out/M4/playwright-${test.info().project.name}-empty.png` });
  await openHome(page);
  // Five folders, room for four recent ones: the empty one is under All folders.
  await expect(page.getByRole('tab', { name: 'Empty folder' })).toHaveCount(0);
  await page.locator('[data-test=all-folders-chip]').click();
  await page.locator('[data-test=folders] [data-folder="Empty folder"]').click();
  await expect(page.locator('[data-test=empty]')).toContainText('Nothing in Empty folder yet');
  // Picked, so now it has a chip, and it is the one selected.
  await expect(page.getByRole('tab', { name: 'Empty folder' })).toHaveAttribute('aria-selected', 'true');
});

test('many folders: chips and drawer show the recent ones; All folders lists and searches every one', async ({ page }) => {
  await openHome(page, 'folders');
  // Inbox and four recent folders as chips.
  await expect(page.getByRole('tab')).toHaveCount(6);
  await expect(page.locator('[data-test=all-folders-chip]')).toBeInViewport();
  await page.locator('[data-test=menu]').click();
  const drawer = page.locator('[data-test=drawer]');
  await expect(drawer.locator('[data-folder]')).toHaveCount(6); // Inbox and five recent
  await expect(drawer).toContainText('Recent folders');
  await page.screenshot({ path: `../out/polish/playwright-${test.info().project.name}-folders-drawer.png` });
  await drawer.locator('[data-test=d-all-folders]').click();
  const panel = page.locator('[data-test=folders]');
  await expect(panel.locator('[data-folder]')).toHaveCount(21);
  await page.screenshot({ path: `../out/polish/playwright-${test.info().project.name}-all-folders.png` });
  await panel.getByRole('searchbox', { name: 'Search folders' }).fill('zzz');
  await expect(panel.locator('[data-test=folders-none]')).toBeVisible();
  await panel.getByRole('searchbox', { name: 'Search folders' }).fill('mu');
  await expect(panel.locator('[data-folder]')).toHaveCount(1);
  await panel.locator('[data-folder="Music"]').click();
  await expect(panel).toHaveCount(0);
  const chip = page.getByRole('tab', { name: 'Music' });
  await expect(chip).toHaveAttribute('aria-selected', 'true');
  await expect(chip).toBeInViewport();
});

test('Undo: a note swiped right goes to Trash and Undo brings it back', async ({ page }) => {
  await openHome(page);
  await swipeRight(page, 'Personal/Groceries.md');
  await expect(row(page, 'Personal/Groceries.md')).toHaveCount(0);
  const snack = page.locator('.ph-snack');
  await expect(snack).toContainText('Moved “Groceries” to Trash.');
  await page.screenshot({ path: `../out/M4/playwright-${test.info().project.name}-undo.png` });
  await snack.getByRole('button', { name: 'Undo' }).click();
  await expect(row(page, 'Personal/Groceries.md')).toHaveCount(1);
  await expect(page.locator('.ph-snack')).toContainText('Restored “Groceries”.');
  expect((await listOrder(page)).indexOf('Personal/Groceries.md')).toBe(1);
  // A short drag snaps back and trashes nothing.
  const box = (await row(page, 'Ideas/Book ideas.md').boundingBox())!;
  await page.mouse.move(box.x + 40, box.y + 30);
  await page.mouse.down();
  await page.mouse.move(box.x + 80, box.y + 30, { steps: 4 });
  await page.mouse.up();
  await expect(row(page, 'Ideas/Book ideas.md')).toHaveCount(1);
});

test('folder delete: press and hold a folder in the drawer, its notes go to Trash, Undo restores them', async ({ page }) => {
  await openHome(page);
  await page.locator('[data-test=menu]').click();
  const drawer = page.locator('[data-test=drawer]');
  await expect(drawer).toHaveClass(/open/);
  await page.waitForTimeout(400); // the slide-in
  const work = drawer.locator('[data-folder="Work"]');
  await expect(work).toContainText('3');
  await work.scrollIntoViewIfNeeded();
  const box = (await work.boundingBox())!;
  await page.mouse.move(box.x + 60, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(800);
  await page.mouse.up();
  const sheet = page.locator('.ph-sheet');
  await expect(sheet).toContainText('Delete “Work”?');
  await expect(sheet).toContainText('its 3 notes go to Trash');
  await page.screenshot({ path: `../out/M4/playwright-${test.info().project.name}-folder-delete.png` });
  await sheet.getByRole('button', { name: 'Delete' }).click();
  await expect(page.getByRole('tab', { name: 'Work' })).toHaveCount(0);
  expect((await listOrder(page)).filter((p) => p.startsWith('Work/'))).toEqual([]);
  await expect(page.locator('.ph-snack')).toContainText('Moved “Work” and its 3 notes to Trash.');
  await page.locator('.ph-snack').getByRole('button', { name: 'Undo' }).click();
  await expect(page.getByRole('tab', { name: 'Work' })).toHaveCount(1);
  await expect.poll(async () => (await listOrder(page)).filter((p) => p.startsWith('Work/')).length).toBe(3);
});

test('drawer: opens only from ☰ and Back closes it first', async ({ page }) => {
  await openHome(page);
  const drawer = page.locator('[data-test=drawer]');
  // A swipe in from the left edge does nothing.
  const h = page.viewportSize()!.height;
  await page.mouse.move(2, h / 2);
  await page.mouse.down();
  await page.mouse.move(260, h / 2, { steps: 8 });
  await page.mouse.up();
  await expect(drawer).not.toHaveClass(/open/);
  await page.locator('[data-test=menu]').click();
  await expect(drawer).toHaveClass(/open/);
  await page.screenshot({ path: `../out/M4/playwright-${test.info().project.name}-drawer.png` });
  expect(await page.evaluate(() => (window as unknown as { __shadowBack: () => boolean }).__shadowBack())).toBe(true);
  await expect(drawer).not.toHaveClass(/open/);
  expect(await page.evaluate(() => (window as unknown as { __shadowBack: () => boolean }).__shadowBack())).toBe(false);
});

test('saved first screen: a cold start shows the last Home at once, then the live one replaces it', async ({ page }) => {
  await page.goto('/?mobile&seed=demo&shell');
  await expect(row(page, 'Personal/Groceries.md')).toBeVisible();
  await expect.poll(() => page.evaluate(() => (localStorage.getItem('shadow.shell') ?? '').length)).toBeGreaterThan(1000);
  // Hold the app's code back, so only the saved copy can be on screen.
  await page.route(/\/(src\/main\.tsx|assets\/index-[^/]+\.js)/, (r) => r.abort());
  // The app's policy on the phone: no style attributes in markup, no inline scripts.
  await page.route(/\/\?mobile/, async (r) => {
    const res = await r.fetch();
    await r.fulfill({ response: res, headers: { ...res.headers(), 'content-security-policy': "script-src 'self'; style-src 'self' 'nonce-test'" } });
  });
  await page.reload({ waitUntil: 'domcontentloaded' });
  const shell = page.locator('#shadow-shell');
  const saved = shell.locator('.ph-row[data-path="Personal/Groceries.md"]');
  await expect(saved).toBeVisible();
  // Laid out where the app had it, and taps go through to the page.
  const tops = await shell.locator('.ph-slot').evaluateAll((els) => els.map((el) => getComputedStyle(el).top));
  expect(tops.length).toBeGreaterThan(1);
  expect(tops.every((t) => t !== 'auto')).toBe(true);
  expect(await shell.evaluate((el) => getComputedStyle(el).pointerEvents)).toBe('none');
  await page.unroute(/\/\?mobile/);
  await page.screenshot({ path: `../out/M4/playwright-${test.info().project.name}-saved-screen.png` });
  await page.unroute(/\/(src\/main\.tsx|assets\/index-[^/]+\.js)/);
  await page.reload();
  await expect(row(page, 'Personal/Groceries.md')).toBeVisible();
  await expect(shell).toHaveCount(0);
  // A window of another width doesn't use it.
  const v = page.viewportSize()!;
  await page.setViewportSize({ width: v.width + 50, height: v.height });
  await page.route(/\/(src\/main\.tsx|assets\/index-[^/]+\.js)/, (r) => r.abort());
  await page.reload({ waitUntil: 'domcontentloaded' });
  await expect(shell).toHaveCount(0);
});

test('swipe left does nothing: the row stays put and nothing goes to Trash or opens', async ({ page }) => {
  await openHome(page);
  const r = row(page, 'Personal/Groceries.md');
  const box = (await r.boundingBox())!;
  const y = box.y + box.height / 2;
  await page.mouse.move(box.x + box.width - 20, y);
  await page.mouse.down();
  for (let i = 1; i <= 10; i++) {
    await page.mouse.move(box.x + box.width - 20 - (box.width * 0.7 * i) / 10, y);
    // The row never moves while the finger drags left.
    expect((await r.boundingBox())!.x).toBe(box.x);
  }
  await page.screenshot({ path: `../out/polish/playwright-${test.info().project.name}-swipe-left-holds.png` });
  await page.mouse.up();
  await page.waitForTimeout(400);
  await expect(r).toHaveCount(1);
  expect((await r.boundingBox())!.x).toBe(box.x);
  await expect(page.locator('.ph-snack')).toHaveCount(0);
  await expect(page.locator('.ph-editor')).toHaveCount(0);
  // A quick fling to the left does nothing either.
  await page.mouse.move(box.x + box.width - 20, y);
  await page.mouse.down();
  await page.mouse.move(box.x + 20, y, { steps: 3 });
  await page.mouse.up();
  await page.waitForTimeout(400);
  await expect(r).toHaveCount(1);
  await expect(page.locator('.ph-snack')).toHaveCount(0);
});

test('note actions: press and hold a note for Move to Trash and Move to folder', async ({ page }) => {
  await openHome(page);
  await pressAndHold(page, 'Personal/Groceries.md');
  const sheet = page.locator('.ph-sheet');
  await expect(sheet).toContainText('Groceries');
  await expect(sheet.getByRole('button', { name: 'Move to Trash' })).toBeVisible();
  // Holding opened the menu, not the note.
  await expect(page.locator(".ph-editor")).toHaveCount(0);
  await page.screenshot({ path: `../out/polish/playwright-${test.info().project.name}-note-menu.png` });
  await sheet.getByRole('button', { name: 'Move to folder' }).click();
  await expect(sheet).toContainText('Move “Groceries” to');
  await expect(sheet.getByRole('button', { name: 'Personal' })).toBeDisabled();
  await sheet.getByRole('button', { name: 'Work' }).click();
  await expect(page.locator('.ph-sheet')).toHaveCount(0);
  await expect(row(page, 'Work/Groceries.md')).toHaveCount(1);
  await expect(page.locator('.ph-snack')).toContainText('Moved “Groceries” to Work.');
  await page.locator('.ph-snack').getByRole('button', { name: 'Undo' }).click();
  await expect(row(page, 'Personal/Groceries.md')).toHaveCount(1);

  await pressAndHold(page, 'Ideas/Book ideas.md');
  await page.locator('.ph-sheet').getByRole('button', { name: 'Move to Trash' }).click();
  await expect(row(page, 'Ideas/Book ideas.md')).toHaveCount(0);
  await expect(page.locator('.ph-snack')).toContainText('Moved “Book ideas” to Trash.');
});

test('note actions: ⋮ in an open note moves it to Trash and goes back to the list', async ({ page }) => {
  await openHome(page);
  await row(page, 'Personal/Groceries.md').click();
  await expect(page.locator('.ph-editor')).toBeVisible();
  await page.locator('[data-test=note-menu]').click();
  await page.locator('.ph-sheet').getByRole('button', { name: 'Move to Trash' }).click();
  if (!twoPane(page)) await expect(page.locator('.ph-home')).toBeVisible();
  await expect(row(page, 'Personal/Groceries.md')).toHaveCount(0);
  await expect(page.locator('.ph-snack')).toContainText('Moved “Groceries” to Trash.');
});
