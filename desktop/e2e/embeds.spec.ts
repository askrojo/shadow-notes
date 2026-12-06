// Instagram posts and YouTube videos in a note (v1.3.1): a link on its own line is a
// card with the link under it to copy; the player loads only once the card is tapped.
// Instagram itself is stood in for by a page that reports its height, as its embed
// page does.

import { test, expect, type Page } from '@playwright/test';

const shots = (page: Page, name: string) => page.screenshot({ path: `../out/embeds/playwright-${test.info().project.name}-${name}.png` });
const REEL = 'https://www.instagram.com/reel/DAbc123xyz/';
const VIDEO = 'https://www.youtube.com/watch?v=abc123';

async function openNote(page: Page) {
  await page.goto('/?mobile&seed=demo');
  await expect(page.locator('.ph-home')).toBeVisible();
  await page.evaluate(
    ([reel, video]) =>
      (window as unknown as { shadowAgent: { write(p: string, c: string): void } }).shadowAgent.write(
        'Inbox/Saved reel.md',
        `Saved reel\n\n${reel}\n\nA video too:\n\n${video}\n`,
      ),
    [REEL, VIDEO],
  );
  await page.locator('.ph-row[data-path="Inbox/Saved reel.md"]').click();
}

test('an Instagram reel plays in the note, its link stays copyable', async ({ page, context }) => {
  const asked: string[] = [];
  await page.route('https://www.instagram.com/**', (route) => {
    asked.push(route.request().url());
    return route.fulfill({
      contentType: 'text/html',
      body: `<!doctype html><body style="margin:0;background:#fafafa">reel<script>parent.postMessage(JSON.stringify({type:'MEASURE',details:{height:777}}),'*')</script></body>`,
    });
  });
  await page.route('https://www.youtube-nocookie.com/**', (route) => route.fulfill({ contentType: 'text/html', body: '<body>video</body>' }));
  await openNote(page);

  const reel = page.locator('.link-card.instagram');
  await expect(reel).toBeVisible();
  await expect(reel.locator('.card-title')).toHaveText('Instagram reel');
  await expect(reel.locator('.card-link-text')).toHaveText(REEL);
  await expect(page.locator('.link-card.video:not(.instagram) .card-link-text')).toHaveText(VIDEO);
  expect(asked, 'nothing is fetched from Instagram before the card is tapped').toEqual([]);
  await shots(page, '1-cards');

  // Copy, without starting the player.
  await page.evaluate(() => {
    (window as unknown as { copied: string[] }).copied = [];
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: async (t: string) => void (window as unknown as { copied: string[] }).copied.push(t) },
    });
  });
  await reel.locator('.card-link-copy').click();
  await expect(reel.locator('.card-link-copy')).toHaveAttribute('title', 'Copied');
  expect(await page.evaluate(() => (window as unknown as { copied: string[] }).copied)).toEqual([REEL]);
  await expect(reel.locator('iframe')).toHaveCount(0);

  // Tap: Instagram's player, sized by the height it reports.
  await reel.locator('.card-main').click();
  const frame = reel.locator('iframe.ig-player');
  await expect(frame).toHaveAttribute('src', 'https://www.instagram.com/reel/DAbc123xyz/embed/');
  await expect.poll(() => frame.evaluate((f) => (f as HTMLElement).style.height)).toBe('777px');
  await expect(reel.locator('.card-link-text')).toHaveText(REEL);
  await shots(page, '2-playing');

  // Close goes back to the card; the note's text never changed.
  await reel.getByRole('button', { name: 'Close the player' }).click();
  await expect(reel.locator('iframe')).toHaveCount(0);
  const text = await page.evaluate(() => (window as unknown as { shadowAgent: { read(p: string): string } }).shadowAgent.read('Inbox/Saved reel.md'));
  expect(text).toContain(`\n${REEL}\n`);
});
