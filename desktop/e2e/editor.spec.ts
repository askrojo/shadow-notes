// Plan M5, the editor, in the browser preview at the plan's four viewports: the
// formatting bar above the keyboard, the 400 ms autosave, discarding empty notes,
// renaming from the title (after 3 seconds without title edits, or on close, and
// only ever one file), and the short layout of a phone on its side with the
// keyboard up (plan W5). The device checks (kill, rotation, rename on disk,
// pictures) run on the emulators: scripts/verify.sh M5.

import { test, expect, type Page } from '@playwright/test';

const twoPane = (page: Page) => (page.viewportSize()?.width ?? 0) >= 840;
const shots = (page: Page, name: string) => page.screenshot({ path: `../out/M5/playwright-${test.info().project.name}-${name}.png` });

async function openHome(page: Page) {
  await page.goto('/?mobile&seed=demo');
  await expect(page.locator('.ph-home')).toBeVisible();
}

const files = (page: Page) => page.evaluate(() => (window as unknown as { shadowAgent: { list(): string[] } }).shadowAgent.list());
const read = (page: Page, p: string) => page.evaluate((p) => (window as unknown as { shadowAgent: { read(p: string): string | undefined } }).shadowAgent.read(p), p);
const row = (page: Page, path: string) => page.locator(`.ph-row[data-path="${path}"]`);

/** What changed between two listings of the folder. */
function diff(before: string[], after: string[]) {
  return { gone: before.filter((p) => !after.includes(p)), added: after.filter((p) => !before.includes(p)) };
}

/** Leaves the open note: Back on one pane, another note on two. */
async function leaveNote(page: Page) {
  if (twoPane(page)) await row(page, 'Personal/Groceries.md').click();
  else expect(await page.evaluate(() => (window as unknown as { __shadowBack: () => boolean }).__shadowBack())).toBe(true);
}

