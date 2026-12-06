# shadow notes explainer video

45 s, 1920x1080. Background music is added after the render (see below). Built with [Remotion](https://www.remotion.dev) from React components that copy the app's look (colours and layout from `desktop/src/styles.css`). All sample notes are made up for the video.

```
cd video
npm install
npx remotion studio            # preview
npx remotion render Explainer out/explainer.mp4 \
  --browser-executable=/path/to/chrome-headless-shell   # see Rendering
```

## Rendering

Render with **chrome-headless-shell**, not full Chromium. With full Chromium the screenshots sometimes caught a frame before every layer was painted: whole elements (the phone at 9.7 s) or tiles (part of the laptop at 18 s) vanished for one frame. Inter is bundled in `public/fonts` (SIL OFL) so renders never wait on Google Fonts.

QC before sharing: `python3 scripts/flicker-scan.py out/explainer.mp4` lists frames where a region differs from both neighbours more than they differ from each other. Fast legitimate motion (the share sheet at 5.8 s, the note scroll at 14.2 s, list rows in the sync scene) shows up too, so look at every hit, and still check contact sheets of all frames by eye.

## Music

The music track is not in the repo (third-party licence). Mix it in after rendering: first 45 s, normalised to -16 LUFS, 0.5 s fade in, 3 s fade out.

```
ffmpeg -i music.mp3 -t 45 -af loudnorm=I=-16:TP=-1.5:LRA=11 -ar 48000 norm.wav
ffmpeg -i norm.wav -af "afade=t=in:st=0:d=0.5,afade=t=out:st=42:d=3" music.wav
ffmpeg -i out/explainer.mp4 -i music.wav -map 0:v -map 1:a -c:v copy -c:a aac -b:a 192k -shortest -movflags +faststart out/explainer-music.mp4
```

Scenes live in `src/scenes`, shared app UI in `src/ui`, sample content in `src/content.ts`.
