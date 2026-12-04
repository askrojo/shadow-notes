/// <reference types="vitest/config" />
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { readFileSync } from 'node:fs';
import type { Plugin } from 'vite';

/**
 * The built page draws its first screen from index.html alone: the stylesheet and
 * the two small start-up scripts (public/theme.js, public/shell.js) go into the page
 * itself, so a phone's cold start waits for one file instead of four before the
 * saved first screen shows. Tauri's policy allows them by hash and nonce. The files
 * stay published too, for the app's own later loads.
 */
function inlineFirstScreen(): Plugin {
  return {
    name: 'shadow-inline-first-screen',
    apply: 'build',
    transformIndexHtml: {
      order: 'post',
      handler(html, ctx) {
        let out = html;
        for (const [, asset] of Object.entries(ctx.bundle ?? {})) {
          if (asset.type !== 'asset' || !asset.fileName.endsWith('.css')) continue;
          const tag = new RegExp(`<link rel="stylesheet"[^>]*href="/${asset.fileName.replace(/[.]/g, '\\.')}"[^>]*>`);
          if (tag.test(out)) out = out.replace(tag, () => `<style>${String(asset.source)}</style>`);
        }
        for (const name of ['theme.js', 'shell.js']) {
          const code = readFileSync(new URL(`./public/${name}`, import.meta.url), 'utf8');
          out = out.replace(`<script src="/${name}"></script>`, () => `<script>${code}</script>`);
        }
        return out;
      },
    },
  };
}

// Tauri expects a fixed dev port and its own env vars to pass through.
export default defineConfig({
  plugins: [react(), inlineFirstScreen()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  // The version Settings › About shows in the browser preview (the app asks Tauri).
  define: { 'import.meta.env.VITE_APP_VERSION': JSON.stringify(JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')).version) },
  // chrome83: the WebView Android 11 (the phone app's oldest supported version) ships
  // with, before Play updates it. Newer syntax (??= and the like) stops the page there.
  build: { target: ['es2020', 'chrome83'], sourcemap: false, chunkSizeWarningLimit: 1200 },
  test: { environment: 'jsdom', include: ['src/**/*.test.ts'] },
});