test('formatting bar: the everyday formats first, above the keyboard', async ({ page }) => {
  await openHome(page);
  await row(page, 'Ideas/Book ideas.md').click();
  const bar = page.locator('.phone-bar');
  await expect(bar).toBeVisible();
  const labels = await bar.locator('button.tool').evaluateAll((b) => b.slice(0, 7).map((x) => x.getAttribute('aria-label')));
  expect(labels).toEqual(['Bold', 'Italic', 'Checklist', 'Bullet list', 'Heading', 'Link', 'Add a picture']);
  // At the bottom of the note, below the text.
  const barBox = (await bar.boundingBox())!;
  const body = (await page.locator('.ph-editor .tiptap').boundingBox())!;
  expect(barBox.y).toBeGreaterThan(body.y);
  expect(barBox.y + barBox.height).toBeGreaterThan(page.viewportSize()!.height - 80);
  // Bold, a checklist and the heading cycle work on the line with the cursor.
  await page.locator('.ph-editor .tiptap').click();
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  await bar.getByRole('button', { name: 'Bold' }).click();
  await page.keyboard.type('Strong');
  await expect(bar.getByRole('button', { name: 'Bold' })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.ph-editor .tiptap strong')).toHaveText('Strong');
  await bar.getByRole('button', { name: 'Heading' }).click();
  await expect(page.locator('.ph-editor .tiptap h1')).toHaveText('Strong');
  await bar.getByRole('button', { name: /^Heading 1/ }).click();
  await expect(page.locator('.ph-editor .tiptap h2')).toHaveText('Strong');
  await bar.getByRole('button', { name: /^Heading 2/ }).click();
  await bar.getByRole('button', { name: /^Heading 3/ }).click();
  await expect(page.locator('.ph-editor .tiptap h1, .ph-editor .tiptap h2, .ph-editor .tiptap h3')).toHaveCount(0);
  await bar.getByRole('button', { name: 'Checklist' }).click();
  await expect(page.locator('.ph-editor .tiptap ul[data-type=taskList]')).toHaveCount(1);
  await expect(bar.getByRole('button', { name: 'Checklist' })).toHaveAttribute('aria-pressed', 'true');
  // The link box opens over the note, not clipped by the bar.
  await bar.getByRole('button', { name: 'Link' }).click();
  const box = page.locator('.link-box');
  await expect(box).toBeVisible();
  const lb = (await box.boundingBox())!;
  expect(lb.y + lb.height).toBeLessThanOrEqual(barBox.y + 1);
  expect(lb.height).toBeGreaterThan(30);
  await shots(page, 'bar-link');
  await page.keyboard.press('Escape');
  await expect(box).toHaveCount(0);
  await shots(page, 'bar');
});

test('autosave: typing is in the file about 400 ms later', async ({ page }) => {
  await openHome(page);
  await row(page, 'Ideas/Book ideas.md').click();
  await page.locator('.ph-editor .tiptap').click();
  await page.keyboard.press('End');
  await page.keyboard.type(' and paper');
  const typed = Date.now();
  await expect(page.locator('.ph-saved')).toHaveText('Saving…');
  await expect.poll(() => read(page, 'Ideas/Book ideas.md'), { timeout: 3000, intervals: [50] }).toContain('and paper');
  const took = Date.now() - typed;
  expect(took).toBeGreaterThanOrEqual(350);
  expect(took).toBeLessThan(1500);
  await expect(page.locator('.ph-saved')).toHaveText('Saved');
});

test('autosave: leaving the screen saves at once', async ({ page }) => {
  await openHome(page);
  await row(page, 'Ideas/Book ideas.md').click();
  await page.locator('.ph-editor .tiptap').click();
  await page.keyboard.press('End');
  await page.keyboard.type(' typed then paused');
  // Android's onPause (MainActivity.kt sends this), well before the 400 ms.
  await page.evaluate(() => window.dispatchEvent(new Event('shadow-pause')));
  await expect.poll(() => read(page, 'Ideas/Book ideas.md'), { timeout: 300, intervals: [20] }).toContain('typed then paused');
});

test('discard empty notes: a new note left with nothing in it is removed', async ({ page }) => {
  await openHome(page);
  const before = await files(page);
  await page.getByRole('button', { name: 'New note' }).click();
  // The title starts empty with the note's name as its placeholder: no selection
  // to show Android's handles and Cut/Copy/Paste bar.
  await expect(page.locator('.ph-editor .title')).toHaveValue('');
  await expect(page.locator('.ph-editor .title')).toHaveAttribute('placeholder', 'Untitled');
  await expect(page.locator('.ph-editor .title')).toBeFocused();
  await expect.poll(() => files(page)).toContain('Untitled.md');
  await leaveNote(page);
  await expect.poll(() => files(page)).toEqual(before);
  // A new note with text in it stays.
  await page.getByRole('button', { name: 'New note' }).click();
  await page.locator('.ph-editor .tiptap').click();
  await page.keyboard.type('Remember the keys');
  await leaveNote(page);
  await expect.poll(() => read(page, 'Untitled.md')).toContain('Remember the keys');
});

test('rename after 3 s: a new title renames exactly one file, once', async ({ page }) => {
  await openHome(page);
  await page.getByRole('button', { name: 'New note' }).click();
  await expect(page.locator('.ph-editor .title')).toHaveValue('');
  await expect.poll(() => files(page)).toContain('Untitled.md');
  const before = await files(page);
  // The cursor is in the empty title: typing names the note. Never a rename per keystroke.
  await page.keyboard.type('Trip plan', { delay: 60 });
  await page.waitForTimeout(1500);
  expect(diff(before, await files(page))).toEqual({ gone: [], added: [] });
  await expect.poll(() => files(page), { timeout: 5000 }).toContain('Trip plan.md');
  expect(diff(before, await files(page))).toEqual({ gone: ['Untitled.md'], added: ['Trip plan.md'] });
  // The cursor stayed in the title, and the note on screen is the renamed one.
  await expect(page.locator('.ph-editor .title')).toBeFocused();
  await expect(page.locator('.ph-editor .title')).toHaveValue('Trip plan');
  // Text typed after the rename goes to the new name, and no old file comes back.
  await page.keyboard.press('Enter');
  await page.keyboard.type('Pack light');
  await expect.poll(() => read(page, 'Trip plan.md')).toContain('Pack light');
  await page.waitForTimeout(600);
  expect(diff(before, await files(page))).toEqual({ gone: ['Untitled.md'], added: ['Trip plan.md'] });
  await shots(page, 'renamed');
});

test('rename on close: a title changed just before leaving the note renames it', async ({ page }) => {
  await openHome(page);
  const before = await files(page);
  await row(page, 'Ideas/Book ideas.md').click();
  const title = page.locator('.ph-editor .title');
  await title.click();
  await page.keyboard.press('End');
  await page.keyboard.type(' to write');
  // Well inside the 3 seconds.
  await leaveNote(page);
  await expect.poll(() => files(page)).toContain('Ideas/Book ideas to write.md');
  expect(diff(before, await files(page))).toEqual({ gone: ['Ideas/Book ideas.md'], added: ['Ideas/Book ideas to write.md'] });
  expect(await read(page, 'Ideas/Book ideas to write.md')).toContain('quiet tools');
});

test('landscape keyboard: the folder line goes, the bar stays (plan W5)', async ({ page }) => {
  await openHome(page);
  await row(page, 'Personal/Groceries.md').click();
  await page.locator('.ph-editor .tiptap').click();
  // What WebShell.kt does when the keyboard comes up: --inset-ime, then "shadow-insets".
  const ime = Math.round(page.viewportSize()!.height * 0.45);
  await page.evaluate((ime) => {
    document.documentElement.classList.add('android');
    document.documentElement.style.setProperty('--inset-ime', `${ime}px`);
    document.documentElement.classList.add('ime');
    const root = document.getElementById('root')!;
    root.style.position = 'fixed';
    root.style.inset = `0 0 ${ime}px 0`;
    root.style.height = 'auto';
  }, ime);
  await page.waitForTimeout(200);
  const where = page.locator('.ph-where');
  const bar = page.locator('.phone-bar');
  await expect(bar).toBeVisible();
  const barBox = (await bar.boundingBox())!;
  // The bar sits right on top of the keyboard.
  expect(Math.abs(barBox.y + barBox.height - (page.viewportSize()!.height - ime))).toBeLessThan(2);
  const short = page.viewportSize()!.height < 500;
  if (short) {
    await expect(where).toHaveCSS('visibility', 'hidden');
    // What is left for the note itself: at least two lines of text.
    const scroll = (await page.locator('.editor-scroll').boundingBox())!;
    expect(scroll.height).toBeGreaterThan(50);
  } else {
    await expect(where).toHaveCSS('visibility', 'visible');
  }
  await shots(page, 'keyboard');
});

test('rotation: turning between one pane and two keeps the note, its cursor and text (plan W7)', async ({ page }) => {
  await openHome(page);
  await row(page, 'Ideas/Book ideas.md').click();
  await page.locator('.ph-editor .tiptap').click();
  await page.keyboard.press('End');
  await page.keyboard.type(' mid-edit');
  const mark = () =>
    page.evaluate(() => {
      const el = document.querySelector('.ph-editor .tiptap') as HTMLElement & { __kept?: number };
      const sel = window.getSelection()!;
      return { kept: el.__kept ?? null, focused: el.contains(document.activeElement), at: sel.anchorOffset, text: sel.anchorNode?.textContent ?? '' };
    });
  await page.evaluate(() => ((document.querySelector('.ph-editor .tiptap') as HTMLElement & { __kept?: number }).__kept = 1));
  const before = await mark();
  const { width, height } = page.viewportSize()!;
  await page.setViewportSize({ width: height, height: width });
  await page.waitForTimeout(300);
  const after = await mark();
  // The same editor (not a new one that read the file again), the cursor where it was.
  expect(after).toEqual(before);
  expect(after.kept).toBe(1);
  await page.keyboard.type(' kept');
  await expect(page.locator('.ph-editor .tiptap')).toContainText('mid-edit kept');
  await shots(page, 'rotated');
});

test('opening a note: no keyboard and no cursor until a tap; leaving a new title empty keeps the name', async ({ page }) => {
  await openHome(page);
  await row(page, 'Ideas/Book ideas.md').click();
  await expect(page.locator('.ph-editor .tiptap')).toBeVisible();
  await page.waitForTimeout(300);
  // Nothing in the note has focus, so Android would not raise the keyboard.
  expect(await page.evaluate(() => !!document.activeElement?.closest('.ph-editor'))).toBe(false);
  await page.locator('.ph-editor .tiptap').click();
  expect(await page.evaluate(() => !!document.activeElement?.closest('.ph-editor .tiptap'))).toBe(true);
  await leaveNote(page);
  // A new note's empty title, left alone, shows its name again once the cursor leaves it.
  await page.getByRole('button', { name: 'New note' }).click();
  await expect(page.locator('.ph-editor .title')).toBeFocused();
  await page.locator('.ph-editor .tiptap').click();
  await expect(page.locator('.ph-editor .title')).toHaveValue('Untitled');
});
