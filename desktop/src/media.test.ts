import { describe, it, expect } from 'vitest';
import { Editor } from '@tiptap/core';
import { noteExtensions, getMarkdown } from './extensions';
import { kindOf, youtubeId, markdownFor, instagramPost, playerFor, instagramHeight } from './media';

function editorFor(md: string) {
  return new Editor({ extensions: noteExtensions('', () => 'Projects/Plan.md'), content: md });
}

function roundTrip(md: string): string {
  const editor = editorFor(md);
  const out = getMarkdown(editor);
  editor.destroy();
  return out;
}

function nodes(md: string): string[] {
  const editor = editorFor(md);
  const out: string[] = [];
  editor.state.doc.forEach((n) => out.push(n.type.name));
  editor.destroy();
  return out;
}

describe('attachments stay plain Markdown', () => {
  const cases: Record<string, string> = {
    picture: '![Screenshot](../Attachments/2026-12/shot.png)\n',
    picture_with_width: '![Screenshot|480](../Attachments/2026-12/shot.png)\n',
    picture_with_spaces: '![Screenshot 2026-12-01 093412|320](<../Attachments/2026-12/Screenshot 2026-12-01 093412.png>)\n',
    picture_percent_encoded: '![a](../Attachments/2026-12/my%20shot.png)\n',
    picture_with_title: '![a](../Attachments/2026-12/shot.png "Title")\n',
    video: '![Recording](../Attachments/2026-12/demo.mp4)\n',
    file: '[Pricing deck.pdf](<../Attachments/2026-12/Pricing deck.pdf>)\n',
    link_card: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ\n',
    angle_link_card: '<https://example.com/a>\n',
    between_text: 'Before\n\n![a](../Attachments/2026-12/a.png)\n\nhttps://example.com\n\n[Notes.zip](../Attachments/2026-12/Notes.zip)\n\nAfter\n',
    inline_picture_stays_inline: 'See ![a](../Attachments/2026-12/a.png) here.\n',
    remote_picture_stays: '![logo](https://example.com/logo.png)\n',
    link_to_a_note_stays: '[Plan](Plan.md)\n',
    named_web_link_stays: '[Example](https://example.com)\n',
    url_in_a_sentence_stays: 'Read https://example.com today.\n',
    url_before_a_full_stop_stays: 'See https://example.com/a?b=1.\n',
    url_with_brackets_stays: 'Docs at https://en.wikipedia.org/wiki/Rust_(programming_language) here\n',
    picture_in_a_list_stays: '- ![a](../Attachments/2026-12/a.png)\n',
  };
  for (const [name, md] of Object.entries(cases)) {
    it(name, () => expect(roundTrip(md)).toBe(md));
  }

  it('turns lines of their own into cards, and nothing else', () => {
    expect(nodes('![a|300](../Attachments/a.png)')).toEqual(['media']);
    expect(nodes('[Report.pdf](../Attachments/Report.pdf)')).toEqual(['fileCard']);
    expect(nodes('https://youtu.be/dQw4w9WgXcQ')).toEqual(['linkCard']);
    expect(nodes('See https://example.com')).toEqual(['paragraph']);
    expect(nodes('![logo](https://example.com/logo.png)')).toEqual(['paragraph']);
    expect(nodes('[Plan](Plan.md)')).toEqual(['paragraph']);
    expect(nodes('[Site](https://example.com)')).toEqual(['paragraph']);
  });

  it('reads the width from the alt text', () => {
    const editor = editorFor('![Screenshot|480](../Attachments/a.png)');
    const n = editor.state.doc.firstChild!;
    expect(n.attrs.alt).toBe('Screenshot');
    expect(n.attrs.width).toBe(480);
    editor.destroy();
  });

  it('writes a resized picture with its new width', () => {
    const editor = editorFor('Text\n\n![Shot](<../Attachments/2026-12/My shot.png>)\n');
    let pos = -1;
    editor.state.doc.forEach((n, p) => {
      if (n.type.name === 'media') pos = p;
    });
    const n = editor.state.doc.nodeAt(pos)!;
    editor.view.dispatch(editor.state.tr.setNodeMarkup(pos, undefined, { ...n.attrs, width: 320, raw: null }));
    expect(getMarkdown(editor)).toBe('Text\n\n![Shot|320](<../Attachments/2026-12/My shot.png>)\n');
    editor.destroy();
  });

  it('writes new attachments as standard links', () => {
    const editor = editorFor('Hello');
    editor.commands.insertContentAt(editor.state.doc.content.size, [
      { type: 'media', attrs: { src: '<../Attachments/2026-12/Screenshot 1.png>', alt: 'Screenshot 1' } },
      { type: 'fileCard', attrs: { href: '../Attachments/2026-12/a.pdf', name: 'a.pdf' } },
      { type: 'linkCard', attrs: { href: 'https://example.com/' } },
    ]);
    expect(getMarkdown(editor)).toBe(
      'Hello\n\n![Screenshot 1](<../Attachments/2026-12/Screenshot 1.png>)\n\n[a.pdf](../Attachments/2026-12/a.pdf)\n\nhttps://example.com/\n',
    );
    editor.destroy();
  });

  it('builds the same Markdown for a new note', () => {
    expect(
      markdownFor([
        { type: 'media', attrs: { src: 'Attachments/2026-12/a.png', alt: 'a' } },
        { type: 'fileCard', attrs: { href: 'Attachments/2026-12/b.pdf', name: 'b.pdf' } },
      ]),
    ).toBe('![a](Attachments/2026-12/a.png)\n\n[b.pdf](Attachments/2026-12/b.pdf)');
  });
});

