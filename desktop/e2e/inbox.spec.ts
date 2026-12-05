import { expect, test, type Page } from '@playwright/test';

// Round 3, PR F: the Inbox can't be deleted, on the phone or on Windows. Share and
// the browser extension always save into it.

async function hold(page: Page, sel: string) {
  await page.locator(sel).scrollIntoViewIfNeeded();
  const box = (await page.locator(sel).boundingBox())!;
  await page.mouse.move(box.x + 60, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(800);
  await page.mouse.up();
}

test('phone: holding Inbox in the drawer or All folders offers no delete; other folders still do', async ({ page }) => {
  await page.goto('/?mobile&seed=demo');
  await expect(page.locator('.ph-row').first()).toBeVisible();
  await page.locator('[data-test=menu]').click();
  const drawer = page.locator('[data-test=drawer]');
  await expect(drawer).toHaveClass(/open/);
  await page.waitForTimeout(400);
  await hold(page, '[data-test=drawer] [data-folder="Inbox"]');
  await expect(page.locator('.ph-sheet')).toHaveCount(0);
  // Holding didn't open it either: still in the drawer.
  await expect(drawer).toHaveClass(/open/);
  await page.screenshot({ path: `../out/polish/playwright-${test.info().project.name}-inbox-hold.png` });
  await hold(page, '[data-test=drawer] [data-folder="Work"]');
  await expect(page.locator('.ph-sheet')).toContainText('Delete “Work”?');
  await page.locator('.ph-sheet').getByRole('button', { name: 'Cancel' }).click();
  await expect(page.locator('.ph-sheet')).toHaveCount(0);
});

test('phone: All folders panel, same rule', async ({ page }) => {
  await page.goto('/?mobile&seed=folders');
  await expect(page.locator('.ph-row').first()).toBeVisible();
  await page.locator('[data-test=menu]').click();
  await expect(page.locator('[data-test=drawer]')).toHaveClass(/open/);
  await page.waitForTimeout(400);
  await page.locator('[data-test=d-all-folders]').click();
  await page.waitForTimeout(400);
  const inbox = '.ph-flist [data-folder="Inbox"]';
  await expect(page.locator(inbox)).toBeVisible();
  await hold(page, inbox);
  await expect(page.locator('.ph-sheet')).toHaveCount(0);
  const other = page.locator('.ph-flist [data-folder]:not([data-folder="Inbox"])').first();
  const name = await other.getAttribute('data-folder');
  await hold(page, `.ph-flist [data-folder="${name}"]`);
  await expect(page.locator('.ph-sheet')).toContainText(`Delete “${name}”?`);
});

test('Windows sidebar: Inbox has no Move to trash, and Delete leaves it; other folders keep both', async ({ page }) => {
  test.skip(test.info().project.name !== 'tablet-landscape', 'the desktop layout, once');
  await page.addInitScript(() => localStorage.setItem('shadow.welcomed', '1'));
  await page.goto('/?seed=demo');
  const inbox = page.locator('.tree .row[title="Inbox"]');
  await expect(inbox).toBeVisible();
  await inbox.click({ button: 'right' });
  const menu = page.getByRole('menu');
  await expect(menu.getByRole('menuitem', { name: 'Rename' })).toBeVisible();
  await expect(menu.getByRole('menuitem', { name: 'Move to trash' })).toHaveCount(0);
  await page.screenshot({ path: '../out/polish/playwright-windows-inbox-menu.png' });
  await page.keyboard.press('Escape');
  await inbox.focus();
  await page.keyboard.press('Delete');
  await page.waitForTimeout(300);
  await expect(inbox).toBeVisible();
  const work = page.locator('.tree .row[title="Work"]');
  await work.click({ button: 'right' });
  await expect(menu.getByRole('menuitem', { name: 'Move to trash' })).toBeVisible();
  await menu.getByRole('menuitem', { name: 'Move to trash' }).click();
  await expect(work).toHaveCount(0);
});
