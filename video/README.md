# shadow notes explainer video

30 s, 1920x1080, silent. Built with [Remotion](https://www.remotion.dev) from React components that copy the app's look (colours and layout from `desktop/src/styles.css`). All sample notes are made up for the video.

```
cd video
npm install
npx remotion studio            # preview
npx remotion render Explainer out/explainer.mp4
```

Scenes live in `src/scenes`, shared app UI in `src/ui`, sample content in `src/content.ts`.