describe('media helpers', () => {
  it('knows pictures, videos and sound by extension', () => {
    expect(kindOf('a.PNG')).toBe('image');
    expect(kindOf('a.mp4')).toBe('video');
    expect(kindOf('a.mp3')).toBe('audio');
    expect(kindOf('a.pdf')).toBe('file');
  });

  it('finds YouTube video ids', () => {
    expect(youtubeId('https://www.youtube.com/watch?v=abc123')).toBe('abc123');
    expect(youtubeId('https://youtu.be/abc123?t=4')).toBe('abc123');
    expect(youtubeId('https://www.youtube.com/shorts/xyz')).toBe('xyz');
    expect(youtubeId('https://example.com/watch?v=abc')).toBeNull();
  });

  it('finds Instagram posts and reels', () => {
    expect(instagramPost('https://www.instagram.com/reel/DAbc123xyz/?igsh=MWx0')).toEqual({ kind: 'reel', code: 'DAbc123xyz' });
    expect(instagramPost('https://www.instagram.com/reel/DgKQ6VIIvai/?dmpr=MTMxdGEza3h0b3hoYQ==')).toEqual({ kind: 'reel', code: 'DgKQ6VIIvai' });
    expect(instagramPost('https://instagram.com/p/C9_x-YZ12/')).toEqual({ kind: 'p', code: 'C9_x-YZ12' });
    expect(instagramPost('https://m.instagram.com/reels/DAbc123xyz')).toEqual({ kind: 'reel', code: 'DAbc123xyz' });
    expect(instagramPost('https://www.instagram.com/tv/DAbc123xyz/')).toEqual({ kind: 'reel', code: 'DAbc123xyz' });
    expect(instagramPost('https://www.instagram.com/someone/p/DAbc123xyz/')).toEqual({ kind: 'p', code: 'DAbc123xyz' });
    expect(instagramPost('https://www.instagram.com/someone/')).toBeNull();
    expect(instagramPost('https://www.instagram.com/stories/someone/123/')).toBeNull();
    expect(instagramPost('https://example.com/p/DAbc123xyz/')).toBeNull();
  });

  it('plays YouTube and Instagram links from their own players', () => {
    expect(playerFor('https://youtu.be/abc123')?.src).toBe('https://www.youtube-nocookie.com/embed/abc123?autoplay=1&rel=0');
    expect(playerFor('https://www.instagram.com/reel/DAbc123xyz/')).toMatchObject({
      service: 'Instagram',
      src: 'https://www.instagram.com/reel/DAbc123xyz/embed/',
      portrait: true,
    });
    expect(playerFor('https://example.com/a')).toBeNull();
  });

  it("reads the height Instagram's player reports", () => {
    expect(instagramHeight('{"type":"MEASURE","details":{"height":812}}')).toBe(812);
    expect(instagramHeight({ type: 'MEASURE', details: { height: 640.4 } })).toBe(640);
    expect(instagramHeight('{"type":"LOADING"}')).toBeNull();
    expect(instagramHeight('not json')).toBeNull();
    expect(instagramHeight('{"type":"MEASURE","details":{"height":99999}}')).toBeNull();
  });
});
