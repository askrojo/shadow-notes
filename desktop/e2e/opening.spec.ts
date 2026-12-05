import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';

// Round 3, PR C: a calm opening. The saved first screen (public/shell.js) shows All
// notes exactly where the live Home will draw it (inside the status bar), with the
// chips the next start picks, and it is kept up to date.

const app = /\/(src\/main\.tsx|assets\/index-[^/]+\.js)/;
const saved = (page: Page) => page.evaluate(() => JSON.parse(localStorage.getItem('shadow.shell') ?? 'null') as { sig: string; html: string; box: { t: number } } | null);

/** Android's bars, as WebShell.kt sets them once the page is up: the app sits inside them. */
async function androidBars(page: Page) {
  await page.evaluate(() => {
    document.documentElement.classList.add('android');
    document.documentElement.style.setProperty('--inset-top', '32px');
    document.documentElement.style.setProperty('--inset-bottom', '24px');
  });
}

/** Where each chip and row is drawn, by its folder or path. */
async function positions(page: Page, root: string) {
  return page.locator(`${root} [data-chip], ${root} .ph-row[data-path]`).evaluateAll((els) =>
    Object.fromEntries(
      // What is on screen (the list also draws a few rows past the bottom edge).
      els.filter((e) => e.getBoundingClientRect().width > 0 && e.getBoundingClientRect().top < window.innerHeight).map((e) => {
        const r = e.getBoundingClientRect();
        const k = (e as HTMLElement).dataset.path ?? `chip:${(e as HTMLElement).dataset.chip}`;
        return [k, [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height), (e.textContent ?? '').trim()]];
      }),
    ),
  );
}

test('the first frame matches the live Home: same places inside the status bar, same chips and rows', async ({ page }) => {
  await page.goto('/?mobile&seed=folders&shell');
  await expect(page.locator('.ph-row').first()).toBeVisible();
  await androidBars(page);
  // A session that used to make the chips differ: a folder from All folders, then back to All.
  await page.locator('[data-test=all-folders-chip]').click();
  await page.waitForTimeout(350);
  await page.locator('[data-test=folders] [data-folder="Writing"]').click();
  await expect(page.getByRole('tab', { name: 'Writing', exact: true })).toHaveAttribute('aria-selected', 'true');
  await page.getByRole('tab', { name: 'All', exact: true }).click();
  await expect.poll(async () => (await saved(page))?.box?.t).toBe(32);
  // The live Home of a fresh start (the preview's notes are the same each load).
  await page.reload();
  await expect(page.locator('.ph-row').first()).toBeVisible();
  await expect(page.locator('#shadow-shell')).toHaveCount(0);
  await androidBars(page);
  const live = await positions(page, '.ph');
  // The first frame alone: the app's code held back.
  await page.route(app, (r) => r.abort());
  await page.reload({ waitUntil: 'domcontentloaded' });
  await expect(page.locator('#shadow-shell .ph-row').first()).toBeVisible();
  // A built app has its styles in the page before any code runs; the preview
  // server gives them with the (held back) code, so add them as the build would.
  for (const f of ['src/styles.css', 'src/phone/phone.css']) await page.addStyleTag({ content: readFileSync(f, 'utf8') });
  const first = await positions(page, '#shadow-shell');
  await page.waitForTimeout(400); // styles added late start the drawer's slide; a build has none
  await page.screenshot({ path: `../out/polish/playwright-${test.info().project.name}-first-frame.png` });
  expect(Object.keys(first).length).toBeGreaterThan(5);
  expect(first).toEqual(live);
});

test('kept up to date: saved with a snackbar showing; dropped when leaving a folder after changes', async ({ page }) => {
  await page.goto('/?mobile&seed=demo&shell');
  await expect(page.locator('.ph-row[data-path="Personal/Groceries.md"]')).toBeVisible();
  await expect.poll(async () => (await saved(page))?.html.includes('Groceries')).toBe(true);
  // Delete from the note's menu; leave while its snackbar (Undo) still shows.
  const row = page.locator('.ph-row[data-path="Personal/Groceries.md"]');
  const box = (await row.boundingBox())!;
  await page.mouse.move(box.x + 60, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(800);
  await page.mouse.up();
  await page.locator('.ph-sheet').getByRole('button', { name: 'Move to Trash' }).click();
  await expect(page.locator('.ph-snack')).toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new Event('shadow-pause')));
  const after = (await saved(page))!;
  expect(after.html).not.toContain('Groceries');
  expect(after.html).not.toContain('ph-snack');
  // In a folder, a note goes to Trash, then the app leaves: the picture can't be
  // redrawn from there, and would show the old notes, so it is dropped.
  await page.locator('.ph-snack').getByRole('button', { name: 'Undo' }).click();
  await page.getByRole('tab', { name: 'Work', exact: true }).click();
  await page.waitForTimeout(1200);
  const work = page.locator('.ph-row[data-path^="Work/"]').first();
  const wb = (await work.boundingBox())!;
  await page.mouse.move(wb.x + 60, wb.y + wb.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(800);
  await page.mouse.up();
  await page.locator('.ph-sheet').getByRole('button', { name: 'Move to Trash' }).click();
  await page.evaluate(() => window.dispatchEvent(new Event('shadow-pause')));
  expect(await saved(page)).toBeNull();
});

test('dropped when leaving from a note that was edited: it will be the newest note at the next start', async ({ page }) => {
  await page.goto('/?mobile&seed=demo&shell');
  await expect(page.locator('.ph-row').first()).toBeVisible();
  await expect.poll(async () => (await saved(page))?.html.length ?? 0).toBeGreaterThan(400);
  // Opened and left untouched: the picture stays.
  const last = page.locator('.ph-row[data-path]').last();
  await last.scrollIntoViewIfNeeded();
  await last.click();
  await expect(page.locator('.ProseMirror')).toBeVisible();
  await page.waitForTimeout(600);
  await page.evaluate(() => window.dispatchEvent(new Event('shadow-pause')));
  expect(await saved(page)).not.toBeNull();
  // Typed in, then the app leaves with the note still open.
  await page.locator('.ProseMirror').click();
  await page.keyboard.type(' edited');
  await page.waitForTimeout(100);
  await page.evaluate(() => window.dispatchEvent(new Event('shadow-pause')));
  expect(await saved(page)).toBeNull();
});
