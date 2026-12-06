# Store listing text

**Name:** Save to Shadow

**Summary (132 characters max):**
Right-click to save highlights, pictures, GIFs and videos into shadow notes. One note per article, kept on your computer.

**Category:** Productivity → Tools

**Description:**

Save what you read into shadow notes, the notes app that keeps everything as plain Markdown files on your computer.

- Select text, right-click, Save to Shadow. The highlight goes into a note named after the article.
- Keep reading and save more: every highlight from the same article goes into the same note, under a divider, with the article's link at the bottom.
- Right-click a picture, GIF or video to save it into the same note. Select text and pictures together to save both at once.
- Saved the same thing twice? It isn't added again.
- Deleted the article's note? Saving again brings it back from the trash.

Nothing leaves your computer. The extension hands what you saved to the shadow notes app installed on this PC, which writes it into your notes folder. There is no account, no server and no tracking.

Needs the shadow notes desktop app (Windows).

**Single purpose:**
Save text, pictures and videos the user selects or right-clicks on a web page into the user's local shadow notes notes folder.

**Permission reasons:**

- contextMenus: adds the "Save to Shadow" items to the right-click menu.
- activeTab: reads the selection or the right-clicked picture on the current tab, only when the user picks a "Save to Shadow" item.
- scripting: runs the code that reads the selection on that tab and shows the "Saved" message on the page.
- nativeMessaging: hands what was saved to the shadow notes app on the user's computer, which writes the note.
- storage: keeps saves that could not reach the app yet, so they are added later.
- notifications: says a save worked on pages where the extension can't show its message (such as PDFs).

**Remote code:** No. All code is in the package.

**Data use:** Does not collect or transmit user data.
