// What the editor's libraries call but Android 11's stock WebView (Chrome 83)
// lacks: without these, opening a note there throws "findLast is not a function".
// Each is added only when missing.

/* eslint-disable no-extend-native */
type Indexed<T> = { length: number; [i: number]: T };

function define(target: object, name: string, fn: unknown) {
  if (!(name in target)) Object.defineProperty(target, name, { value: fn, writable: true, configurable: true });
}

function findLastIndex<T>(this: Indexed<T>, pred: (v: T, i: number, a: Indexed<T>) => unknown, self?: unknown): number {
  for (let i = this.length - 1; i >= 0; i--) if (pred.call(self, this[i], i, this)) return i;
  return -1;
}
function findLast<T>(this: Indexed<T>, pred: (v: T, i: number, a: Indexed<T>) => unknown, self?: unknown): T | undefined {
  const i = (findLastIndex as (this: Indexed<T>, p: typeof pred, s?: unknown) => number).call(this, pred, self);
  return i < 0 ? undefined : this[i];
}
function at<T>(this: Indexed<T>, n: number): T | undefined {
  const i = Math.trunc(n) || 0;
  const k = i < 0 ? this.length + i : i;
  return k < 0 || k >= this.length ? undefined : this[k];
}

const typed = Object.getPrototypeOf(Int8Array.prototype) as object;
for (const proto of [Array.prototype, typed]) {
  define(proto, 'findLast', findLast);
  define(proto, 'findLastIndex', findLastIndex);
  define(proto, 'at', at);
}
define(String.prototype, 'at', function (this: string, n: number) {
  return at.call(this as unknown as Indexed<string>, n);
});
// Chrome 86+: pictures and link cards in notes are drawn with it, and without it they
// stayed blank on Android 11 (the picture loaded but was never put on the page).
for (const proto of [Element.prototype, DocumentFragment.prototype, Document.prototype]) {
  define(proto, 'replaceChildren', function (this: ParentNode, ...nodes: (Node | string)[]) {
    while (this.lastChild) this.removeChild(this.lastChild);
    this.append(...nodes);
  });
}
define(Object, 'hasOwn', (o: object, k: PropertyKey) => Object.prototype.hasOwnProperty.call(o, k));

export {};
