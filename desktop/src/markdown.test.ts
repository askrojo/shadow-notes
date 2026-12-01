import { describe, it, expect } from 'vitest';
import { Editor } from '@tiptap/core';
import { noteExtensions, getMarkdown } from './extensions';

function roundTrip(md: string): string {
  const editor = new Editor({ extensions: noteExtensions(), content: md });
  const out = getMarkdown(editor);
  editor.destroy();
  return out;
}

describe('notes survive a Markdown round trip', () => {
  const cases: Record<string, string> = {
    headings: '# Title\n\n## Section\n\n### Sub\n',
    bold_italic_code: 'Some **bold**, *italic*, ~~gone~~ and `code`.\n',
    bullet_list: '- one\n- two\n  - nested\n',
    ordered_list: '1. first\n2. second\n',
    checkboxes: '- [ ] todo\n- [x] done\n',
    link: 'See [the docs](https://example.com).\n',
    code_block: '```ts\nconst a = 1;\n```\n',
    quote: '> quoted\n',
    rule: 'above\n\n---\n\nbelow\n',
    bullets_then_checklist: '- first\n- second\n\n* [ ] a task\n\n- back to bullets\n',
    nested_checklist: '- [ ] parent\n  - [x] child\n',
    highlight_yellow: 'An ==important line== here.\n',
    highlight_colours: 'Mark <mark data-color="green">done</mark> and <mark data-color="pink">risky</mark>.\n',
    highlight_with_bold: '==**key** point==\n',
  };
  for (const [name, md] of Object.entries(cases)) {
    it(name, () => expect(roundTrip(md)).toBe(md));
  }

  it('is stable after a second save', () => {
    const messy = '#  Title\n* a\n* b\n\n\n\nText';
    const once = roundTrip(messy);
    expect(roundTrip(once)).toBe(once);
  });

  it('reads each highlight colour', () => {
    const editor = new Editor({
      extensions: noteExtensions(),
      content: '==a== <mark data-color="green">b</mark> <mark data-color="pink">c</mark>\n',
    });
    const colours: string[] = [];
    editor.state.doc.descendants((n) => {
      const m = n.marks.find((k) => k.type.name === 'highlight');
      if (m) colours.push(m.attrs.color);
    });
    editor.destroy();
    expect(colours).toEqual(['yellow', 'green', 'pink']);
  });

  it('still escapes other HTML in a note', () => {
    const editor = new Editor({ extensions: noteExtensions(), content: 'a <b>not bold</b>\n' });
    expect(editor.getText()).toBe('a <b>not bold</b>');
    editor.destroy();
  });

  it('keeps an empty note empty', () => {
    expect(roundTrip('')).toBe('');
  });
});

// Agents write Markdown the editor has no rich form for. A note must not lose any
// of it when someone types in it and it is saved again.
describe("an agent's Markdown is kept when the note is saved", () => {
  const kept: Record<string, string> = {
    table: '| a | b |\n| --- | :-: |\n| 1 | 2 |\n',
    table_in_list: '- item\n\n  | a | b |\n  | - | - |\n  | 1 | 2 |\n',
    table_in_quote: '> quote\n>\n> | a | b |\n> | - | - |\n',
    front_matter: '---\ntitle: Plan\ntags: [a, b]\n---\n\n# Plan\n',
    html_comment: '<!-- agent: keep this -->\n\ntext\n',
    html_block: '<details><summary>More</summary>\n\nbody\n</details>\n',
    deep_headings: '##### five\n\n###### six\n',
    image: 'See ![diagram](https://example.com/d.png "Flow") here.\n',
    footnotes: 'Claim[^1].\n\n[^1]: Source, with\n    a second line\n',
    line_breaks: '**Owner:** Rohit\n**Due:** Friday\n',
    windows_path: 'Saved in C:\\Users\\me\\Documents\n',
    wikilinks: 'See [[Pricing]] and [[Ideas/Launch|the launch]].\n',
    inline_html_as_text: 'Press <kbd>Ctrl</kbd> and 1 < 2.\n',
    loose_symbols: '~5 min, a * b, a == b, snake_case\n',
  };
  for (const [name, md] of Object.entries(kept)) {
    it(name, () => expect(roundTrip(md)).toBe(md));
  }

  it('shows a raw block as its text, not as rendered HTML', () => {
    const editor = new Editor({ extensions: noteExtensions(), content: '<img src=x onerror=alert(1)>\n' });
    const html = editor.getHTML();
    editor.destroy();
    expect(html).not.toContain('<img');
    expect(html).toContain('&lt;img');
  });
});

describe('plain text survives a save and reload unchanged', () => {
  const texts = [
    'C:\\Users\\me\\notes',
    'ends with a backslash \\',
    'a\\*b',
    '[[Pricing]]',
    '[[a]](b)',
    '[x] not a task',
    'see [1] and [2](3)',
    '[a]: b',
    '# not a heading',
    '#tag',
    '- not a list',
    '-5 degrees',
    '+ plus',
    '* star',
    '1. one',
    '2) two',
    '> not a quote',
    '---',
    '===',
    'a == b',
    'x==y==z',
    '==not highlighted==',
    '2*3*4',
    '*not italic*',
    '**not bold**',
    '_u_',
    '~~not struck~~',
    '`not code`',
    '<b>bold</b>',
    '<mark data-color="green">x</mark>',
    'a < b > c',
    '&amp; &copy; &#169; & AT&T',
    '![not an image](x.png)',
    '[^1]',
    '|a|b|',
    '\\',
    '1\\. y',
  ];
  for (const t of texts) {
    it(JSON.stringify(t), () => {
      const typed = new Editor({
        extensions: noteExtensions(),
        content: { type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: t }] }] },
      });
      const md = getMarkdown(typed);
      typed.destroy();
      const reopened = new Editor({ extensions: noteExtensions(), content: md });
      expect(reopened.getText()).toBe(t);
      expect(getMarkdown(reopened)).toBe(md);
      reopened.destroy();
    });
  }
});
