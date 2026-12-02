import { describe, expect, it } from 'vitest';
import { safeLink } from './vault';

describe('safeLink', () => {
  it('keeps ordinary web and mail links', () => {
    expect(safeLink('https://example.com/a?b=c')).toBe('https://example.com/a?b=c');
    expect(safeLink('  http://example.com ')).toBe('http://example.com/');
    expect(safeLink('mailto:me@example.com')).toBe('mailto:me@example.com');
    expect(safeLink('mailto:me@example.com?subject=Hi%20there&body=x')).toBe('mailto:me@example.com?subject=Hi%20there&body=x');
    expect(safeLink('http://[::1]:8080/')).toBe('http://[::1]:8080/');
  });

  it('refuses other kinds of link', () => {
    for (const bad of ['javascript:alert(1)', 'file:///C:/Windows/win.ini', 'ms-msdt:/id', 'search-ms:query=x', 'data:text/html,x', 'https://exa mple.com', 'https://a\u0000b.com']) {
      expect(safeLink(bad), bad).toBeNull();
    }
  });

  it('drops mail fields that could attach files', () => {
    expect(safeLink('mailto:me@example.com?attach=C:\\secret.txt&subject=Hi')).toBe('mailto:me@example.com?subject=Hi');
    expect(safeLink('mailto:me@example.com?Attachment=file:///c:/x')).toBe('mailto:me@example.com');
    expect(safeLink('mailto:?to=me@example.com&%61ttach=x')).toBe('mailto:?to=me@example.com');
  });

  it('never hands on a raw quote', () => {
    expect(safeLink('mailto:a"b@example.com')).toBe('mailto:a%22b@example.com');
    expect(safeLink('http://a"b.com/')).toBeNull();
    expect(safeLink('https://example.com/?q={x}|y')).toBe('https://example.com/?q=%7Bx%7D%7Cy');
  });
});
