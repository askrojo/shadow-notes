import { expect, test, type Page } from '@playwright/test';

// Round 3, PR D: Delete folder and Empty Trash ask in a dialog in the middle of the
// screen; New folder sits high up and doesn't move when the keyboard comes up.

const shot = (page: Page, name: string) => page.screenshot({ path: `../out/polish/playwright-${test.info().project.name}-${name}.png` });

async function openHome(page: Page) {
  await page.goto('/?mobile&seed=demo');
  await expect(page.locator('.ph-row[data-path="Personal/Groceries.md"]')).toBeVisible();
}

async function openDrawer(page: Page) {
  await page.locator('[data-test=menu]').click();
  await expect(page.locator('[data-test=drawer]')).toHaveClass(/open/);
  await page.waitForTimeout(400);
}

/** The dialog's middle is the app's middle (within 2 px), and it is fully on screen. */
async function expectCentred(page: Page, sel: string) {
  await page.waitForTimeout(250); // the short pop-in
  const d = (await page.locator(sel).boundingBox())!;
  const app = (await page.locator('.ph').first().boundingBox())!;
  expect(Math.abs(d.y + d.height / 2 - (app.y + app.height / 2))).toBeLessThanOrEqual(2);
  expect(Math.abs(d.x + d.width / 2 - (app.x + app.width / 2))).toBeLessThanOrEqual(2);
  expect(d.y).toBeGreaterThanOrEqual(app.y);
  expect(d.y + d.height).toBeLessThanOrEqual(app.y + app.height);
}

async function hold(page: Page, sel: string) {
  await page.locator(sel).scrollIntoViewIfNeeded();
  const box = (await page.locator(sel).boundingBox())!;
  await page.mouse.move(box.x + 60, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(800);
  await page.mouse.up();
}

test('Delete folder asks in a centred dialog', async ({ page }) => {
  await openHome(page);
  await openDrawer(page);
  await hold(page, '[data-test=drawer] [data-folder="Work"]');
  const d = page.locator('[data-test=sheet-deleteFolder]');
  await expect(d).toContainText('Delete “Work”?');
  await expectCentred(page, '[data-test=sheet-deleteFolder]');
  await shot(page, 'dialog-delete-folder');
  await d.getByRole('button', { name: 'Cancel' }).click();
  await expect(d).toHaveCount(0);
});

test('Empty Trash asks in a centred dialog', async ({ page }) => {
  await openHome(page);
  // Something in Trash first, from the note's own menu.
  await hold(page, '.ph-row[data-path="Personal/Groceries.md"]');
  await page.locator('.ph-sheet').getByRole('button', { name: 'Move to Trash' }).click();
  await expect(page.locator('.ph-row[data-path="Personal/Groceries.md"]')).toHaveCount(0);
  await openDrawer(page);
  await page.locator('[data-test=drawer]').getByRole('button', { name: 'Trash', exact: true }).click();
  await page.waitForTimeout(400);
  await page.locator('[data-test=empty-trash]').click();
  const d = page.locator('[data-test=sheet-emptyTrash]');
  await expect(d).toContainText('Empty Trash?');
  await expectCentred(page, '[data-test=sheet-emptyTrash]');
  await shot(page, 'dialog-empty-trash');
  await d.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.locator('[data-test=trash] .ph-trow')).toHaveCount(1);
});

test('New folder: high up, the name field ready to type, and it stays put when the keyboard comes up', async ({ page }) => {
  await openHome(page);
  await openDrawer(page);
  await page.locator('[data-test=drawer]').getByRole('button', { name: 'New folder' }).click();
  const d = page.locator('[data-test=sheet-newFolder]');
  await expect(d.getByRole('textbox', { name: 'Folder name' })).toBeFocused();
  await page.waitForTimeout(250);
  const before = (await d.boundingBox())!;
  const app = (await page.locator('.ph').first().boundingBox())!;
  expect(before.y).toBeLessThan(app.y + app.height / 2);
  // What Android does when the keyboard comes up: the app's frame gets shorter from
  // the bottom (styles.css: html.android #root ends at --inset-ime).
  const kb = Math.round((page.viewportSize()!.height * 2) / 5);
  await page.evaluate((h) => {
    document.documentElement.classList.add('android', 'ime');
    document.documentElement.style.setProperty('--inset-ime', `${h}px`);
  }, kb);
  await page.waitForTimeout(100);
  const after = (await d.boundingBox())!;
  expect(after.y).toBe(before.y);
  // Still all above the keyboard.
  expect(after.y + after.height).toBeLessThanOrEqual(page.viewportSize()!.height - kb);
  await shot(page, 'dialog-new-folder-keyboard');
  await d.getByRole('textbox', { name: 'Folder name' }).fill('Travel');
  await d.getByRole('button', { name: 'Create' }).click();
  await expect(d).toHaveCount(0);
  await expect(page.getByRole('tab', { name: 'Travel' })).toHaveCount(1);
});
