// The one Node call vite.config.ts makes (reading public/ at build time), typed
// here so the project needs no @types/node.
declare module 'node:fs' {
  export function readFileSync(path: URL, encoding: 'utf8'): string;
}
